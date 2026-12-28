use dockhand_core::{DockhandError, Result, SshAuthConfig};
use dockhand_docker::BollardBackend;
use dockhand_store::Store;
use russh::client::{self, Handle, Handler};
use russh::keys::{decode_secret_key, HashAlg, PublicKeyOrCertificate};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::copy_bidirectional;
use tokio::sync::Semaphore;
use uuid::Uuid;

/// Maximum concurrent SSH channels per session (leaves headroom under OpenSSH's default `MaxSessions 10`).
pub const SSH_CHANNEL_BUDGET: usize = 8;

/// Maximum concurrent one-shot stats requests over SSH (leaves room for interactive exec & logs).
pub const SSH_STATS_CONCURRENCY: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshEndpoint {
    pub user: String,
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Clone)]
pub struct SshProbeResult {
    pub host_port: String,
    pub key_type: String,
    pub fingerprint_sha256: String,
    pub trusted: bool,
    pub previous_fingerprint: Option<String>,
}

/// Parses `user@host`, `user@host:2222`, or `ssh://user@host:22`.
pub fn parse_ssh_endpoint(raw: &str) -> Result<SshEndpoint> {
    let stripped = raw.trim().trim_start_matches("ssh://");
    let (user, rest) = stripped
        .split_once('@')
        .ok_or_else(|| DockhandError::BadRequest("SSH endpoint must be user@host[:port]".into()))?;
    if user.is_empty() || rest.is_empty() {
        return Err(DockhandError::BadRequest("invalid SSH user or host".into()));
    }
    let (host, port) = if let Some((h, p)) = rest.rsplit_once(':') {
        let port = p
            .parse::<u16>()
            .map_err(|_| DockhandError::BadRequest("invalid SSH port".into()))?;
        (h.to_string(), port)
    } else {
        (rest.to_string(), 22)
    };
    if host.is_empty() {
        return Err(DockhandError::BadRequest("SSH host cannot be empty".into()));
    }
    Ok(SshEndpoint {
        user: user.to_string(),
        host,
        port,
    })
}

struct TofuHandler {
    host_port: String,
    store: Store,
    accept_unknown: bool,
    observed: Arc<Mutex<Option<(String, String, Option<String>)>>>,
}

impl Handler for TofuHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> std::result::Result<bool, Self::Error> {
        let (key_type, fingerprint) = match server_public_key {
            PublicKeyOrCertificate::PublicKey { key, .. } => (
                key.algorithm().to_string(),
                key.fingerprint(HashAlg::Sha256).to_string(),
            ),
            PublicKeyOrCertificate::Certificate(cert) => (
                cert.algorithm().to_string(),
                cert.public_key().fingerprint(HashAlg::Sha256).to_string(),
            ),
        };
        let known = self.store.get_known_host(&self.host_port).ok().flatten();

        match known {
            Some(entry) if entry.fingerprint_sha256 == fingerprint => {
                *self.observed.lock().unwrap() = Some((key_type, fingerprint, None));
                Ok(true)
            }
            Some(entry) => {
                // Key changed — refuse unless explicitly re-trusted!
                *self.observed.lock().unwrap() =
                    Some((key_type, fingerprint, Some(entry.fingerprint_sha256)));
                Ok(false)
            }
            None => {
                *self.observed.lock().unwrap() = Some((key_type.clone(), fingerprint.clone(), None));
                if self.accept_unknown {
                    let _ = self
                        .store
                        .trust_known_host(&self.host_port, &key_type, &fingerprint);
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
        }
    }
}

/// Keeps the SSH session and temporary local Unix socket bridge alive while connected.
pub struct SshTunnelHandle {
    pub backend: Arc<BollardBackend>,
    pub local_socket_path: PathBuf,
    pub remote_socket_path: String,
    pub active_channels: Arc<AtomicUsize>,
    session: Arc<Handle<TofuHandler>>,
    _bridge_task: tokio::task::JoinHandle<()>,
}

impl Drop for SshTunnelHandle {
    fn drop(&mut self) {
        self._bridge_task.abort();
        let _ = std::fs::remove_file(&self.local_socket_path);
        if let Some(dir) = self.local_socket_path.parent() {
            let _ = std::fs::remove_dir(dir);
        }
    }
}

impl SshTunnelHandle {
    /// Connects to a remote host over SSH (`russh`), enforces TOFU host key verification,
    /// bridges `/var/run/docker.sock` via `direct-streamlocal@openssh.com` with a `<= 8`
    /// channel budget semaphore, and returns a version-negotiated `BollardBackend`.
    pub async fn connect(
        endpoint_str: &str,
        auth: &SshAuthConfig,
        remote_socket_override: Option<&str>,
        store: Store,
        trust_host_key: bool,
    ) -> Result<Self> {
        let ep = parse_ssh_endpoint(endpoint_str)?;
        let host_port = format!("{}:{}", ep.host, ep.port);
        let observed = Arc::new(Mutex::new(None));

        let config = Arc::new(client::Config {
            inactivity_timeout: Some(Duration::from_secs(120)),
            keepalive_interval: Some(Duration::from_secs(20)),
            keepalive_max: 3,
            ..Default::default()
        });

        let handler = TofuHandler {
            host_port: host_port.clone(),
            store: store.clone(),
            accept_unknown: trust_host_key,
            observed: observed.clone(),
        };

        let mut session = client::connect(config, (ep.host.as_str(), ep.port), handler)
            .await
            .map_err(|e| {
                if let Some((key_type, fp, prev)) = observed.lock().ok().and_then(|g| g.clone()) {
                    if prev.is_some() || !trust_host_key {
                        return DockhandError::HostKeyUntrusted {
                            host_port: host_port.clone(),
                            key_type,
                            fingerprint_sha256: fp,
                            previous_fingerprint: prev,
                        };
                    }
                }
                DockhandError::Ssh(format!("SSH connect failed to {host_port}: {e}"))
            })?;

        authenticate(&mut session, &ep.user, auth).await?;

        let remote_socket_path = remote_socket_override
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| "/var/run/docker.sock".into());

