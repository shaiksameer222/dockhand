use crate::api_prod;
use crate::registry::HostRegistry;
use crate::security;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::Utc;
use dockhand_core::{
    redact_inspect_json, totp, CreateContainerRequest, DockhandError, HostAuthSecrets, HostKind,
    SshAuthConfig, UserInfo, UserRole,
};
use dockhand_ssh::SshTunnelHandle;
use dockhand_store::Store;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::json;

const SESSION_COOKIE: &str = "dockhand_session";
const SESSION_TTL_SECS: i64 = 7 * 24 * 3600;

#[derive(Clone)]
pub struct AppState {
    pub store: Store,
    pub registry: HostRegistry,
    pub bootstrap_token: Option<String>,
    pub tls_enabled: bool,
}

impl AppState {
    pub fn extract_cookie_token(&self, headers: &HeaderMap) -> Option<String> {
        let cookie_hdr = headers.get(header::COOKIE)?.to_str().ok()?;
        for part in cookie_hdr.split(';') {
            let trimmed = part.trim();
            if let Some(val) = trimmed.strip_prefix(&format!("{SESSION_COOKIE}=")) {
                return Some(val.trim().to_string());
            }
        }
        None
    }

    fn current_user_with_scope(&self, headers: &HeaderMap) -> Option<(UserInfo, String)> {
        if let Some(auth) = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
        {
            if let Some(tok) = auth.strip_prefix("Bearer ") {
                let tok = tok.trim();
                if tok.starts_with("dhk_") {
                    if let Ok(Some((u, scope))) = self.store.validate_api_token(tok) {
                        return Some((u, scope));
                    }
                } else if let Ok(Some(u)) = self.store.validate_session(tok) {
                    let s = match u.role {
                        UserRole::Admin => "admin",
                        UserRole::Operator => "operate",
                        UserRole::Viewer => "read",
                    };
                    return Some((u, s.to_string()));
                }
            }
        }
        let tok = self.extract_cookie_token(headers)?;
        let u = self.store.validate_session(&tok).ok().flatten()?;
        let s = match u.role {
            UserRole::Admin => "admin",
            UserRole::Operator => "operate",
            UserRole::Viewer => "read",
        };
        Some((u, s.to_string()))
    }

    pub fn current_user(&self, headers: &HeaderMap) -> Option<UserInfo> {
        self.current_user_with_scope(headers).map(|(u, _)| u)
    }

    pub fn require_user(&self, headers: &HeaderMap) -> Result<UserInfo, DockhandError> {
        self.current_user(headers)
            .ok_or(DockhandError::Unauthorized)
    }

    pub fn require_role(
        &self,
        headers: &HeaderMap,
        min_role: UserRole,
    ) -> Result<UserInfo, DockhandError> {
        let (u, scope) = self
            .current_user_with_scope(headers)
            .ok_or(DockhandError::Unauthorized)?;
        let role_rank = |r: UserRole| match r {
            UserRole::Viewer => 0,
            UserRole::Operator => 1,
            UserRole::Admin => 2,
        };
        let scope_rank = match scope.as_str() {
            "admin" => 2,
            "operate" => 1,
            _ => 0,
        };
        let effective = role_rank(u.role).min(scope_rank);
        if effective < role_rank(min_role) {
            return Err(DockhandError::Forbidden(format!(
                "requires {} role",
                min_role.as_str()
            )));
        }
        Ok(u)
    }
}

