use crate::api::{err_response, AppState};
use crate::compose;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::Utc;
use dockhand_core::{totp, DockhandError, GranularPruneRequest, UserRole};
use dockhand_ssh::parse_ssh_config;
use rand::RngCore;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct HostQuery {
    #[serde(default = "default_host")]
    host: String,
}
fn default_host() -> String {
    "local".into()
}

pub fn prod_router() -> Router<AppState> {
    Router::new()
        // Users & RBAC (Admin only)
        .route("/users", get(list_users).post(create_user))
        .route("/users/{id}/role", post(update_user_role))
        .route("/users/{id}", delete(delete_user))
        // TOTP 2FA
        .route("/auth/totp/setup", post(totp_setup))
        .route("/auth/totp/enable", post(totp_enable))
        .route("/auth/totp/disable", post(totp_disable))
        // Sessions
        .route("/sessions", get(list_sessions))
        .route("/sessions/revoke-all", post(revoke_all_sessions))
        .route("/sessions/{prefix}", delete(revoke_session))
        // Personal Access Tokens (PATs)
        .route("/tokens", get(list_tokens).post(create_token))
        .route("/tokens/{id}", delete(revoke_token))
        // SSH config import
        .route("/hosts/ssh-config", get(import_ssh_config))
        // Container power ops
        .route("/containers/bulk", post(bulk_container_action))
        .route("/containers/{id}/top", get(container_top))
        .route("/containers/{id}/diff", get(container_diff))
        // Networks IPAM & attach/detach
        .route("/networks/advanced", post(create_network_full))
        .route("/networks/{id}/connect", post(connect_network))
        .route("/networks/{id}/disconnect", post(disconnect_network))
        // System df & granular prune
        .route("/system/df", get(system_df))
        .route("/system/prune/granular", post(granular_prune))
        // Managed Compose roots & YAML editor
        .route(
            "/compose/roots",
            get(list_compose_roots).post(add_compose_root),
        )
        .route("/compose/roots", delete(delete_compose_root))
        .route("/compose/files", get(list_compose_files))
        .route(
            "/compose/file",
            get(read_compose_file).post(write_compose_file),
        )
        .route("/compose/action", post(compose_action))
        // Persistent metrics & Alerts
        .route("/metrics/history", get(metrics_history))
        .route(
            "/alerts/rules",
            get(list_alert_rules).post(create_alert_rule),
        )
        .route("/alerts/rules/{id}", delete(delete_alert_rule))
        .route("/alerts/rules/{id}/toggle", post(toggle_alert_rule))
        .route("/alerts/history", get(list_alert_history))
        .route("/alerts/history/{id}/ack", post(ack_alert))
}

// --- Users / RBAC ---