        // Verify direct-streamlocal works up front (surfaces AllowStreamLocalForwarding errors early).
        let probe_channel = session
            .channel_open_direct_streamlocal(&remote_socket_path)
            .await
            .map_err(|e| {
                DockhandError::Ssh(format!(
                    "direct-streamlocal to {remote_socket_path} failed ({e}). Ensure AllowStreamLocalForwarding yes is enabled in sshd_config and the SSH user can access Docker."
                ))
            })?;
        drop(probe_channel);

        let session = Arc::new(session);
        let bridge_task_session = session.clone();
        let remote_sock_clone = remote_socket_path.clone();

        let active_channels = Arc::new(AtomicUsize::new(0));
        let active_for_bridge = active_channels.clone();

        #[cfg(unix)]
        let (local_socket_path, bridge_task) = {
            let dir = std::env::temp_dir().join(format!("dockhand-ssh-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&dir)?;
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
            }
            let sock_path = dir.join("docker.sock");
            let listener = tokio::net::UnixListener::bind(&sock_path)?;
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&sock_path, std::fs::Permissions::from_mode(0o600))?;
            }

            let sem = Arc::new(Semaphore::new(SSH_CHANNEL_BUDGET));
            let task = tokio::spawn(async move {
                loop {
                    let Ok((mut local_stream, _)) = listener.accept().await else {
                        break;
                    };
                    let Ok(permit) = sem.clone().acquire_owned().await else {
                        break;
                    };
                    let sess = bridge_task_session.clone();
                    let remote = remote_sock_clone.clone();
                    let counter = active_for_bridge.clone();
                    tokio::spawn(async move {
                        let _permit = permit;
                        let Ok(channel) = sess.channel_open_direct_streamlocal(&remote).await else {
                            return;
                        };
                        counter.fetch_add(1, Ordering::Relaxed);
                        let mut remote_stream = channel.into_stream();
                        let _ = copy_bidirectional(&mut local_stream, &mut remote_stream).await;
                        counter.fetch_sub(1, Ordering::Relaxed);
                    });
                }
            });
            (sock_path, task)
        };

        #[cfg(not(unix))]
        return Err(DockhandError::Ssh(
            "SSH Unix socket bridge is currently supported on Unix server hosts".into(),
        ));

        let label = format!("ssh direct-streamlocal ({host_port})");
        let backend = BollardBackend::connect_unix_tunnel(
            local_socket_path.to_string_lossy().as_ref(),
            label,
            SSH_STATS_CONCURRENCY,
        )
        .await?;

