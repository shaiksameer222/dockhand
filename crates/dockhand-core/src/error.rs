use thiserror::Error;

#[derive(Debug, Error)]
pub enum DockhandError {
    #[error("authentication required")]
    Unauthorized,

    #[error("forbidden: {0}")]
    Forbidden(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("bad request: {0}")]
    BadRequest(String),

    #[error("conflict: {0}")]
    Conflict(String),

    #[error("host key verification required")]
    HostKeyUntrusted {
        host_port: String,
        key_type: String,
        fingerprint_sha256: String,
        previous_fingerprint: Option<String>,
    },

    #[error("docker unavailable: {0}")]
    DockerUnavailable(String),

    #[error("ssh error: {0}")]
    Ssh(String),

    #[error("storage error: {0}")]
    Storage(String),

    #[error("crypto error: {0}")]
    Crypto(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("internal error: {0}")]
    Internal(String),
}

pub type Result<T> = std::result::Result<T, DockhandError>;