async fn list_users(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(e) = state.require_role(&headers, UserRole::Admin) {
        return err_response(e);
    }
    match state.store.list_users() {
        Ok(users) => Json(users).into_response(),
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct CreateUserReq {
    username: String,
    password: String,
    #[serde(default = "default_viewer")]
    role: UserRole,
}
fn default_viewer() -> UserRole {
    UserRole::Viewer
}

async fn create_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateUserReq>,
) -> Response {
    let admin = match state.require_role(&headers, UserRole::Admin) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    match state
        .store
        .create_user(&req.username, &req.password, req.role)
    {
        Ok(user) => {
            state.store.log_audit(
                Some(&admin.id),
                None,
                "user.create",
                Some(&user.username),
                "ok",
                Some(req.role.as_str()),
            );
            (StatusCode::CREATED, Json(user)).into_response()
        }
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct RoleReq {
    role: UserRole,
}

async fn update_user_role(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<RoleReq>,
) -> Response {
    let admin = match state.require_role(&headers, UserRole::Admin) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    match state.store.update_user_role(&id, req.role) {
        Ok(()) => {
            state.store.log_audit(
                Some(&admin.id),
                None,
                "user.role",
                Some(&id),
                "ok",
                Some(req.role.as_str()),
            );
            Json(json!({ "ok": true })).into_response()
        }
        Err(e) => err_response(e),
    }
}

async fn delete_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let admin = match state.require_role(&headers, UserRole::Admin) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    match state.store.delete_user(&id, &admin.id) {
        Ok(()) => {
            state
                .store
                .log_audit(Some(&admin.id), None, "user.delete", Some(&id), "ok", None);
            Json(json!({ "ok": true })).into_response()
        }
        Err(e) => err_response(e),
    }
}

// --- TOTP 2FA ---

async fn totp_setup(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let mut raw = [0u8; 20];
    rand::rng().fill_bytes(&mut raw);
    let secret = totp::encode_secret(&raw);
    let uri = totp::build_otpauth_uri("Dockhand", &user.username, &secret);

    let mut recovery_codes = Vec::with_capacity(8);
    let mut hashes = Vec::with_capacity(8);
    for _ in 0..8 {
        let mut b = [0u8; 5];
        rand::rng().fill_bytes(&mut b);
        let code = format!(
            "{}-{}",
            &hex_encode(&b[..3])[..5],
            &hex_encode(&b[2..])[..5]
        );
        hashes.push(totp::hash_recovery_code(&code));
        recovery_codes.push(code);
    }

    if let Err(e) = state.store.store_totp_secret(&user.id, &secret, &hashes) {
        return err_response(e);
    }
    Json(json!({
        "secret": secret,
        "otpauth_uri": uri,
        "recovery_codes": recovery_codes,
    }))
    .into_response()
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Deserialize)]
struct TotpCodeReq {
    code: String,
}

async fn totp_enable(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<TotpCodeReq>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let secret = match state.store.get_totp_secret(&user.id) {
        Ok(Some((s, _))) => s,
        _ => return err_response(DockhandError::BadRequest("run TOTP setup first".into())),
    };
    let now = Utc::now().timestamp().max(0) as u64;
    if !totp::verify_totp(&secret, &req.code, now) {
        return err_response(DockhandError::BadRequest(
            "invalid verification code".into(),
        ));
    }
    if let Err(e) = state.store.set_totp_enabled(&user.id, true) {
        return err_response(e);
    }
    state.store.log_audit(
        Some(&user.id),
        None,
        "auth.totp_enable",
        Some(&user.username),
        "ok",
        None,
    );
    Json(json!({ "enabled": true })).into_response()
}

async fn totp_disable(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    if let Err(e) = state.store.set_totp_enabled(&user.id, false) {
        return err_response(e);
    }
    state.store.log_audit(
        Some(&user.id),
        None,
        "auth.totp_disable",
        Some(&user.username),
        "ok",
        None,
    );
    Json(json!({ "enabled": false })).into_response()
}

// --- Sessions ---

async fn list_sessions(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let tok = state.extract_cookie_token(&headers);
    match state.store.list_sessions_for_user(&user.id, tok.as_deref()) {
        Ok(list) => Json(list).into_response(),
        Err(e) => err_response(e),
    }
}

async fn revoke_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(prefix): Path<String>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    match state.store.revoke_session_prefix(&user.id, &prefix) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(e),
    }
}

async fn revoke_all_sessions(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let cur = state.extract_cookie_token(&headers);
    match state.store.revoke_all_sessions(&user.id, cur.as_deref()) {
        Ok(removed) => Json(json!({ "revoked": removed })).into_response(),
        Err(e) => err_response(e),
    }
}

// --- Personal Access Tokens ---

