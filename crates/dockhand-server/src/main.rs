mod api;
mod api_prod;
mod cli_client;
mod compose;
mod registry;
mod security;
mod setup_tool;
mod tui;

use api::{api_router, AppState};
use axum::body::Body;
use axum::extract::State;
use axum::http::{header, StatusCode, Uri};
use axum::middleware;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use clap::{Parser, Subcommand};
use cli_client::{CliConfig, RemoteProfile};
use dockhand_store::{Store, VaultCipher};
use rand::RngCore;
use registry::HostRegistry;
use rust_embed::RustEmbed;
use serde_json::json;
use std::net::SocketAddr;
use std::path::PathBuf;
use tower_http::trace::TraceLayer;
use tracing::{info, warn};

#[derive(RustEmbed)]
#[folder = "../../web/dist"]
struct WebAssets;

#[derive(Parser)]
#[command(
    name = "dockhand",
    version,
    about = "Dockhand — Docker Control Center (Interactive TUI + Web Server)"
)]
struct Cli {
    /// Directory for SQLite DB and vault master key.
    #[arg(long, env = "DOCKHAND_DATA_DIR", default_value_os_t = default_data_dir())]
    data_dir: PathBuf,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Open the interactive TUI (default when run with no command).
    Tui {
        /// Optional server URL override (e.g. http://192.168.1.50:8080).
        #[arg(long, env = "DOCKHAND_URL")]
        url: Option<String>,
        /// Optional API token (`dhk_...`) override.
        #[arg(long, env = "DOCKHAND_TOKEN")]
        token: Option<String>,
    },
    /// Save a remote Dockhand server and open the interactive TUI.
    Connect {
        url: String,
        #[arg(long)]
        token: String,
        #[arg(long, default_value = "default")]
        name: String,
    },
    /// Install Dockhand on this system (handles binary placement, service setup, and Docker permissions).
    Install {
        /// Install & start as a systemd service (no `usermod -aG docker` required!).
        #[arg(long, default_value_t = false)]
        service: bool,
        /// Install to ~/.local/bin/dockhand without sudo (for TUI or rootless Docker).
        #[arg(long, default_value_t = false)]
        user: bool,
        /// Listen address when using --service.
        #[arg(long, default_value = "127.0.0.1:8080")]
        bind: String,
        /// Also add the current user to the `docker` group (`usermod -aG docker`).
        #[arg(long, default_value_t = false)]
        grant_docker_access: bool,
        /// Non-interactive mode.
        #[arg(short, long, default_value_t = false)]
        yes: bool,
    },
    /// Diagnose installation, Docker socket access, and permissions.
    Doctor,
    /// Run the Dockhand web control center server.
    Serve {
        /// Listen address (defaults to localhost for safety).
        #[arg(long, env = "DOCKHAND_BIND", default_value = "127.0.0.1:8080")]
        bind: SocketAddr,
        /// Mark deployment as TLS-enabled (sets Secure cookies behind HTTPS proxy or TLS).
        #[arg(long, env = "DOCKHAND_TLS_ENABLED", default_value_t = false)]
        tls_enabled: bool,
    },
    /// User management commands.
    User {
        #[command(subcommand)]
        action: UserAction,
    },
    /// Vault encryption key management.
    Vault {
        #[command(subcommand)]
        action: VaultAction,
    },
    /// Print version information.
    Version,
}

#[derive(Subcommand)]
enum UserAction {
    ResetPassword {
        #[arg(long)]
        username: String,
        #[arg(long)]
        password: String,
    },
}

#[derive(Subcommand)]
enum VaultAction {
    /// Rotate master encryption key and re-encrypt all stored secrets in SQLite.
    Rotate,
}

