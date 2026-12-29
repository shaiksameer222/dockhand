use anyhow::{bail, Context, Result};
use http::{header, Method, Request};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteProfile {
    pub url: String,
    pub token: String,
    #[serde(default = "default_host")]
    pub default_host: String,
}

fn default_host() -> String {
    "local".into()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CliConfig {
    pub default_remote: Option<String>,
    #[serde(default)]
    pub remotes: BTreeMap<String, RemoteProfile>,
}

impl CliConfig {
    pub fn default_path() -> PathBuf {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg).join("dockhand/cli.json");
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".config/dockhand/cli.json");
        }
        PathBuf::from("./dockhand-cli.json")
    }

    pub fn load() -> Result<Self> {
        let path = Self::default_path();
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(&path)
            .with_context(|| format!("failed reading {}", path.display()))?;
        let cfg = serde_json::from_str(&raw)
            .with_context(|| format!("invalid JSON in {}", path.display()))?;
        Ok(cfg)
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::default_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let raw = serde_json::to_string_pretty(self)?;
        std::fs::write(&path, raw)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    pub fn resolve(&self, name: Option<&str>) -> Result<(String, RemoteProfile)> {
        let key = name
            .map(String::from)
            .or_else(|| std::env::var("DOCKHAND_REMOTE").ok())
            .or_else(|| self.default_remote.clone());

        if let (Ok(env_url), Ok(env_tok)) = (
            std::env::var("DOCKHAND_URL"),
            std::env::var("DOCKHAND_TOKEN"),
        ) {
            if !env_url.trim().is_empty() && name.is_none() {
                return Ok((
                    "env".into(),
                    RemoteProfile {
                        url: env_url.trim_end_matches('/').to_string(),
                        token: env_tok.trim().to_string(),
                        default_host: std::env::var("DOCKHAND_HOST")
                            .unwrap_or_else(|_| "local".into()),
                    },
                ));
            }
        }

        let Some(key) = key else {
            bail!(
                "No remote Dockhand server configured.\nRun: dockhand remote add prod https://your-server:8080 --token dhk_..."
            );
        };
        let profile = self.remotes.get(&key).cloned().with_context(|| {
            format!("remote profile '{key}' not found; run `dockhand remote list`")
        })?;
        Ok((key, profile))
    }
}

pub struct RemoteClient {
    base_url: String,
    token: String,
}

impl RemoteClient {
    pub fn new(profile: &RemoteProfile) -> Self {
        Self {
            base_url: profile.url.trim_end_matches('/').to_string(),
            token: profile.token.clone(),
        }
    }

    pub async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        timeout_secs: u64,
    ) -> Result<Value> {
        let uri = format!("{}{}", self.base_url, path);
        let payload = body.map(|b| b.to_string()).unwrap_or_default();

        let res = tokio::time::timeout(Duration::from_secs(timeout_secs), async {
            let https = hyper_rustls::HttpsConnectorBuilder::new()
                .with_webpki_roots()
                .https_or_http()
                .enable_http1()
                .build();
            let client: hyper_util::client::legacy::Client<_, String> =
                hyper_util::client::legacy::Client::builder(hyper_util::rt::TokioExecutor::new())
                    .build(https);

            let mut builder = Request::builder()
                .method(method)
                .uri(&uri)
                .header(
                    header::USER_AGENT,
                    concat!("dockhand-cli/", env!("CARGO_PKG_VERSION")),
                )
                .header(header::CONTENT_TYPE, "application/json");
            if !self.token.is_empty() {
                builder = builder.header(header::AUTHORIZATION, format!("Bearer {}", self.token));
            }
            let req = builder.body(payload)?;
            let resp = client.request(req).await?;
            let status = resp.status();
            let bytes = http_body_to_bytes(resp.into_body()).await?;
            let text = String::from_utf8_lossy(&bytes).to_string();
            Ok::<_, anyhow::Error>((status, text))
        })
        .await
        .with_context(|| format!("request timed out contacting {uri}"))??;

        let (status, text) = res;
        let parsed: Value = if text.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }))
        };

        if !status.is_success() {
            let msg = parsed
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or(&text);
            bail!("HTTP {status}: {msg}");
        }
        Ok(parsed)
    }

    pub async fn get(&self, path: &str) -> Result<Value> {
        self.request(Method::GET, path, None, 20).await
    }

    pub async fn post(&self, path: &str, body: Value) -> Result<Value> {
        self.request(Method::POST, path, Some(body), 60).await
    }

    pub async fn delete(&self, path: &str) -> Result<Value> {
        self.request(Method::DELETE, path, None, 30).await
    }
}

async fn http_body_to_bytes(body: hyper::body::Incoming) -> Result<Vec<u8>> {
    use futures_util::StreamExt;
    use std::pin::Pin;
    use std::task::{Context as TaskCtx, Poll};

    struct FrameStream(hyper::body::Incoming);
    impl futures_util::Stream for FrameStream {
        type Item = std::result::Result<hyper::body::Frame<hyper::body::Bytes>, hyper::Error>;
        fn poll_next(mut self: Pin<&mut Self>, cx: &mut TaskCtx<'_>) -> Poll<Option<Self::Item>> {
            use hyper::body::Body;
            Pin::new(&mut self.0).poll_frame(cx)
        }
    }

    let mut stream = FrameStream(body);
    let mut out = Vec::new();
    while let Some(frame) = stream.next().await {
        if let Ok(data) = frame?.into_data() {
            out.extend_from_slice(&data);
        }
    }
    Ok(out)
}

pub fn print_table(headers: &[&str], rows: &[Vec<String>]) {
    let mut widths: Vec<usize> = headers.iter().map(|h| h.len()).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if i < widths.len() {
                widths[i] = widths[i].max(cell.len());
            }
        }
    }
    let header_line: Vec<String> = headers
        .iter()
        .enumerate()
        .map(|(i, h)| format!("{:width$}", h, width = widths[i]))
        .collect();
    println!("{}", header_line.join("  "));
    let sep: Vec<String> = widths.iter().map(|w| "─".repeat(*w)).collect();
    println!("{}", sep.join("  "));
    for row in rows {
        let line: Vec<String> = row
            .iter()
            .enumerate()
            .map(|(i, c)| format!("{:width$}", c, width = widths.get(i).copied().unwrap_or(0)))
            .collect();
        println!("{}", line.join("  "));
    }
}

pub fn format_bytes_short(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".into();
    }
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx < units.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{val:.0} {}", units[idx])
    } else {
        format!("{val:.1} {}", units[idx])
    }
}

pub fn urlencoding(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_and_resolve() {
        let mut cfg = CliConfig::default();
        cfg.remotes.insert(
            "prod".into(),
            RemoteProfile {
                url: "https://docker.example.com".into(),
                token: "dhk_test".into(),
                default_host: "local".into(),
            },
        );
        cfg.default_remote = Some("prod".into());
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: CliConfig = serde_json::from_str(&json).unwrap();
        let (name, prof) = parsed.resolve(None).unwrap();
        assert_eq!(name, "prod");
        assert_eq!(prof.url, "https://docker.example.com");
    }

    #[test]
    fn formats_bytes_cleanly() {
        assert_eq!(format_bytes_short(0), "0 B");
        assert_eq!(format_bytes_short(512), "512 B");
        assert_eq!(format_bytes_short(2 * 1024 * 1024), "2.0 MB");
    }
}
