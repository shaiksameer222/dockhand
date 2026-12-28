use crate::db::hash_token;
use crate::Store;
use chrono::Utc;
use dockhand_core::{
    AlertEvent, AlertRule, ApiTokenInfo, DockhandError, MetricRollupPoint, Result, SessionInfo,
    UserInfo, UserRole,
};
use rand::RngCore;
use rusqlite::{params, OptionalExtension};
use uuid::Uuid;

impl Store {
    // --- User Management (RBAC) ---

    pub fn list_users(&self) -> Result<Vec<UserInfo>> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, username, role, COALESCE(totp_enabled, 0), created_at
                 FROM users ORDER BY created_at ASC",
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| {
                let role: String = r.get(2)?;
                Ok(UserInfo {
                    id: r.get(0)?,
                    username: r.get(1)?,
                    role: UserRole::parse(&role),
                    totp_enabled: r.get::<_, i64>(3)? != 0,
                    created_at: r.get(4)?,
                })
            })
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| DockhandError::Storage(e.to_string()))
    }

    pub fn update_user_role(&self, user_id: &str, role: UserRole) -> Result<()> {
        let conn = self.lock()?;
        let n = conn
            .execute(
                "UPDATE users SET role = ?1 WHERE id = ?2",
                params![role.as_str(), user_id],
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        if n == 0 {
            return Err(DockhandError::NotFound("user not found".into()));
        }
        Ok(())
    }

    pub fn delete_user(&self, user_id: &str, acting_user_id: &str) -> Result<()> {
        if user_id == acting_user_id {
            return Err(DockhandError::BadRequest(
                "cannot delete the currently signed-in account".into(),
            ));
        }
        let conn = self.lock()?;
        let n = conn
            .execute("DELETE FROM users WHERE id = ?1", params![user_id])
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        if n == 0 {
            return Err(DockhandError::NotFound("user not found".into()));
        }
        Ok(())
    }

    // --- TOTP 2FA ---

    pub fn store_totp_secret(
        &self,
        user_id: &str,
        secret_base32: &str,
        recovery_hashes: &[String],
    ) -> Result<()> {
        let (ct, nonce) = self.cipher.encrypt(secret_base32.as_bytes())?;
        let recovery_json = serde_json::to_string(recovery_hashes)
            .map_err(|e| DockhandError::Internal(e.to_string()))?;
        let conn = self.lock()?;
        conn.execute(
            "UPDATE users SET totp_secret_enc = ?1, totp_nonce = ?2, recovery_hashes_json = ?3, totp_enabled = 0
             WHERE id = ?4",
            params![ct, nonce, recovery_json, user_id],
        )
        .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn get_totp_secret(&self, user_id: &str) -> Result<Option<(String, bool)>> {
        let conn = self.lock()?;
        let row: Option<(Option<Vec<u8>>, Option<Vec<u8>>, i64)> = conn
            .query_row(
                "SELECT totp_secret_enc, totp_nonce, COALESCE(totp_enabled, 0) FROM users WHERE id = ?1",
                params![user_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let Some((Some(ct), Some(nonce), enabled)) = row else {
            return Ok(None);
        };
        let plain = self.cipher.decrypt(&ct, &nonce)?;
        let secret = String::from_utf8(plain)
            .map_err(|_| DockhandError::Crypto("invalid utf8 in totp secret".into()))?;
        Ok(Some((secret, enabled != 0)))
    }

    pub fn set_totp_enabled(&self, user_id: &str, enabled: bool) -> Result<()> {
        let conn = self.lock()?;
        if enabled {
            conn.execute(
                "UPDATE users SET totp_enabled = 1 WHERE id = ?1",
                params![user_id],
            )
        } else {
            conn.execute(
                "UPDATE users SET totp_enabled = 0, totp_secret_enc = NULL, totp_nonce = NULL, recovery_hashes_json = NULL
                 WHERE id = ?1",
                params![user_id],
            )
        }
        .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn consume_recovery_code(&self, user_id: &str, code_hash: &str) -> Result<bool> {
        let conn = self.lock()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT recovery_hashes_json FROM users WHERE id = ?1",
                params![user_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| DockhandError::Storage(e.to_string()))?
            .flatten();
        let Some(json) = raw else {
            return Ok(false);
        };
        let mut hashes: Vec<String> = serde_json::from_str(&json).unwrap_or_default();
        if let Some(pos) = hashes.iter().position(|h| h == code_hash) {
            hashes.remove(pos);
            let updated = serde_json::to_string(&hashes)
                .map_err(|e| DockhandError::Internal(e.to_string()))?;
            conn.execute(
                "UPDATE users SET recovery_hashes_json = ?1 WHERE id = ?2",
                params![updated, user_id],
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
            return Ok(true);
        }
        Ok(false)
    }

    // --- Session Manager ---

    pub fn create_session_with_meta(
        &self,
        user_id: &str,
        ttl_secs: i64,
        user_agent: Option<&str>,
        ip_addr: Option<&str>,
    ) -> Result<String> {
        let mut raw = [0u8; 32];
        rand::rng().fill_bytes(&mut raw);
        let token = hex::encode(raw);
        let token_hash = hash_token(&token);
        let now = Utc::now().timestamp();
        let expires = now + ttl_secs;

        let conn = self.lock()?;
        conn.execute("DELETE FROM sessions WHERE expires_at < ?1", params![now])
            .ok();
        conn.execute(
            "INSERT INTO sessions (id, user_id, expires_at, created_at, user_agent, ip_addr, last_seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?4)",
            params![token_hash, user_id, expires, now, user_agent, ip_addr],
        )
        .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(token)
    }

    pub fn list_sessions_for_user(
        &self,
        user_id: &str,
        current_token: Option<&str>,
    ) -> Result<Vec<SessionInfo>> {
        let cur_hash = current_token.map(hash_token);
        let now = Utc::now().timestamp();
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, user_id, user_agent, ip_addr, COALESCE(last_seen_at, created_at), expires_at, created_at
                 FROM sessions WHERE user_id = ?1 AND expires_at >= ?2
                 ORDER BY last_seen_at DESC",
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![user_id, now], |r| {
                let id_hash: String = r.get(0)?;
                let is_current = cur_hash.as_deref() == Some(id_hash.as_str());
                Ok(SessionInfo {
                    id_prefix: id_hash.chars().take(12).collect(),
                    user_id: r.get(1)?,
                    user_agent: r.get(2)?,
                    ip_addr: r.get(3)?,
                    last_seen_at: r.get(4)?,
                    expires_at: r.get(5)?,
                    created_at: r.get(6)?,
                    is_current,
                })
            })
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| DockhandError::Storage(e.to_string()))
    }

    pub fn revoke_session_prefix(&self, user_id: &str, id_prefix: &str) -> Result<()> {
        if id_prefix.len() < 8 {
            return Err(DockhandError::BadRequest("invalid session prefix".into()));
        }
        let pattern = format!("{id_prefix}%");
        let conn = self.lock()?;
        conn.execute(
            "DELETE FROM sessions WHERE user_id = ?1 AND id LIKE ?2",
            params![user_id, pattern],
        )
        .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn revoke_all_sessions(&self, user_id: &str, keep_current: Option<&str>) -> Result<usize> {
        let conn = self.lock()?;
        let n = if let Some(tok) = keep_current {
            let cur_hash = hash_token(tok);
            conn.execute(
                "DELETE FROM sessions WHERE user_id = ?1 AND id != ?2",
                params![user_id, cur_hash],
            )
        } else {
            conn.execute("DELETE FROM sessions WHERE user_id = ?1", params![user_id])
        }
        .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(n)
    }

    // --- Scoped Personal Access Tokens (PATs) ---

    pub fn create_api_token(
        &self,
        user_id: &str,
        name: &str,
        scope: &str,
        ttl_days: Option<i64>,
    ) -> Result<(ApiTokenInfo, String)> {
        let scope = match scope {
            "read" | "operate" | "admin" => scope,
            _ => return Err(DockhandError::BadRequest("scope must be read, operate, or admin".into())),
        };
        let mut raw = [0u8; 24];
        rand::rng().fill_bytes(&mut raw);
        let secret_token = format!("dhk_{}", hex::encode(raw));
        let token_hash = hash_token(&secret_token);
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().timestamp();
        let expires_at = ttl_days.map(|d| now + d.max(1) * 86_400);

        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO api_tokens (id, user_id, name, token_hash, scope, expires_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, user_id, name.trim(), token_hash, scope, expires_at, now],
        )
        .map_err(|e| DockhandError::Storage(e.to_string()))?;

        Ok((
            ApiTokenInfo {
                id,
                name: name.trim().to_string(),
                scope: scope.to_string(),
                expires_at,
                last_used_at: None,
                created_at: now,
            },
            secret_token,
        ))
    }

    pub fn list_api_tokens(&self, user_id: &str) -> Result<Vec<ApiTokenInfo>> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, scope, expires_at, last_used_at, created_at
                 FROM api_tokens WHERE user_id = ?1 ORDER BY created_at DESC",
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![user_id], |r| {
                Ok(ApiTokenInfo {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    scope: r.get(2)?,
                    expires_at: r.get(3)?,
                    last_used_at: r.get(4)?,
                    created_at: r.get(5)?,
                })
            })
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| DockhandError::Storage(e.to_string()))
    }

    pub fn revoke_api_token(&self, user_id: &str, token_id: &str) -> Result<()> {
        let conn = self.lock()?;
        let n = conn
            .execute(
                "DELETE FROM api_tokens WHERE id = ?1 AND user_id = ?2",
                params![token_id, user_id],
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        if n == 0 {
            return Err(DockhandError::NotFound("API token not found".into()));
        }
        Ok(())
    }

    pub fn validate_api_token(&self, token: &str) -> Result<Option<(UserInfo, String)>> {
        if !token.starts_with("dhk_") {
            return Ok(None);
        }
        let token_hash = hash_token(token);
        let now = Utc::now().timestamp();
        let conn = self.lock()?;
        let row: Option<(String, String, String, String, i64, i64, String)> = conn
            .query_row(
                "SELECT t.id, u.id, u.username, u.role, u.created_at, COALESCE(u.totp_enabled, 0), t.scope
                 FROM api_tokens t
                 JOIN users u ON u.id = t.user_id
                 WHERE t.token_hash = ?1 AND (t.expires_at IS NULL OR t.expires_at >= ?2)",
                params![token_hash, now],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let Some((tid, uid, username, role_str, created_at, totp_en, scope)) = row else {
            return Ok(None);
        };
        let _ = conn.execute(
            "UPDATE api_tokens SET last_used_at = ?1 WHERE id = ?2",
            params![now, tid],
        );
        Ok(Some((
            UserInfo {
                id: uid,
                username,
                role: UserRole::parse(&role_str),
                totp_enabled: totp_en != 0,
                created_at,
            },
            scope,
        )))
    }

    // --- Persistent Dual-Bucket Login Rate Limiting ---

    pub fn check_login_allowed(&self, key: &str) -> Result<()> {
        let now = Utc::now().timestamp();
        let conn = self.lock()?;
        let locked_until: Option<i64> = conn
            .query_row(
                "SELECT locked_until FROM login_attempts WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        if let Some(until) = locked_until {
            if until > now {
                let wait = until - now;
                return Err(DockhandError::BadRequest(format!(
                    "too many failed attempts; retry in {wait}s"
                )));
            }
        }
        Ok(())
    }

    pub fn record_login_failure(&self, key: &str) {
        let now = Utc::now().timestamp();
        if let Ok(conn) = self.lock() {
            let prev: i64 = conn
                .query_row(
                    "SELECT failures FROM login_attempts WHERE key = ?1 AND updated_at > ?2",
                    params![key, now - 900],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let failures = prev + 1;
            let lock_secs = if failures >= 10 {
                300
            } else if failures >= 6 {
                60
            } else if failures >= 4 {
                15
            } else {
                0
            };
            let locked_until = if lock_secs > 0 { now + lock_secs } else { 0 };
            let _ = conn.execute(
                "INSERT INTO login_attempts (key, failures, locked_until, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(key) DO UPDATE SET
                    failures = excluded.failures,
                    locked_until = excluded.locked_until,
                    updated_at = excluded.updated_at",
                params![key, failures, locked_until, now],
            );
        }
    }

    pub fn clear_login_failures(&self, key: &str) {
        if let Ok(conn) = self.lock() {
            let _ = conn.execute("DELETE FROM login_attempts WHERE key = ?1", params![key]);
        }
    }

    // --- Compose Roots management ---

    pub fn delete_compose_root(&self, host_id: &str, path: &str) -> Result<()> {
        let conn = self.lock()?;
        conn.execute(
            "DELETE FROM compose_roots WHERE host_id = ?1 AND path = ?2",
            params![host_id, path],
        )
        .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(())
    }

    // --- Persistent Metric Rollups ---

    #[allow(clippy::too_many_arguments)]
    pub fn insert_metric_rollup(
        &self,
        host_id: &str,
        bucket_ts: i64,
        cpu_avg: f64,
        mem_used: u64,
        mem_total: u64,
        disk_used: u64,
        disk_total: u64,
        net_rx_bps: f64,
        net_tx_bps: f64,
        running: usize,
        total: usize,
    ) {
        if let Ok(conn) = self.lock() {
            let _ = conn.execute(
                "INSERT INTO metric_rollups
                 (host_id, bucket_ts, cpu_avg, mem_used_bytes, mem_total_bytes, disk_used_bytes, disk_total_bytes, net_rx_bps, net_tx_bps, containers_running, containers_total)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    host_id,
                    bucket_ts,
                    cpu_avg,
                    mem_used as i64,
                    mem_total as i64,
                    disk_used as i64,
                    disk_total as i64,
                    net_rx_bps,
                    net_tx_bps,
                    running as i64,
                    total as i64
                ],
            );
            // Retain 30 days of rollups automatically
            let cutoff = bucket_ts - 30 * 86_400;
            let _ = conn.execute(
                "DELETE FROM metric_rollups WHERE bucket_ts < ?1",
                params![cutoff],
            );
        }
    }

    pub fn query_metric_rollups(
        &self,
        host_id: &str,
        since_ts: i64,
        limit: usize,
    ) -> Result<Vec<MetricRollupPoint>> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT bucket_ts, cpu_avg, mem_used_bytes, mem_total_bytes, disk_used_bytes, disk_total_bytes, net_rx_bps, net_tx_bps, containers_running, containers_total
                 FROM metric_rollups
                 WHERE host_id = ?1 AND bucket_ts >= ?2
                 ORDER BY bucket_ts ASC
                 LIMIT ?3",
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![host_id, since_ts, limit.min(2000) as i64], |r| {
                Ok(MetricRollupPoint {
                    bucket_ts: r.get(0)?,
                    cpu_avg: r.get(1)?,
                    mem_used_bytes: r.get::<_, i64>(2)?.max(0) as u64,
                    mem_total_bytes: r.get::<_, i64>(3)?.max(0) as u64,
                    disk_used_bytes: r.get::<_, i64>(4)?.max(0) as u64,
                    disk_total_bytes: r.get::<_, i64>(5)?.max(0) as u64,
                    net_rx_bytes_per_sec: r.get(6)?,
                    net_tx_bytes_per_sec: r.get(7)?,
                    containers_running: r.get::<_, i64>(8)?.max(0) as usize,
                    containers_total: r.get::<_, i64>(9)?.max(0) as usize,
                })
            })
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| DockhandError::Storage(e.to_string()))
    }

    // --- Alert Rules & History ---

    pub fn list_alert_rules(&self, host_id: Option<&str>) -> Result<Vec<AlertRule>> {
        let conn = self.lock()?;
        let sql = if host_id.is_some() {
            "SELECT id, host_id, name, kind, threshold, webhook_url_enc, enabled, last_fired_at, created_at
             FROM alert_rules WHERE host_id = ?1 ORDER BY created_at DESC"
        } else {
            "SELECT id, host_id, name, kind, threshold, webhook_url_enc, enabled, last_fired_at, created_at
             FROM alert_rules ORDER BY created_at DESC"
        };
        let mut stmt = conn
            .prepare(sql)
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let map_row = |r: &rusqlite::Row<'_>| {
            let enc: Option<Vec<u8>> = r.get(5)?;
            Ok(AlertRule {
                id: r.get(0)?,
                host_id: r.get(1)?,
                name: r.get(2)?,
                kind: r.get(3)?,
                threshold: r.get(4)?,
                webhook_configured: enc.is_some(),
                enabled: r.get::<_, i64>(6)? != 0,
                last_fired_at: r.get(7)?,
                created_at: r.get(8)?,
            })
        };
        let mut out = Vec::new();
        if let Some(h) = host_id {
            let iter = stmt
                .query_map(params![h], map_row)
                .map_err(|e| DockhandError::Storage(e.to_string()))?;
            for item in iter {
                out.push(item.map_err(|e| DockhandError::Storage(e.to_string()))?);
            }
        } else {
            let iter = stmt
                .query_map([], map_row)
                .map_err(|e| DockhandError::Storage(e.to_string()))?;
            for item in iter {
                out.push(item.map_err(|e| DockhandError::Storage(e.to_string()))?);
            }
        }
        Ok(out)
    }

    pub fn create_alert_rule(
        &self,
        host_id: &str,
        name: &str,
        kind: &str,
        threshold: f64,
        webhook_url: Option<&str>,
    ) -> Result<AlertRule> {
        if !matches!(
            kind,
            "host_cpu_gt" | "host_mem_gt" | "host_disk_gt" | "container_down" | "container_oom"
        ) {
            return Err(DockhandError::BadRequest("unsupported alert rule kind".into()));
        }
        let (enc, nonce) = match webhook_url.map(str::trim).filter(|s| !s.is_empty()) {
            Some(url) => {
                if !url.starts_with("http://") && !url.starts_with("https://") {
                    return Err(DockhandError::BadRequest(
                        "webhook URL must start with http:// or https://".into(),
                    ));
                }
                let (ct, n) = self.cipher.encrypt(url.as_bytes())?;
                (Some(ct), Some(n))
            }
            None => (None, None),
        };
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().timestamp();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO alert_rules (id, host_id, name, kind, threshold, webhook_url_enc, webhook_nonce, enabled, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8)",
            params![id, host_id, name.trim(), kind, threshold, enc, nonce, now],
        )
        .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(AlertRule {
            id,
            host_id: host_id.to_string(),
            name: name.trim().to_string(),
            kind: kind.to_string(),
            threshold,
            webhook_configured: webhook_url.map(|s| !s.trim().is_empty()).unwrap_or(false),
            enabled: true,
            last_fired_at: None,
            created_at: now,
        })
    }

    pub fn get_alert_webhook(&self, rule_id: &str) -> Result<Option<String>> {
        let conn = self.lock()?;
        let row: Option<(Option<Vec<u8>>, Option<Vec<u8>>)> = conn
            .query_row(
                "SELECT webhook_url_enc, webhook_nonce FROM alert_rules WHERE id = ?1",
                params![rule_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let Some((Some(ct), Some(n))) = row else {
            return Ok(None);
        };
        let plain = self.cipher.decrypt(&ct, &n)?;
        Ok(String::from_utf8(plain).ok())
    }

    pub fn mark_alert_fired(&self, rule_id: &str, ts: i64) {
        if let Ok(conn) = self.lock() {
            let _ = conn.execute(
                "UPDATE alert_rules SET last_fired_at = ?1 WHERE id = ?2",
                params![ts, rule_id],
            );
        }
    }

    pub fn toggle_alert_rule(&self, rule_id: &str, enabled: bool) -> Result<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE alert_rules SET enabled = ?1 WHERE id = ?2",
            params![if enabled { 1 } else { 0 }, rule_id],
        )
        .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn delete_alert_rule(&self, rule_id: &str) -> Result<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM alert_rules WHERE id = ?1", params![rule_id])
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn record_alert_event(
        &self,
        rule_id: Option<&str>,
        host_id: &str,
        severity: &str,
        title: &str,
        detail: Option<&str>,
    ) {
        if let Ok(conn) = self.lock() {
            let _ = conn.execute(
                "INSERT INTO alert_history (rule_id, host_id, severity, title, detail, acknowledged, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
                params![rule_id, host_id, severity, title, detail, Utc::now().timestamp()],
            );
        }
    }

    pub fn list_alert_history(&self, limit: usize) -> Result<Vec<AlertEvent>> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, rule_id, host_id, severity, title, detail, acknowledged, created_at
                 FROM alert_history ORDER BY id DESC LIMIT ?1",
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![limit.min(500) as i64], |r| {
                Ok(AlertEvent {
                    id: r.get(0)?,
                    rule_id: r.get(1)?,
                    host_id: r.get(2)?,
                    severity: r.get(3)?,
                    title: r.get(4)?,
                    detail: r.get(5)?,
                    acknowledged: r.get::<_, i64>(6)? != 0,
                    created_at: r.get(7)?,
                })
            })
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| DockhandError::Storage(e.to_string()))
    }

    pub fn acknowledge_alert(&self, event_id: i64) -> Result<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE alert_history SET acknowledged = 1 WHERE id = ?1",
            params![event_id],
        )
        .map_err(|e| DockhandError::Storage(e.to_string()))?;
        Ok(())
    }

    // --- Vault Key Rotation ---

    pub fn rotate_vault_key(&self, new_cipher: &crate::VaultCipher) -> Result<usize> {
        let conn = self.lock()?;
        let mut rotated = 0usize;

        // Rotate host secrets
        let host_rows: Vec<(String, Vec<u8>, Vec<u8>)> = {
            let mut stmt = conn
                .prepare("SELECT id, auth_blob_enc, auth_nonce FROM hosts WHERE auth_blob_enc IS NOT NULL")
                .map_err(|e| DockhandError::Storage(e.to_string()))?;
            let iter = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map_err(|e| DockhandError::Storage(e.to_string()))?;
            iter.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| DockhandError::Storage(e.to_string()))?
        };
        for (id, ct, n) in host_rows {
            let plain = self.cipher.decrypt(&ct, &n)?;
            let (new_ct, new_n) = new_cipher.encrypt(&plain)?;
            conn.execute(
                "UPDATE hosts SET auth_blob_enc = ?1, auth_nonce = ?2 WHERE id = ?3",
                params![new_ct, new_n, id],
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
            rotated += 1;
        }

        // Rotate alert webhooks
        let alert_rows: Vec<(String, Vec<u8>, Vec<u8>)> = {
            let mut stmt = conn
                .prepare("SELECT id, webhook_url_enc, webhook_nonce FROM alert_rules WHERE webhook_url_enc IS NOT NULL")
                .map_err(|e| DockhandError::Storage(e.to_string()))?;
            let iter = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map_err(|e| DockhandError::Storage(e.to_string()))?;
            iter.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| DockhandError::Storage(e.to_string()))?
        };
        for (id, ct, n) in alert_rows {
            let plain = self.cipher.decrypt(&ct, &n)?;
            let (new_ct, new_n) = new_cipher.encrypt(&plain)?;
            conn.execute(
                "UPDATE alert_rules SET webhook_url_enc = ?1, webhook_nonce = ?2 WHERE id = ?3",
                params![new_ct, new_n, id],
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
            rotated += 1;
        }

        // Rotate TOTP secrets
        let user_rows: Vec<(String, Vec<u8>, Vec<u8>)> = {
            let mut stmt = conn
                .prepare("SELECT id, totp_secret_enc, totp_nonce FROM users WHERE totp_secret_enc IS NOT NULL")
                .map_err(|e| DockhandError::Storage(e.to_string()))?;
            let iter = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map_err(|e| DockhandError::Storage(e.to_string()))?;
            iter.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| DockhandError::Storage(e.to_string()))?
        };
        for (id, ct, n) in user_rows {
            let plain = self.cipher.decrypt(&ct, &n)?;
            let (new_ct, new_n) = new_cipher.encrypt(&plain)?;
            conn.execute(
                "UPDATE users SET totp_secret_enc = ?1, totp_nonce = ?2 WHERE id = ?3",
                params![new_ct, new_n, id],
            )
            .map_err(|e| DockhandError::Storage(e.to_string()))?;
            rotated += 1;
        }

        Ok(rotated)
    }
}