pub fn api_router(state: AppState) -> Router {
    Router::new()
        // Auth
        .route("/auth/status", get(auth_status))
        .route("/auth/setup", post(auth_setup))
        .route("/auth/login", post(auth_login))
        .route("/auth/logout", post(auth_logout))
        .route("/auth/me", get(auth_me))
        // Hosts
        .route("/hosts", get(list_hosts).post(add_host))
        .route("/hosts/test", post(test_host_key))
        .route("/hosts/{id}", delete(delete_host))
        .route("/hosts/{id}/connect", post(connect_host))
        // System & audit
        .route("/system/info", get(system_info))
        .route("/system/prune", post(system_prune))
        .route("/audit", get(list_audit))
        // Containers
        .route("/containers", get(list_containers).post(create_container))
        .route("/containers/{id}", delete(remove_container))
        .route("/containers/{id}/start", post(start_container))
        .route("/containers/{id}/stop", post(stop_container))
        .route("/containers/{id}/restart", post(restart_container))
        .route("/containers/{id}/pause", post(pause_container))
        .route("/containers/{id}/unpause", post(unpause_container))
        .route("/containers/{id}/pin", post(toggle_pin_container))
        .route("/containers/{id}/inspect", get(inspect_container))
        .route("/containers/{id}/logs", get(container_logs))
        .route("/containers/{id}/exec/resize", post(resize_exec))
        // Resources & Deployments
        .route("/images", get(list_images))
        .route("/images/search", get(search_images))
        .route("/images/pull", post(pull_image))
        .route("/images/{id}", delete(remove_image))
        .route("/volumes", get(list_volumes).post(create_volume))
        .route("/volumes/{name}", delete(remove_volume))
        .route("/networks", get(list_networks).post(create_network))
        .route("/networks/{id}", delete(remove_network))
        .route("/compose", get(list_compose))
        // WebSockets
        .route("/ws/telemetry", get(ws_telemetry))
        .route("/ws/images/pull", get(ws_pull_image))
        .route("/ws/logs/{id}", get(ws_logs))
        .route("/ws/exec/{id}", get(ws_exec))
        .route("/ws/events", get(ws_events))
        // Production routes (M1-M5)
        .merge(api_prod::prod_router())
        .with_state(state)
}

#[derive(Debug, Deserialize)]
struct HostQuery {
    #[serde(default = "default_host_id")]
    host: String,
}

fn default_host_id() -> String {
    "local".into()
}

#[derive(Debug, Deserialize)]
struct LogsQuery {
    #[serde(default = "default_host_id")]
    host: String,
    #[serde(default = "default_tail")]
    tail: usize,
    #[serde(default = "default_true")]
    timestamps: bool,
}

fn default_tail() -> usize {
    200
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct ForceQuery {
    #[serde(default = "default_host_id")]
    host: String,
    #[serde(default)]
    force: bool,
}

pub fn err_response(err: DockhandError) -> Response {
    match err {
        DockhandError::Unauthorized => (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "unauthorized" })),
        )
            .into_response(),
        DockhandError::Forbidden(m) => {
            (StatusCode::FORBIDDEN, Json(json!({ "error": m }))).into_response()
        }
        DockhandError::NotFound(m) => {
            (StatusCode::NOT_FOUND, Json(json!({ "error": m }))).into_response()
        }
        DockhandError::BadRequest(m) => {
            (StatusCode::BAD_REQUEST, Json(json!({ "error": m }))).into_response()
        }
        DockhandError::Conflict(m) => {
            (StatusCode::CONFLICT, Json(json!({ "error": m }))).into_response()
        }
        DockhandError::HostKeyUntrusted {
            host_port,
            key_type,
            fingerprint_sha256,
            previous_fingerprint,
        } => (
            StatusCode::PRECONDITION_REQUIRED,
            Json(json!({
                "error": "host_key_untrusted",
                "host_port": host_port,
                "key_type": key_type,
                "fingerprint_sha256": fingerprint_sha256,
                "previous_fingerprint": previous_fingerprint
            })),
        )
            .into_response(),
        DockhandError::DockerUnavailable(m) => {
            (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": m }))).into_response()
        }
        other => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": other.to_string() })),
        )
            .into_response(),
    }
}

fn session_cookie(token: &str, secure: bool) -> String {
    let sec = if secure { "; Secure" } else { "" };
    format!("{SESSION_COOKIE}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={SESSION_TTL_SECS}{sec}")
}