async fn list_tokens(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    match state.store.list_api_tokens(&user.id) {
        Ok(list) => Json(list).into_response(),
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct CreateTokenReq {
    name: String,
    #[serde(default = "default_read")]
    scope: String,
    ttl_days: Option<i64>,
}
fn default_read() -> String {
    "read".into()
}

async fn create_token(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateTokenReq>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    // Prevent non-admins from minting higher-privilege tokens
    let max_allowed = match user.role {
        UserRole::Admin => 2,
        UserRole::Operator => 1,
        UserRole::Viewer => 0,
    };
    let requested = match req.scope.as_str() {
        "admin" => 2,
        "operate" => 1,
        _ => 0,
    };
    if requested > max_allowed {
        return err_response(DockhandError::Forbidden(
            "cannot create token with higher scope than your role".into(),
        ));
    }
    match state
        .store
        .create_api_token(&user.id, &req.name, &req.scope, req.ttl_days)
    {
        Ok((info, secret)) => {
            state.store.log_audit(
                Some(&user.id),
                None,
                "token.create",
                Some(&info.name),
                "ok",
                Some(&info.scope),
            );
            (
                StatusCode::CREATED,
                Json(json!({ "token": info, "plaintext": secret })),
            )
                .into_response()
        }
        Err(e) => err_response(e),
    }
}

async fn revoke_token(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    match state.store.revoke_api_token(&user.id, &id) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(e),
    }
}

// --- SSH Config Import ---

async fn import_ssh_config(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(e) = state.require_role(&headers, UserRole::Admin) {
        return err_response(e);
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let cfg_path = std::path::Path::new(&home).join(".ssh/config");
    let Ok(content) = std::fs::read_to_string(cfg_path) else {
        return Json(json!({ "entries": [] })).into_response();
    };
    Json(json!({ "entries": parse_ssh_config(&content) })).into_response()
}

// --- Container Power Ops ---

#[derive(Deserialize)]
struct BulkActionReq {
    ids: Vec<String>,
    action: String, // start | stop | restart | pause | unpause | remove
}

async fn bulk_container_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
    Json(req): Json<BulkActionReq>,
) -> Response {
    let user = match state.require_role(&headers, UserRole::Operator) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    let mut ok = 0usize;
    let mut errors = Vec::new();
    for id in &req.ids {
        let res = match req.action.as_str() {
            "start" => backend.start_container(id).await,
            "stop" => backend.stop_container(id).await,
            "restart" => backend.restart_container(id).await,
            "pause" => backend.pause_container(id).await,
            "unpause" => backend.unpause_container(id).await,
            "remove" => backend.remove_container(id, true).await,
            _ => return err_response(DockhandError::BadRequest("invalid bulk action".into())),
        };
        match res {
            Ok(()) => ok += 1,
            Err(e) => errors.push(format!("{id}: {e}")),
        }
    }
    state.store.log_audit(
        Some(&user.id),
        Some(&q.host),
        &format!("container.bulk_{}", req.action),
        Some(&format!("{} items", req.ids.len())),
        if errors.is_empty() { "ok" } else { "partial" },
        None,
    );
    Json(json!({ "ok": ok, "errors": errors })).into_response()
}

async fn container_top(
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
    match backend.container_top(&id).await {
        Ok(t) => Json(t).into_response(),
        Err(e) => err_response(e),
    }
}

async fn container_diff(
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
    match backend.container_diff(&id).await {
        Ok(d) => Json(d).into_response(),
        Err(e) => err_response(e),
    }
}

// --- Networks IPAM & Attach/Detach ---

#[derive(Deserialize)]
struct NetFullReq {
    name: String,
    #[serde(default = "default_bridge")]
    driver: String,
    subnet: Option<String>,
    gateway: Option<String>,
    #[serde(default)]
    internal: bool,
    #[serde(default = "default_true")]
    attachable: bool,
}
fn default_bridge() -> String {
    "bridge".into()
}
fn default_true() -> bool {
    true
}

async fn create_network_full(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
    Json(req): Json<NetFullReq>,
) -> Response {
    if let Err(e) = state.require_role(&headers, UserRole::Operator) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend
        .create_network_full(
            &req.name,
            &req.driver,
            req.subnet,
            req.gateway,
            req.internal,
            req.attachable,
        )
        .await
    {
        Ok(n) => (StatusCode::CREATED, Json(n)).into_response(),
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct ContainerRefReq {
    container_id: String,
}

async fn connect_network(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<HostQuery>,
    Json(req): Json<ContainerRefReq>,
) -> Response {
    if let Err(e) = state.require_role(&headers, UserRole::Operator) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend
        .connect_container_network(&id, &req.container_id)
        .await
    {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(e),
    }
}

async fn disconnect_network(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<HostQuery>,
    Json(req): Json<ContainerRefReq>,
) -> Response {
    if let Err(e) = state.require_role(&headers, UserRole::Operator) {
        return err_response(e);
    }
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend
        .disconnect_container_network(&id, &req.container_id)
        .await
    {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(e),
    }
}

// --- System df & Granular Prune ---

async fn system_df(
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
    match backend.system_df().await {
        Ok(df) => Json(df).into_response(),
        Err(e) => err_response(e),
    }
}

async fn granular_prune(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
    Json(req): Json<GranularPruneRequest>,
) -> Response {
    let user = match state.require_role(&headers, UserRole::Operator) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let backend = match state.registry.backend_for(&q.host).await {
        Ok(b) => b,
        Err(e) => return err_response(e),
    };
    match backend.granular_prune(req).await {
        Ok(res) => {
            state.store.log_audit(
                Some(&user.id),
                Some(&q.host),
                "system.prune_granular",
                None,
                "ok",
                None,
            );
            Json(res).into_response()
        }
        Err(e) => err_response(e),
    }
}

// --- Managed Compose Roots & YAML Editor ---

async fn list_compose_roots(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    match state.store.list_compose_roots(&q.host) {
        Ok(roots) => Json(roots).into_response(),
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct ComposeRootReq {
    path: String,
}

async fn add_compose_root(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
    Json(req): Json<ComposeRootReq>,
) -> Response {
    if let Err(e) = state.require_role(&headers, UserRole::Admin) {
        return err_response(e);
    }
    let canon = match std::path::Path::new(&req.path).canonicalize() {
        Ok(p) if p.is_dir() => p.to_string_lossy().to_string(),
        _ => return err_response(DockhandError::BadRequest("directory does not exist".into())),
    };
    match state.store.add_compose_root(&q.host, &canon) {
        Ok(()) => (StatusCode::CREATED, Json(json!({ "path": canon }))).into_response(),
        Err(e) => err_response(e),
    }
}

async fn delete_compose_root(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
    Json(req): Json<ComposeRootReq>,
) -> Response {
    if let Err(e) = state.require_role(&headers, UserRole::Admin) {
        return err_response(e);
    }
    match state.store.delete_compose_root(&q.host, &req.path) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(e),
    }
}

async fn list_compose_files(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let roots = state.store.list_compose_roots(&q.host).unwrap_or_default();
    Json(compose::list_files_in_roots(&roots)).into_response()
}

#[derive(Deserialize)]
struct ComposeFileQuery {
    #[serde(default = "default_host")]
    host: String,
    path: String,
    #[serde(default)]
    reveal: bool,
}

async fn read_compose_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<ComposeFileQuery>,
) -> Response {
    let user = match state.require_user(&headers) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let reveal = q.reveal && user.role == UserRole::Admin;
    let roots = state.store.list_compose_roots(&q.host).unwrap_or_default();
    match compose::read_compose_file(&roots, &q.path, reveal) {
        Ok((content, masked)) => {
            Json(json!({ "content": content, "masked": masked })).into_response()
        }
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct WriteComposeReq {
    path: String,
    content: String,
}

async fn write_compose_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
    Json(req): Json<WriteComposeReq>,
) -> Response {
    let user = match state.require_role(&headers, UserRole::Operator) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    let roots = state.store.list_compose_roots(&q.host).unwrap_or_default();
    match compose::write_compose_file(&roots, &req.path, &req.content) {
        Ok(()) => {
            state.store.log_audit(
                Some(&user.id),
                Some(&q.host),
                "compose.save",
                Some(&req.path),
                "ok",
                None,
            );
            Json(json!({ "ok": true })).into_response()
        }
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct ComposeActionReq {
    path: String,
    action: String, // config | up | down | restart | pull
}

async fn compose_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HostQuery>,
    Json(req): Json<ComposeActionReq>,
) -> Response {
    let user = match state.require_role(&headers, UserRole::Operator) {
        Ok(u) => u,
        Err(e) => return err_response(e),
    };
    if q.host != "local" {
        return err_response(DockhandError::BadRequest(
            "local compose runner applies to local host; agent mode planned for remote hosts"
                .into(),
        ));
    }
    let roots = state.store.list_compose_roots(&q.host).unwrap_or_default();
    let res = tokio::task::spawn_blocking(move || {
        compose::run_local_compose(&roots, &req.path, &req.action)
    })
    .await;
    match res {
        Ok(Ok(output)) => {
            state.store.log_audit(
                Some(&user.id),
                Some(&q.host),
                "compose.action",
                None,
                "ok",
                None,
            );
            Json(json!({ "output": output })).into_response()
        }
        Ok(Err(e)) => err_response(e),
        Err(e) => err_response(DockhandError::Internal(e.to_string())),
    }
}

// --- Persistent Metrics History ---

#[derive(Deserialize)]
struct MetricsQuery {
    #[serde(default = "default_host")]
    host: String,
    #[serde(default = "default_window_secs")]
    window_secs: i64,
}
fn default_window_secs() -> i64 {
    3600
}

async fn metrics_history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<MetricsQuery>,
) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let since = Utc::now().timestamp() - q.window_secs.clamp(60, 30 * 86_400);
    match state.store.query_metric_rollups(&q.host, since, 1000) {
        Ok(points) => Json(points).into_response(),
        Err(e) => err_response(e),
    }
}

/// Prometheus exposition format endpoint (`GET /metrics`).
pub async fn prometheus_metrics(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    let mut out = String::new();
    let hosts = state.store.list_hosts().unwrap_or_default();
    out.push_str("# HELP dockhand_host_cpu_percent Host CPU usage percentage\n# TYPE dockhand_host_cpu_percent gauge\n");
    out.push_str("# HELP dockhand_host_mem_used_bytes Host RAM used bytes\n# TYPE dockhand_host_mem_used_bytes gauge\n");
    out.push_str("# HELP dockhand_containers_running Running containers count\n# TYPE dockhand_containers_running gauge\n");

    for h in hosts {
        if let Some(snap) = state.registry.latest_snapshot(&h.id).await {
            let label = format!("host=\"{}\"", h.id.replace('"', ""));
            out.push_str(&format!(
                "dockhand_host_cpu_percent{{{label}}} {:.2}\n",
                snap.host_metrics.cpu_percent
            ));
            out.push_str(&format!(
                "dockhand_host_mem_used_bytes{{{label}}} {}\n",
                snap.host_metrics.mem_used_bytes
            ));
            out.push_str(&format!(
                "dockhand_containers_running{{{label}}} {}\n",
                snap.containers_running
            ));
        }
    }
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/plain; version=0.0.4")],
        out,
    )
        .into_response()
}

// --- Alerts ---

async fn list_alert_rules(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    match state.store.list_alert_rules(None) {
        Ok(list) => Json(list).into_response(),
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct CreateAlertReq {
    #[serde(default = "default_host")]
    host_id: String,
    name: String,
    kind: String,
    threshold: f64,
    webhook_url: Option<String>,
}

async fn create_alert_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateAlertReq>,
) -> Response {
    if let Err(e) = state.require_role(&headers, UserRole::Operator) {
        return err_response(e);
    }
    match state.store.create_alert_rule(
        &req.host_id,
        &req.name,
        &req.kind,
        req.threshold,
        req.webhook_url.as_deref(),
    ) {
        Ok(rule) => (StatusCode::CREATED, Json(rule)).into_response(),
        Err(e) => err_response(e),
    }
}

#[derive(Deserialize)]
struct ToggleReq {
    enabled: bool,
}

async fn toggle_alert_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<ToggleReq>,
) -> Response {
    if let Err(e) = state.require_role(&headers, UserRole::Operator) {
        return err_response(e);
    }
    match state.store.toggle_alert_rule(&id, req.enabled) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(e),
    }
}

async fn delete_alert_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(e) = state.require_role(&headers, UserRole::Operator) {
        return err_response(e);
    }
    match state.store.delete_alert_rule(&id) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(e),
    }
}

async fn list_alert_history(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(e) = state.require_user(&headers) {
        return err_response(e);
    }
    match state.store.list_alert_history(100) {
        Ok(list) => Json(list).into_response(),
        Err(e) => err_response(e),
    }
}

async fn ack_alert(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(e) = state.require_role(&headers, UserRole::Operator) {
        return err_response(e);
    }
    match state.store.acknowledge_alert(id) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_response(e),
    }
}
