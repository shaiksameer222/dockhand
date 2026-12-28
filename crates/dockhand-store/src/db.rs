use crate::VaultCipher;
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use chrono::Utc;
use dockhand_core::{
    AuditLogEntry, DockhandError, HostAuthSecrets, HostKind, HostRecord, KnownHostEntry, Result,
    UserInfo, UserRole,
};
use rand::RngCore;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[derive(Clone)]
pub struct Store {
    pub(crate) conn: Arc<Mutex<Connection>>,
    pub(crate) cipher: VaultCipher,
}

impl Store {
    pub fn open(db_path: &Path, cipher: VaultCipher) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)
            .map_err(|e| DockhandError::Storage(format!("open sqlite: {e}")))?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
            cipher,
        };
        store.migrate()?;
        store.ensure_local_host()?;
        Ok(store)
    }

    pub fn open_in_memory(cipher: VaultCipher) -> Result<Self> {
        let conn = Connection::open_in_memory()
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
            cipher,
        };
        store.migrate()?;
        store.ensure_local_host()?;
        Ok(store)
    }

    pub(crate) fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| DockhandError::Storage("sqlite mutex poisoned".into()))
    }

    fn migrate(&self) -> Result<()> {
        let conn = self.lock()?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS users (
                id TEXT PRIMARY KEY,
                username TEXT UNIQUE NOT NULL,
                password_hash TEXT NOT NULL,
                role TEXT NOT NULL DEFAULT 'admin',
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                expires_at INTEGER NOT NULL,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS hosts (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                endpoint TEXT NOT NULL,
                auth_blob_enc BLOB,
                auth_nonce BLOB,
                poll_interval_ms INTEGER NOT NULL DEFAULT 1000,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS ssh_known_hosts (
                host_port TEXT PRIMARY KEY,
                key_type TEXT NOT NULL,
                fingerprint_sha256 TEXT NOT NULL,
                trusted_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS container_pins (
                user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                host_id TEXT NOT NULL REFERENCES hosts(id) ON DELETE CASCADE,
                container_id TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                PRIMARY KEY (user_id, host_id, container_id)
            );

            CREATE TABLE IF NOT EXISTS compose_roots (
                id TEXT PRIMARY KEY,
                host_id TEXT NOT NULL REFERENCES hosts(id) ON DELETE CASCADE,
                path TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS audit_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id TEXT REFERENCES users(id) ON DELETE SET NULL,
                host_id TEXT,
                action TEXT NOT NULL,
                target TEXT,
                outcome TEXT NOT NULL,
                detail TEXT,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS api_tokens (
                id TEXT PRIMARY KEY,
                user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                token_hash TEXT UNIQUE NOT NULL,
                scope TEXT NOT NULL DEFAULT 'read',
                expires_at INTEGER,
                last_used_at INTEGER,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS metric_rollups (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                host_id TEXT NOT NULL,
                bucket_ts INTEGER NOT NULL,
                cpu_avg REAL NOT NULL,
                mem_used_bytes INTEGER NOT NULL,
                mem_total_bytes INTEGER NOT NULL,
                disk_used_bytes INTEGER NOT NULL,
                disk_total_bytes INTEGER NOT NULL,
                net_rx_bps REAL NOT NULL,
                net_tx_bps REAL NOT NULL,
                containers_running INTEGER NOT NULL,
                containers_total INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_metric_rollups_host_ts
                ON metric_rollups(host_id, bucket_ts);

            CREATE TABLE IF NOT EXISTS alert_rules (
                id TEXT PRIMARY KEY,
                host_id TEXT NOT NULL,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                threshold REAL NOT NULL,
                webhook_url_enc BLOB,
                webhook_nonce BLOB,
                enabled INTEGER NOT NULL DEFAULT 1,
                last_fired_at INTEGER,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS alert_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                rule_id TEXT,
                host_id TEXT NOT NULL,
                severity TEXT NOT NULL,
                title TEXT NOT NULL,
                detail TEXT,
                acknowledged INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS login_attempts (
                key TEXT PRIMARY KEY,
                failures INTEGER NOT NULL DEFAULT 0,
                locked_until INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL
            );
            "#,
        )
        .map_err(|e| DockhandError::Storage(format!("migration failed: {e}")))?;

        // Idempotent column additions for existing v0.1 databases
        for alter in [
            "ALTER TABLE users ADD COLUMN totp_secret_enc BLOB",
            "ALTER TABLE users ADD COLUMN totp_nonce BLOB",
            "ALTER TABLE users ADD COLUMN totp_enabled INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE users ADD COLUMN recovery_hashes_json TEXT",
            "ALTER TABLE sessions ADD COLUMN user_agent TEXT",
            "ALTER TABLE sessions ADD COLUMN ip_addr TEXT",
            "ALTER TABLE sessions ADD COLUMN last_seen_at INTEGER NOT NULL DEFAULT 0",
        ] {
            let _ = conn.execute(alter, []);
        }
        Ok(())
    }

    fn ensure_local_host(&self) -> Result<()> {
        let conn = self.lock()?;
        let exists: i64 = conn
            .query_row("SELECT COUNT(*) FROM hosts WHERE id = 'local'", [], |r| {
                r.get(0)
            })
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        if exists == 0 {
            let endpoint = default_local_socket();
            conn.execute(
                "INSERT INTO hosts (id, name, kind, endpoint, poll_interval_ms, created_at)
                 VALUES ('local', 'Local Engine', 'local', ?1, 1000, ?2)",
                params![endpoint, Utc::now().timestamp()],
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        }
        Ok(())
    }

    // --- Users & Auth ---

    pub fn user_count(&self) -> Result<i64> {
        let conn = self.lock()?;
        conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
            .map_err(|e| DockhandError::Storage(e.to_string()))
    }

    pub fn create_user(&self, username: &str, password: &str, role: UserRole) -> Result<UserInfo> {
        let username = username.trim();
        if username.len() < 3 || username.len() > 64 {
            return Err(DockhandError::BadRequest(
                "username must be 3..=64 characters".into(),
            ));
        }
        if password.len() < 8 {
            return Err(DockhandError::BadRequest(
                "password must be at least 8 characters".into(),
            ));
        }

        let salt = SaltString::generate(&mut OsRng);
        let password_hash = Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map_err(|e| DockhandError::Crypto(format!("hash password: {e}")))?
            .to_string();

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().timestamp();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO users (id, username, password_hash, role, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, username, password_hash, role.as_str(), now],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(err, _)
                if err.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                DockhandError::Conflict("username already exists".into())
            }
            _ => DockhandError::Storage(e.to_string()),
        })?;

        Ok(UserInfo {
            id,
            username: username.to_string(),
            role,
            totp_enabled: false,
            created_at: now,
        })
    }

    pub fn reset_password(&self, username: &str, new_password: &str) -> Result<()> {
        if new_password.len() < 8 {
            return Err(DockhandError::BadRequest(
                "password must be at least 8 characters".into(),
            ));
        }
        let salt = SaltString::generate(&mut OsRng);
        let password_hash = Argon2::default()
            .hash_password(new_password.as_bytes(), &salt)
            .map_err(|e| DockhandError::Crypto(format!("hash password: {e}")))?
            .to_string();
        let conn = self.lock()?;
        let rows = conn
            .execute(
                "UPDATE users SET password_hash = ?1 WHERE username = ?2",
                params![password_hash, username.trim()],
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        if rows == 0 {
            return Err(DockhandError::NotFound("user not found".into()));
        }
        Ok(())
    }

    pub fn verify_credentials(&self, username: &str, password: &str) -> Result<UserInfo> {
        let conn = self.lock()?;
        let row: Option<(String, String, String, String, i64, i64)> = conn
            .query_row(
                "SELECT id, username, password_hash, role, created_at, COALESCE(totp_enabled, 0) FROM users WHERE username = ?1",
                params![username.trim()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let Some((id, uname, hash_str, role_str, created_at, totp_en)) = row else {
            return Err(DockhandError::Unauthorized);
        };
        let parsed = PasswordHash::new(&hash_str)
            .map_err(|_| DockhandError::Crypto("invalid stored password hash".into()))?;
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .map_err(|_| DockhandError::Unauthorized)?;
        Ok(UserInfo {
            id,
            username: uname,
            role: UserRole::parse(&role_str),
            totp_enabled: totp_en != 0,
            created_at,
        })
    }

    pub fn create_session(&self, user_id: &str, ttl_secs: i64) -> Result<String> {
        let mut raw = [0u8; 32];
        rand::rng().fill_bytes(&mut raw);
        let token = hex::encode(raw);
        let token_hash = hash_token(&token);
        let now = Utc::now().timestamp();
        let expires = now + ttl_secs;

        let conn = self.lock()?;
        conn.execute(
            "DELETE FROM sessions WHERE expires_at < ?1",
            params![now],
        )
        .ok();
        conn.execute(
            "INSERT INTO sessions (id, user_id, expires_at, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![token_hash, user_id, expires, now],
        )
        .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(token)
    }

    pub fn validate_session(&self, token: &str) -> Result<Option<UserInfo>> {
        let token_hash = hash_token(token);
        let now = Utc::now().timestamp();
        let conn = self.lock()?;
        let row: Option<(String, String, String, i64, i64)> = conn
            .query_row(
                "SELECT u.id, u.username, u.role, u.created_at, COALESCE(u.totp_enabled, 0)
                 FROM sessions s
                 JOIN users u ON u.id = s.user_id
                 WHERE s.id = ?1 AND s.expires_at >= ?2",
                params![token_hash, now],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        if row.is_some() {
            let _ = conn.execute(
                "UPDATE sessions SET last_seen_at = ?1 WHERE id = ?2",
                params![now, token_hash],
            );
        }
        Ok(row.map(|(id, username, role, created_at, totp_en)| UserInfo {
            id,
            username,
            role: UserRole::parse(&role),
            totp_enabled: totp_en != 0,
            created_at,
        }))
    }

    pub fn delete_session(&self, token: &str) -> Result<()> {
        let token_hash = hash_token(token);
        let conn = self.lock()?;
        conn.execute("DELETE FROM sessions WHERE id = ?1", params![token_hash])
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(())
    }

    // --- Hosts ---

    pub fn list_hosts(&self) -> Result<Vec<HostRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, kind, endpoint, poll_interval_ms, created_at
                 FROM hosts ORDER BY CASE WHEN id = 'local' THEN 0 ELSE 1 END, created_at ASC",
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let iter = stmt
            .query_map([], |r| {
                let kind_str: String = r.get(2)?;
                Ok(HostRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    kind: HostKind::parse(&kind_str),
                    endpoint: r.get(3)?,
                    poll_interval_ms: r.get::<_, i64>(4)?.max(500) as u64,
                    created_at: r.get(5)?,
                })
            })
            .map_err(|e| DockhandError::Storage(e.to_string()))?;

        let mut hosts = Vec::new();
        for item in iter {
            hosts.push(item.map_err(|e| DockhandError::Storage(e.to_string()))?);
        }
        Ok(hosts)
    }

    pub fn get_host_with_secrets(
        &self,
        host_id: &str,
    ) -> Result<(HostRecord, Option<HostAuthSecrets>)> {
        let conn = self.lock()?;
        let row: Option<(
            String,
            String,
            String,
            String,
            Option<Vec<u8>>,
            Option<Vec<u8>>,
            i64,
            i64,
        )> = conn
            .query_row(
                "SELECT id, name, kind, endpoint, auth_blob_enc, auth_nonce, poll_interval_ms, created_at
                 FROM hosts WHERE id = ?1",
                params![host_id],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| DockhandError::Storage(e.to_string()))?;

        let Some((id, name, kind_str, endpoint, enc, nonce, poll_ms, created_at)) = row else {
            return Err(DockhandError::NotFound(format!("host '{host_id}' not found")));
        };
        let secrets = match (enc, nonce) {
            (Some(ct), Some(n)) => {
                let plain = self.cipher.decrypt(&ct, &n)?;
                Some(
                    serde_json::from_slice::<HostAuthSecrets>(&plain)
                        .map_err(|e| DockhandError::Crypto(format!("decode secrets: {e}")))?,
                )
            }
            _ => None,
        };
        Ok((
            HostRecord {
                id,
                name,
                kind: HostKind::parse(&kind_str),
                endpoint,
                poll_interval_ms: poll_ms.max(500) as u64,
                created_at,
            },
            secrets,
        ))
    }

    pub fn add_host(
        &self,
        name: &str,
        kind: HostKind,
        endpoint: &str,
        poll_interval_ms: u64,
        secrets: Option<&HostAuthSecrets>,
    ) -> Result<HostRecord> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().timestamp();
        let (enc, nonce) = match secrets {
            Some(s) => {
                let json = serde_json::to_vec(s)
                    .map_err(|e| DockhandError::Internal(e.to_string()))?;
                let (ct, n) = self.cipher.encrypt(&json)?;
                (Some(ct), Some(n))
            }
            None => (None, None),
        };
        let poll_ms = poll_interval_ms.clamp(500, 60_000) as i64;
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO hosts (id, name, kind, endpoint, auth_blob_enc, auth_nonce, poll_interval_ms, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, name.trim(), kind.as_str(), endpoint.trim(), enc, nonce, poll_ms, now],
        )
        .map_err(|e| DockhandError::Storage(e.to_string()))?;

        Ok(HostRecord {
            id,
            name: name.trim().to_string(),
            kind,
            endpoint: endpoint.trim().to_string(),
            poll_interval_ms: poll_ms as u64,
            created_at: now,
        })
    }

    pub fn delete_host(&self, host_id: &str) -> Result<()> {
        if host_id == "local" {
            return Err(DockhandError::BadRequest(
                "cannot delete built-in local host".into(),
            ));
        }
        let conn = self.lock()?;
        let rows = conn
            .execute("DELETE FROM hosts WHERE id = ?1", params![host_id])
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        if rows == 0 {
            return Err(DockhandError::NotFound("host not found".into()));
        }
        Ok(())
    }

    // --- SSH Known Hosts (TOFU) ---

    pub fn get_known_host(&self, host_port: &str) -> Result<Option<KnownHostEntry>> {
        let conn = self.lock()?;
        let row = conn
            .query_row(
                "SELECT host_port, key_type, fingerprint_sha256, trusted_at
                 FROM ssh_known_hosts WHERE host_port = ?1",
                params![host_port],
                |r| {
                    Ok(KnownHostEntry {
                        host_port: r.get(0)?,
                        key_type: r.get(1)?,
                        fingerprint_sha256: r.get(2)?,
                        trusted_at: r.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(row)
    }

    pub fn trust_known_host(
        &self,
        host_port: &str,
        key_type: &str,
        fingerprint_sha256: &str,
    ) -> Result<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO ssh_known_hosts (host_port, key_type, fingerprint_sha256, trusted_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(host_port) DO UPDATE SET
                key_type = excluded.key_type,
                fingerprint_sha256 = excluded.fingerprint_sha256,
                trusted_at = excluded.trusted_at",
            params![host_port, key_type, fingerprint_sha256, Utc::now().timestamp()],
        )
        .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(())
    }

    // --- Container Pins (per-user, per-host; never mutates Docker labels) ---

    pub fn list_pinned_containers(&self, user_id: &str, host_id: &str) -> Result<HashSet<String>> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT container_id FROM container_pins WHERE user_id = ?1 AND host_id = ?2",
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let iter = stmt
            .query_map(params![user_id, host_id], |r| r.get::<_, String>(0))
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let mut out = HashSet::new();
        for item in iter {
            out.insert(item.map_err(|e| DockhandError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn toggle_pin(&self, user_id: &str, host_id: &str, container_id: &str) -> Result<bool> {
        let conn = self.lock()?;
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM container_pins
                 WHERE user_id = ?1 AND host_id = ?2 AND container_id = ?3",
                params![user_id, host_id, container_id],
                |r| r.get(0),
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        if exists > 0 {
            conn.execute(
                "DELETE FROM container_pins
                 WHERE user_id = ?1 AND host_id = ?2 AND container_id = ?3",
                params![user_id, host_id, container_id],
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
            Ok(false)
        } else {
            conn.execute(
                "INSERT INTO container_pins (user_id, host_id, container_id, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![user_id, host_id, container_id, Utc::now().timestamp()],
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
            Ok(true)
        }
    }

    // --- Compose Roots ---

    pub fn list_compose_roots(&self, host_id: &str) -> Result<Vec<String>> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare("SELECT path FROM compose_roots WHERE host_id = ?1 ORDER BY path ASC")
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let iter = stmt
            .query_map(params![host_id], |r| r.get::<_, String>(0))
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for item in iter {
            out.push(item.map_err(|e| DockhandError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn add_compose_root(&self, host_id: &str, canonical_path: &str) -> Result<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO compose_roots (id, host_id, path, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![
                Uuid::new_v4().to_string(),
                host_id,
                canonical_path,
                Utc::now().timestamp()
            ],
        )
        .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(())
    }

    // --- Audit Logs ---

    pub fn log_audit(
        &self,
        user_id: Option<&str>,
        host_id: Option<&str>,
        action: &str,
        target: Option<&str>,
        outcome: &str,
        detail: Option<&str>,
    ) {
        if let Ok(conn) = self.lock() {
            let _ = conn.execute(
                "INSERT INTO audit_logs (user_id, host_id, action, target, outcome, detail, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    user_id,
                    host_id,
                    action,
                    target,
                    outcome,
                    detail,
                    Utc::now().timestamp()
                ],
            );
        }
    }

    pub fn list_audit_logs(&self, limit: usize) -> Result<Vec<AuditLogEntry>> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, user_id, host_id, action, target, outcome, detail, created_at
                 FROM audit_logs ORDER BY id DESC LIMIT ?1",
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let iter = stmt
            .query_map(params![limit.min(500) as i64], |r| {
                Ok(AuditLogEntry {
                    id: r.get(0)?,
                    user_id: r.get(1)?,
                    host_id: r.get(2)?,
                    action: r.get(3)?,
                    target: r.get(4)?,
                    outcome: r.get(5)?,
                    detail: r.get(6)?,
                    created_at: r.get(7)?,
                })
            })
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for item in iter {
            out.push(item.map_err(|e| DockhandError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    // --- Settings ---

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT value_json FROM settings WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| DockhandError::Storage(e.to_string()))
    }

    pub fn set_setting(&self, key: &str, value_json: &str) -> Result<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![key, value_json, Utc::now().timestamp()],
        )
        .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(())
    }
}

pub(crate) fn hash_token(token: &str) -> String {
    let mut h = Sha256::new();
    h.update(token.as_bytes());
    hex::encode(h.finalize())
}

fn default_local_socket() -> String {
    if let Ok(dh) = std::env::var("DOCKER_HOST") {
        if !dh.trim().is_empty() {
            return dh;
        }
    }
    #[cfg(windows)]
    {
        return "npipe:////./pipe/docker_engine".into();
    }
    #[cfg(not(windows))]
    {
        if std::path::Path::new("/var/run/docker.sock").exists() {
            return "unix:///var/run/docker.sock".into();
        }
        if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR") {
            let rootless = format!("{runtime}/docker.sock");
            if std::path::Path::new(&rootless).exists() {
                return format!("unix://{rootless}");
            }
        }
        "unix:///var/run/docker.sock".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dockhand_core::SshAuthConfig;

    #[test]
    fn user_auth_and_session_lifecycle() {
        let store = Store::open_in_memory(VaultCipher::from_bytes([1u8; 32])).unwrap();
        let u = store
            .create_user("admin", "correct horse battery staple", UserRole::Admin)
            .unwrap();
        assert_eq!(store.user_count().unwrap(), 1);
        assert!(store.verify_credentials("admin", "wrong-pass").is_err());
        let ok = store
            .verify_credentials("admin", "correct horse battery staple")
            .unwrap();
        assert_eq!(ok.id, u.id);

        let token = store.create_session(&u.id, 3600).unwrap();
        assert!(store.validate_session(&token).unwrap().is_some());
        store.delete_session(&token).unwrap();
        assert!(store.validate_session(&token).unwrap().is_none());
    }

    #[test]
    fn host_secrets_encrypted_at_rest_and_pins_cascade() {
        let store = Store::open_in_memory(VaultCipher::from_bytes([9u8; 32])).unwrap();
        let user = store
            .create_user("alice", "supersecretpass", UserRole::Admin)
            .unwrap();
        let secrets = HostAuthSecrets {
            ssh: Some(SshAuthConfig::PrivateKey {
                private_key_pem: "PRIVATE-KEY-MATERIAL".into(),
                passphrase: Some("my-pass".into()),
            }),
            ssh_socket_path: None,
            agent_token: None,
            tls_ca_pem: None,
            tls_cert_pem: None,
            tls_key_pem: None,
        };
        let host = store
            .add_host("prod-1", HostKind::Ssh, "ubuntu@10.0.0.5:22", 2000, Some(&secrets))
            .unwrap();

        // Raw DB blob must not contain plaintext key material.
        {
            let conn = store.lock().unwrap();
            let blob: Vec<u8> = conn
                .query_row(
                    "SELECT auth_blob_enc FROM hosts WHERE id = ?1",
                    params![&host.id],
                    |r| r.get(0),
                )
                .unwrap();
            let lossy = String::from_utf8_lossy(&blob);
            assert!(!lossy.contains("PRIVATE-KEY-MATERIAL"));
        }

        // Toggle pin -> true, toggle again -> false.
        assert!(store.toggle_pin(&user.id, &host.id, "abc123").unwrap());
        assert_eq!(
            store.list_pinned_containers(&user.id, &host.id).unwrap().len(),
            1
        );
        // Deleting host cascades container_pins.
        store.delete_host(&host.id).unwrap();
        assert_eq!(
            store.list_pinned_containers(&user.id, &host.id).unwrap().len(),
            0
        );
    }
}