fn default_data_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        return PathBuf::from(xdg).join("dockhand");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".local/share/dockhand");
    }
    PathBuf::from("./data")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let db_path = cli.data_dir.join("dockhand.db");
    let key_path = cli.data_dir.join("master.key");

    match cli.command.unwrap_or(Commands::Tui {
        url: None,
        token: None,
    }) {
        Commands::Version => {
            println!("dockhand {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Commands::Doctor => setup_tool::cmd_doctor(),
        Commands::Install {
            service,
            user,
            bind,
            grant_docker_access,
            yes,
        } => setup_tool::cmd_install(service, user, &bind, grant_docker_access, yes),
        Commands::Tui { url, token } => {
            let override_prof = match (url, token) {
                (Some(u), Some(t)) => Some((
                    "cli".into(),
                    RemoteProfile {
                        url: u.trim_end_matches('/').to_string(),
                        token: t,
                        default_host: "local".into(),
                    },
                )),
                _ => None,
            };
            tui::run_tui(override_prof).await
        }
        Commands::Connect { url, token, name } => {
            let prof = RemoteProfile {
                url: url.trim_end_matches('/').to_string(),
                token: token.trim().to_string(),
                default_host: "local".into(),
            };
            let mut cfg = CliConfig::load().unwrap_or_default();
            cfg.remotes.insert(name.clone(), prof.clone());
            cfg.default_remote = Some(name.clone());
            cfg.save()?;
            tui::run_tui(Some((name, prof))).await
        }
        Commands::User {
            action: UserAction::ResetPassword { username, password },
        } => {
            let cipher = VaultCipher::load_or_create(&key_path)?;
            let store = Store::open(&db_path, cipher)?;
            store.reset_password(&username, &password)?;
            println!("Password reset for '{username}'.");
            Ok(())
        }
        Commands::Vault {
            action: VaultAction::Rotate,
        } => {
            let old_cipher = VaultCipher::load_or_create(&key_path)?;
            let store = Store::open(&db_path, old_cipher)?;
            let mut new_key = [0u8; 32];
            rand::rng().fill_bytes(&mut new_key);
            let new_cipher = VaultCipher::from_bytes(new_key);
            let count = store.rotate_vault_key(&new_cipher)?;
            let backup_path = key_path.with_extension("key.bak");
            if key_path.exists() {
                std::fs::copy(&key_path, &backup_path)?;
            }
            let encoded: String = new_key.iter().map(|b| format!("{b:02x}")).collect();
            std::fs::write(&key_path, encoded)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600))?;
            }
            println!("Rotated master key and re-encrypted {count} vault record(s).");
            Ok(())
        }
        Commands::Serve { bind, tls_enabled } => {
            tracing_subscriber::fmt()
                .with_env_filter(
                    tracing_subscriber::EnvFilter::try_from_default_env()
                        .unwrap_or_else(|_| "dockhand_server=info,tower_http=info".into()),
                )
                .init();

            let cipher = VaultCipher::load_or_create(&key_path)?;
            let store = Store::open(&db_path, cipher)?;
            if let setup_tool::SocketStatus::PermissionDenied(sock) =
                setup_tool::check_docker_socket()
            {
                warn!("{}", setup_tool::permission_fix_hint(&sock));
            }
            let registry = HostRegistry::new(store.clone());
            registry.bootstrap().await;

            let bootstrap_token =
                if !bind.ip().is_loopback() && store.user_count().unwrap_or(0) == 0 {
                    let mut raw = [0u8; 16];
                    rand::rng().fill_bytes(&mut raw);
                    let tok: String = raw.iter().map(|b| format!("{b:02x}")).collect();
                    warn!(
                        bootstrap_token = %tok,
                        "Fresh install bound to non-loopback address! Enter this bootstrap token during initial setup."
                    );
                    Some(tok)
                } else {
                    None
                };

            let state = AppState {
                store,
                registry,
                bootstrap_token,
                tls_enabled,
            };

            let app = Router::new()
                .route("/healthz", get(healthz))
                .route("/readyz", get(readyz))
                .route("/metrics", get(api_prod::prometheus_metrics))
                .with_state(state.clone())
                .nest("/api/v1", api_router(state))
                .fallback(static_handler)
                .layer(middleware::from_fn(security::csrf_origin_check))
                .layer(middleware::from_fn(security::security_headers))
                .layer(TraceLayer::new_for_http());

            info!(%bind, data_dir = %cli.data_dir.display(), "starting Dockhand Control Center");
            let listener = tokio::net::TcpListener::bind(bind).await?;
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await?;
            info!("Dockhand stopped gracefully");
            Ok(())
        }
    }
}

async fn healthz() -> Response {
    (StatusCode::OK, Json(json!({ "status": "ok" }))).into_response()
}

async fn readyz(State(state): State<AppState>) -> Response {
    let db_ok = state.store.user_count().is_ok();
    let docker_connected = state.registry.has_connected_host().await;
    let status = if db_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(json!({
            "db_ok": db_ok,
            "docker_connected": docker_connected,
        })),
    )
        .into_response()
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };
    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

async fn static_handler(uri: Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');
    let path = if raw_path.is_empty() {
        "index.html"
    } else {
        raw_path
    };

    if let Some(content) = WebAssets::get(path) {
        let mime = content.metadata.mimetype();
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .body(Body::from(content.data.into_owned()))
            .unwrap();
    }

    if !path.starts_with("api/") {
        if let Some(index) = WebAssets::get("index.html") {
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .body(Body::from(index.data.into_owned()))
                .unwrap();
        }
    }

    Html(
        "<!doctype html><html><body style='background:#211e1e;color:#f3f0ef;font-family:sans-serif;padding:40px'>\
        <h2>Dockhand web assets not embedded</h2>\
        <p>Run <code>make build-web</code> and rebuild with Cargo.</p></body></html>",
    )
    .into_response()
}