fn clear_cookie() -> String {
    format!("{SESSION_COOKIE}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0")
}

fn client_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "direct".into())
}

// --- Auth handlers ---

async fn auth_status(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let needs_setup = state.store.user_count().unwrap_or(0) == 0;
    let user = state.current_user(&headers);
    Json(json!({
        "needs_setup": needs_setup,
        "bootstrap_required": needs_setup && state.bootstrap_token.is_some(),
        "authenticated": user.is_some(),
        "user": user,
        "version": env!("CARGO_PKG_VERSION"),
    }))
    .into_response()
}

#[derive(Deserialize)]
struct AuthCredentials {
    username: String,
    password: String,
    #[serde(default)]
    totp_code: Option<String>,
    #[serde(default)]
    bootstrap_token: Option<String>,
}

async fn auth_setup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<AuthCredentials>,
) -> Response {
    match state.store.user_count() {
        Ok(0) => {}
        Ok(_) => {
            return err_response(DockhandError::Conflict(
                "admin account already exists".into(),
            ))
        }
        Err(e) => return err_response(e),
    }
    if let Some(expected) = &state.bootstrap_token {
        let supplied = body.bootstrap_token.as_deref().unwrap_or("").trim();
        if !totp::constant_time_eq(expected.as_bytes(), supplied.as_bytes()) {
            return err_response(DockhandError::Forbidden(
                "invalid bootstrap setup token (check server startup log)".into(),
            ));
        }
    }
    let user = match state
        .store
        .create_user(&body.username, &body.password, UserRole::Admin)
    {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    let ip = client_ip(&headers);
    let token =
        match state
            .store
            .create_session_with_meta(&user.id, SESSION_TTL_SECS, ua, Some(&ip))
        {
            Ok(t) => t,
            Err(e) => return err_response(e),
        };
    state.store.log_audit(
        Some(&user.id),
        None,
        "auth.setup",
        Some(&user.username),
        "ok",
        None,
    );
    let secure = security::is_https(&headers, state.tls_enabled);
    (
        StatusCode::CREATED,
        [(header::SET_COOKIE, session_cookie(&token, secure))],
        Json(json!({ "user": user })),
    )
        .into_response()
}

async fn auth_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<AuthCredentials>,
) -> Response {
    let ip = client_ip(&headers);
    let rate_key = format!("{ip}:{}", body.username.trim().to_ascii_lowercase());
    if let Err(e) = state.store.check_login_allowed(&rate_key) {
        return err_response(e);
    }
    let user = match state
        .store
        .verify_credentials(&body.username, &body.password)
    {
        Ok(u) => u,
        Err(e) => {
            state.store.record_login_failure(&rate_key);
            state.store.log_audit(
                None,
                None,
                "auth.login",
                Some(&body.username),
                "error",
                None,
            );
            return err_response(e);
        }
    };

    // Enforce TOTP 2FA if enabled for this account (also accepts one-time recovery code).
    if let Ok(Some((secret, true))) = state.store.get_totp_secret(&user.id) {
        let Some(code) = body.totp_code.as_deref().filter(|s| !s.trim().is_empty()) else {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "totp_required", "totp_required": true })),
            )
                .into_response();
        };
        let now = Utc::now().timestamp().max(0) as u64;
        let totp_ok = totp::verify_totp(&secret, code, now);
        let recovery_ok = if !totp_ok {
            let h = totp::hash_recovery_code(code);
            state
                .store
                .consume_recovery_code(&user.id, &h)
                .unwrap_or(false)
        } else {
            false
        };
        if !totp_ok && !recovery_ok {
            state.store.record_login_failure(&rate_key);
            return err_response(DockhandError::Unauthorized);
        }
    }

    state.store.clear_login_failures(&rate_key);
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    let token =
        match state
            .store
            .create_session_with_meta(&user.id, SESSION_TTL_SECS, ua, Some(&ip))
        {
            Ok(t) => t,
            Err(e) => return err_response(e),
        };
    state.store.log_audit(
        Some(&user.id),
        None,
        "auth.login",
        Some(&user.username),
        "ok",
        None,
    );
    let secure = security::is_https(&headers, state.tls_enabled);
    (
        StatusCode::OK,
        [(header::SET_COOKIE, session_cookie(&token, secure))],
        Json(json!({ "user": user })),
    )
        .into_response()
}