        Ok(Self {
            backend: Arc::new(backend),
            local_socket_path,
            remote_socket_path,
            active_channels,
            session,
            _bridge_task: bridge_task,
        })
    }

    /// Reads lightweight host OS metrics (`/proc/meminfo` & `df -B1 /`) over a single exec channel.
    pub async fn sample_remote_os_metrics(&self) -> Option<dockhand_core::HostMetrics> {
        let mut ch = self.session.channel_open_session().await.ok()?;
        let cmd = "sh -c 'awk \"/MemTotal|MemAvailable/{print \\$1,\\$2}\" /proc/meminfo; echo ---; df -B1 / | tail -n 1'";
        ch.exec(true, cmd).await.ok()?;
        let mut buf = Vec::new();
        while let Some(msg) = ch.wait().await {
            match msg {
                russh::ChannelMsg::Data { ref data } => buf.extend_from_slice(data),
                russh::ChannelMsg::Eof | russh::ChannelMsg::Close => break,
                _ => {}
            }
        }
        let text = String::from_utf8_lossy(&buf);
        let (mem_part, df_part) = text.split_once("---")?;
        let (mut mem_total_kb, mut mem_avail_kb) = (0u64, 0u64);
        for line in mem_part.lines() {
            let mut p = line.split_whitespace();
            match (p.next(), p.next().and_then(|v| v.parse::<u64>().ok())) {
                (Some("MemTotal:"), Some(v)) => mem_total_kb = v,
                (Some("MemAvailable:"), Some(v)) => mem_avail_kb = v,
                _ => {}
            }
        }
        let df_fields: Vec<&str> = df_part.split_whitespace().collect();
        let disk_total = df_fields.get(1).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let disk_used = df_fields.get(2).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);

        let mem_total = mem_total_kb.saturating_mul(1024);
        let mem_used = mem_total_kb.saturating_sub(mem_avail_kb).saturating_mul(1024);
        Some(dockhand_core::HostMetrics {
            available: mem_total > 0 || disk_total > 0,
            source: "ssh-proc".into(),
            cpu_percent: 0.0,
            mem_used_bytes: mem_used,
            mem_total_bytes: mem_total,
            disk_used_bytes: disk_used,
            disk_total_bytes: disk_total,
            disk_mount: "/".into(),
            ..Default::default()
        })
    }

    /// Probes an SSH host to retrieve its server key fingerprint for TOFU confirmation UI.
    pub async fn probe_host_key(endpoint_str: &str, store: Store) -> Result<SshProbeResult> {
        let ep = parse_ssh_endpoint(endpoint_str)?;
        let host_port = format!("{}:{}", ep.host, ep.port);
        let observed = Arc::new(Mutex::new(None));
        let config = Arc::new(client::Config::default());
        let handler = TofuHandler {
            host_port: host_port.clone(),
            store: store.clone(),
            accept_unknown: false,
            observed: observed.clone(),
        };
        let _ = client::connect(config, (ep.host.as_str(), ep.port), handler).await;
        let known = store.get_known_host(&host_port)?;
        let Some((key_type, fingerprint_sha256, prev)) =
            observed.lock().ok().and_then(|g| g.clone())
        else {
            return Err(DockhandError::Ssh(format!(
                "could not connect to {host_port} to fetch SSH host key"
            )));
        };
        let trusted = known
            .as_ref()
            .map(|k| k.fingerprint_sha256 == fingerprint_sha256)
            .unwrap_or(false);
        Ok(SshProbeResult {
            host_port,
            key_type,
            fingerprint_sha256,
            trusted,
            previous_fingerprint: prev,
        })
    }
}

async fn authenticate(
    session: &mut Handle<TofuHandler>,
    user: &str,
    auth: &SshAuthConfig,
) -> Result<()> {
    let ok = match auth {
        SshAuthConfig::Password { password } => session
            .authenticate_password(user, password)
            .await
            .map_err(|e| DockhandError::Ssh(format!("password auth failed: {e}")))?
            .success(),
        SshAuthConfig::PrivateKey {
            private_key_pem,
            passphrase,
        } => {
            let key = decode_secret_key(private_key_pem, passphrase.as_deref())
                .map_err(|e| DockhandError::Ssh(format!("invalid private key: {e}")))?;
            let key_with_alg =
                russh::keys::PrivateKeyWithHashAlg::new(Arc::new(key), Some(HashAlg::Sha512));
            session
                .authenticate_publickey(user, key_with_alg)
                .await
                .map_err(|e| DockhandError::Ssh(format!("public key auth failed: {e}")))?
                .success()
        }
        SshAuthConfig::Agent => {
            return Err(DockhandError::Ssh(
                "SSH agent forwarding is not yet wired; provide a private key or password".into(),
            ));
        }
    };
    if !ok {
        return Err(DockhandError::Ssh(
            "SSH authentication rejected by remote server".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ssh_endpoints() {
        let ep = parse_ssh_endpoint("ubuntu@10.0.0.4:2222").unwrap();
        assert_eq!(ep.user, "ubuntu");
        assert_eq!(ep.host, "10.0.0.4");
        assert_eq!(ep.port, 2222);

        let ep2 = parse_ssh_endpoint("ssh://root@prod.example.com").unwrap();
        assert_eq!(ep2.port, 22);
        assert!(parse_ssh_endpoint("missing-user.com").is_err());
    }
}