async fn auth_logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(cookie_hdr) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
        for part in cookie_hdr.split(';') {
            if let Some(val) = part.trim().strip_prefix(&format!("{SESSION_COOKIE}=")) {
                let _ = state.store.delete_session(val.trim());
            }
        }
    }
    (
        StatusCode::OK,
        [(header::SET_COOKIE, clear_cookie())],
        Json(json!({ "ok": true })),
    )
        .into_response()
}

async fn auth_me(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match state.require_user(&headers) {
        Ok(u) => Json(json!({ "user": u })).into_response(),
        Err(e) => err_response(e),
    }
}

// --- Hosts ---

async fn list_hosts(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    match state.registry.list_host_statuses().await {
        Ok(list) => Json(list).into_response(),
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct AddHostRequest {
    name: String,
    kind: HostKind,
    endpoint: String,
    #[serde(default = "default_poll_ms")]
    poll_interval_ms: u64,
    ssh_auth: Option<SshAuthConfig>,
    ssh_socket_path: Option<String>,
    agent_token: Option<String>,
    #[serde(default)]
    trust_host_key: bool,
}

fn default_poll_ms() -> u64 {
    2000
}

async fn add_host(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<AddHostRequest>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let secrets =
        if req.ssh_auth.is_some() || req.agent_token.is_some() || req.ssh_socket_path.is_some() {
            Some(HostAuthSecrets {
                ssh: req.ssh_auth,
                ssh_socket_path: req.ssh_socket_path,
                agent_token: req.agent_token,
                tls_ca_pem: None,
                tls_cert_pem: None,
                tls_key_pem: None,
            })
        } else {
            None
        };
    let host = match state.store.add_host(
        &req.name,
        req.kind,
        &req.endpoint,
        req.poll_interval_ms,
        secrets.as_ref(),
    ) {
        Ok(h) => h,
        Err(e) => return err_response(e),
    };
    let connect_res = state
        .registry
        .connect_host(&host.id, req.trust_host_key)
        .await;
    state.store.log_audit(
        Some(&user.id),
        Some(&host.id),
        "host.add",
        Some(&host.name),
        if connect_res.is_ok() { "ok" } else { "error" },
        connect_res.as_ref().err().map(|e| e.to_string()).as_deref(),
    );
    match connect_res {
        Ok(()) => (
            StatusCode::CREATED,
            Json(json!({ "host": host, "connected": true })),
        )
            .into_response(),
        Err(e @ DockhandError::HostKeyUntrusted { .. }) => err_response(e),
        Err(e) => (
            StatusCode::CREATED,
            Json(json!({ "host": host, "connected": false, "warning": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct TestHostRequest {
    endpoint: String,
    #[serde(default)]
    trust: bool,
}

async fn test_host_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<TestHostRequest>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    match SshTunnelHandle::probe_host_key(&req.endpoint, state.store.clone()).await {
        Ok(probe) => {
            if req.trust {
                let _ = state.store.trust_known_host(
                    &probe.host_port,
                    &probe.key_type,
                    &probe.fingerprint_sha256,
                );
            }
            Json(json!({
                "host_port": probe.host_port,
                "key_type": probe.key_type,
                "fingerprint_sha256": probe.fingerprint_sha256,
                "trusted": probe.trusted || req.trust,
                "previous_fingerprint": probe.previous_fingerprint,
            }))
            .into_response()
        }
        Err(e) => err_response(e),
    }
}

async fn connect_host(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Option<Json<serde_json::Value>>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let trust = body
        .and_then(|Json(v)| v.get("trust_host_key").and_then(|b| b.as_bool()))
        .unwrap_or(false);
    match state.registry.connect_host(&id, trust).await {
        Ok(()) => Json(json!({ "connected": true })).into_response(),
        Err(e) => err_response(e),
    }
}

async fn delete_host(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    if let Err(e) = state.store.delete_host(&id) {
        return err_response(e);
    }
    state.registry.remove_host(&id).await;
    state.store.log_audit(
        Some(&user.id),
        Some(&id),
        "host.delete",
        Some(&id),
        "ok",
        None,
    );
    Json(json!({ "ok": true })).into_response()
}

// --- System & Audit ---

async fn system_info(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.system_info().await {
        Ok(info) => Json(info).into_response(),
        Err(e) => err_response(e),
    }
}

async fn system_prune(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.system_prune().await {
        Ok(res) => {
            state.store.log_audit(
                Some(&user.id),
                Some(&q.host),
                "system.prune",
                None,
                "ok",
                None,
            );
            Json(res).into_response()
        }
        Err(e) => {
            state.store.log_audit(
                Some(&user.id),
                Some(&q.host),
                "system.prune",
                None,
                "error",
                Some(&e.to_string()),
            );
            err_response(e)
        }
    }
}

async fn list_audit(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    match state.store.list_audit_logs(100) {
        Ok(entries) => Json(entries).into_response(),
        Err(e) => err_response(e),
    }
}

// --- Containers ---

async fn list_containers(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    let mut containers = match backend.list_containers(true).await {
        Ok(c) => c,
        Err(e) => return err_response(e),
    };
    let pinned = state
        .store
        .list_pinned_containers(&user.id, &q.host)
        .unwrap_or_default();
    let history = state.registry.history_for(&q.host).await;

    for c in &mut containers {
        c.pinned = pinned.contains(&c.id);
        if let Some(hist_arc) = &history {
            if let Ok(hist) = hist_arc.lock() {
                if let Some(pt) = hist.latest_stats.get(&c.id) {
                    c.cpu_percent = pt.cpu_percent;
                    c.mem_used_bytes = pt.mem_used_bytes;
                    c.mem_limit_bytes = pt.mem_limit_bytes;
                    c.net_rx_bytes_per_sec = pt.net_rx_bytes_per_sec;
                    c.net_tx_bytes_per_sec = pt.net_tx_bytes_per_sec;
                    c.block_read_bytes_per_sec = pt.block_read_bytes_per_sec;
                    c.block_write_bytes_per_sec = pt.block_write_bytes_per_sec;
                }
                if let Some(ch) = hist.container_cpu.get(&c.id) {
                    c.cpu_history = ch.to_vec();
                }
                if let Some(nh) = hist.container_net.get(&c.id) {
                    c.net_history = nh.to_vec();
                }
            }
        }
    }

    // Sort pinned first, then running, then name.
    containers.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| (b.state == "running").cmp(&(a.state == "running")))
            .then_with(|| a.name.cmp(&b.name))
    });
    Json(containers).into_response()
}

async fn create_container(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
    Json(req): Json<CreateContainerRequest>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    let name = req.name.clone();
    match backend.create_container(req).await {
        Ok(id) => {
            state.store.log_audit(
                Some(&user.id),
                Some(&q.host),
                "container.create",
                Some(&name),
                "ok",
                None,
            );
            (StatusCode::CREATED, Json(json!({ "id": id }))).into_response()
        }
        Err(e) => err_response(e),
    }
}

macro_rules! container_action {
    ($fn_name:ident, $method:ident, $audit:literal) => {
        async fn $fn_name(
            State(state): State<AppState>,
            headers: HeaderMap,
            Path(id): Path<String>,
            Query(q): Query<HostQuery>,
        ) -> Response {
            let user = match state.require_user(&headers) {
                Ok(u) => u,
                Err(e) => return err_response(e),
            };
            let backend = match state.registry.backend_for(&q.host).await {
                Ok(b) => b,
                Err(e) => return err_response(e),
            };
            match backend.$method(&id).await {
                Ok(()) => {
                    state.store.log_audit(
                        Some(&user.id),
                        Some(&q.host),
                        $audit,
                        Some(&id),
                        "ok",
                        None,
                    );
                    Json(json!({ "ok": true })).into_response()
                }
                Err(e) => err_response(e),
            }
        }
    };
}

container_action!(start_container, start_container, "container.start");
container_action!(stop_container, stop_container, "container.stop");
container_action!(restart_container, restart_container, "container.restart");
container_action!(pause_container, pause_container, "container.pause");
container_action!(unpause_container, unpause_container, "container.unpause");

async fn remove_container(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<ForceQuery>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.remove_container(&id, q.force).await {
        Ok(()) => {
            state.store.log_audit(
                Some(&user.id),
                Some(&q.host),
                "container.remove",
                Some(&id),
                "ok",
                None,
            );
            Json(json!({ "ok": true })).into_response()
        }
        Err(e) => err_response(e),
    }
}

async fn toggle_pin_container(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<HostQuery>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    match state.store.toggle_pin(&user.id, &q.host, &id) {
        Ok(pinned) => Json(json!({ "pinned": pinned })).into_response(),
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct InspectQuery {
    #[serde(default = "default_host_id")]
    host: String,
    #[serde(default)]
    reveal: bool,
}

async fn inspect_container(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<InspectQuery>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.inspect_container(&id).await {
        Ok(mut val) => {
            let allow_reveal = q.reveal && user.role == UserRole::Admin;
            if allow_reveal {
                state.store.log_audit(
                    Some(&user.id),
                    Some(&q.host),
                    "container.inspect_reveal_secrets",
                    Some(&id),
                    "ok",
                    None,
                );
            } else {
                redact_inspect_json(&mut val);
            }
            Json(val).into_response()
        }
        Err(e) => err_response(e),
    }
}

async fn container_logs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<LogsQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.container_logs(&id, q.tail, q.timestamps).await {
        Ok(logs) => Json(json!({ "logs": logs })).into_response(),
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct ResizeExecRequest {
    exec_id: String,
    cols: u16,
    rows: u16,
}

async fn resize_exec(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
    Json(req): Json<ResizeExecRequest>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.resize_exec(&req.exec_id, req.cols, req.rows).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(e),
    }
}

// --- Images / Volumes / Networks / Compose ---

async fn list_images(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.list_images().await {
        Ok(list) => Json(list).into_response(),
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct SearchImagesQuery {
    #[serde(default = "default_host_id")]
    host: String,
    q: String,
    #[serde(default = "default_search_limit")]
    limit: i32,
}
fn default_search_limit() -> i32 {
    15
}

async fn search_images(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<SearchImagesQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.search_images(&q.q, q.limit).await {
        Ok(list) => Json(list).into_response(),
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct PullImageRequest {
    image: String,
}

#[derive(Deserialize)]
struct PullWsQuery {
    #[serde(default = "default_host_id")]
    host: String,
    image: String,
    platform: Option<String>,
}

async fn ws_pull_image(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<PullWsQuery>,
) -> Response {
    let user = match state.require_role(&headers, UserRole::Operator) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    state.store.log_audit(
        Some(&user.id),
        Some(&q.host),
        "image.pull_stream",
        Some(&q.image),
        "ok",
        q.platform.as_deref(),
    );
    ws.on_upgrade(move |mut socket| async move {
        let backend = match state.registry.backend_for(&q.host).await {
            Ok(b) => b,
            Err(e) => {
                let _ = socket
                    .send(Message::Text(
                        json!({ "status": "Error", "done": true, "error": e.to_string() })
                            .to_string()
                            .into(),
                    ))
                    .await;
                return;
            }
        };
        let mut rx = match backend.pull_image_stream(&q.image, q.platform).await {
            Ok(r) => r,
            Err(e) => {
                let _ = socket
                    .send(Message::Text(
                        json!({ "status": "Error", "done": true, "error": e.to_string() })
                            .to_string()
                            .into(),
                    ))
                    .await;
                return;
            }
        };
        loop {
            tokio::select! {
                ev = rx.recv() => {
                    match ev {
                        Some(msg) => {
                            let done = msg.done;
                            if let Ok(txt) = serde_json::to_string(&msg) {
                                if socket.send(Message::Text(txt.into())).await.is_err() {
                                    break; // disconnect cancels pull
                                }
                            }
                            if done {
                                break;
                            }
                        }
                        None => break,
                    }
                }
                incoming = socket.recv() => {
                    if incoming.is_none() || matches!(incoming, Some(Ok(Message::Close(_)))) {
                        break; // client closed = cancel pull
                    }
                }
            }
        }
    })
}

async fn pull_image(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
    Json(req): Json<PullImageRequest>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.pull_image(&req.image).await {
        Ok(status) => {
            state.store.log_audit(
                Some(&user.id),
                Some(&q.host),
                "image.pull",
                Some(&req.image),
                "ok",
                None,
            );
            Json(json!({ "status": status })).into_response()
        }
        Err(e) => err_response(e),
    }
}

async fn remove_image(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<ForceQuery>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.remove_image(&id, q.force).await {
        Ok(()) => {
            state.store.log_audit(
                Some(&user.id),
                Some(&q.host),
                "image.remove",
                Some(&id),
                "ok",
                None,
            );
            Json(json!({ "ok": true })).into_response()
        }
        Err(e) => err_response(e),
    }
}

async fn list_volumes(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.list_volumes().await {
        Ok(list) => Json(list).into_response(),
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct NameRequest {
    name: String,
    #[serde(default = "default_bridge")]
    driver: String,
}
fn default_bridge() -> String {
    "bridge".into()
}

async fn create_volume(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
    Json(req): Json<NameRequest>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.create_volume(&req.name).await {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => err_response(e),
    }
}

async fn remove_volume(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Query(q): Query<ForceQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.remove_volume(&name, q.force).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(e),
    }
}

async fn list_networks(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.list_networks().await {
        Ok(list) => Json(list).into_response(),
        Err(e) => err_response(e),
    }
}

async fn create_network(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
    Json(req): Json<NameRequest>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.create_network(&req.name, &req.driver).await {
        Ok(n) => (StatusCode::CREATED, Json(n)).into_response(),
        Err(e) => err_response(e),
    }
}

async fn remove_network(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<HostQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.remove_network(&id).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(e),
    }
}

async fn list_compose(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.list_compose_stacks().await {
        Ok(list) => Json(list).into_response(),
        Err(e) => err_response(e),
    }
}

// --- WebSockets ---

async fn ws_telemetry(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    ws.on_upgrade(move |socket| handle_telemetry_ws(socket, state, q.host))
}

async fn handle_telemetry_ws(mut socket: WebSocket, state: AppState, host_id: String) {
    let Ok((mut rx, initial, _guard)) = state.registry.subscribe_telemetry(&host_id).await else {
        return;
    };
    if let Some(snap) = initial {
        if let Ok(text) = serde_json::to_string(&snap) {
            let _ = socket.send(Message::Text(text.into())).await;
        }
    }
    loop {
        tokio::select! {
            res = rx.recv() => {
                match res {
                    Ok(snap) => {
                        if let Ok(text) = serde_json::to_string(&snap) {
                            if socket.send(Message::Text(text.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            msg = socket.recv() => {
                if msg.is_none() || matches!(msg, Some(Ok(Message::Close(_)))) {
                    break;
                }
            }
        }
    }
}

async fn ws_logs(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<LogsQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    ws.on_upgrade(move |socket| handle_logs_ws(socket, state, q.host, id, q.tail, q.timestamps))
}

async fn handle_logs_ws(
    mut socket: WebSocket,
    state: AppState,
    host_id: String,
    container_id: String,
    tail: usize,
    timestamps: bool,
) {
    let Ok(backend) = state.registry.backend_for(&host_id).await else {
        let _ = socket
            .send(Message::Text(
                json!({ "stream": "stderr", "text": "Docker host unavailable\n" })
                    .to_string()
                    .into(),
            ))
            .await;
        return;
    };
    let Ok(mut rx) = backend
        .stream_container_logs(&container_id, tail, timestamps)
        .await
    else {
        return;
    };
    while let Some(frame) = rx.recv().await {
        if let Ok(text) = serde_json::to_string(&frame) {
            if socket.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    }
}

#[derive(Deserialize)]
struct ExecQuery {
    #[serde(default = "default_host_id")]
    host: String,
    shell: Option<String>,
}

async fn ws_exec(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<ExecQuery>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    state.store.log_audit(
        Some(&user.id),
        Some(&q.host),
        "exec.open",
        Some(&id),
        "ok",
        None,
    );
    ws.on_upgrade(move |socket| handle_exec_ws(socket, state, q.host, id, q.shell))
}

#[derive(Serialize)]
struct ExecReadyMsg<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    exec_id: &'a str,
}

async fn handle_exec_ws(
    socket: WebSocket,
    state: AppState,
    host_id: String,
    container_id: String,
    shell: Option<String>,
) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let backend = match state.registry.backend_for(&host_id).await {
        Ok(b) => b,
        Err(e) => {
            let _ = ws_tx
                .send(Message::Text(format!("\r\n[error] {e}\r\n").into()))
                .await;
            return;
        }
    };
    let handle = match backend.start_exec(&container_id, shell).await {
        Ok(h) => h,
        Err(e) => {
            let _ = ws_tx
                .send(Message::Text(format!("\r\n[exec error] {e}\r\n").into()))
                .await;
            return;
        }
    };
    let exec_id = handle.exec_id.clone();
    let mut output_rx = handle.output_rx;
    let input_tx = handle.input_tx;

    if let Ok(ready) = serde_json::to_string(&ExecReadyMsg {
        kind: "ready",
        exec_id: &exec_id,
    }) {
        let _ = ws_tx
            .send(Message::Text(format!("\u{0}{ready}").into()))
            .await;
    }

    let out_task = tokio::spawn(async move {
        while let Some(chunk) = output_rx.recv().await {
            if ws_tx.send(Message::Binary(chunk.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(msg)) = ws_rx.next().await {
        match msg {
            Message::Text(txt) => {
                if let Some(ctrl) = txt.strip_prefix('\u{0}') {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(ctrl) {
                        if v.get("type").and_then(|t| t.as_str()) == Some("resize") {
                            let cols = v.get("cols").and_then(|c| c.as_u64()).unwrap_or(80) as u16;
                            let rows = v.get("rows").and_then(|r| r.as_u64()).unwrap_or(24) as u16;
                            let _ = backend.resize_exec(&exec_id, cols, rows).await;
                            continue;
                        }
                    }
                }
                if input_tx.send(txt.as_bytes().to_vec()).await.is_err() {
                    break;
                }
            }
            Message::Binary(bin) => {
                if input_tx.send(bin.to_vec()).await.is_err() {
                    break;
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
    out_task.abort();
}

async fn ws_events(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    ws.on_upgrade(move |mut socket| async move {
        let Ok(backend) = state.registry.backend_for(&q.host).await else {
            return;
        };
        let Ok(mut rx) = backend.stream_events().await else {
            return;
        };
        while let Some(ev) = rx.recv().await {
            if let Ok(txt) = serde_json::to_string(&ev) {
                if socket.send(Message::Text(txt.into())).await.is_err() {
                    break;
                }
            }
        }
    })
}
