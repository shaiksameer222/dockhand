use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshConfigEntry {
    pub alias: String,
    pub hostname: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub identity_file: Option<String>,
    pub proxy_jump: Option<String>,
}

/// Parses an OpenSSH `~/.ssh/config` file into importable host candidates.
/// Skips wildcard entries (`*`, `?`).
pub fn parse_ssh_config(content: &str) -> Vec<SshConfigEntry> {
    let mut entries = Vec::new();
    let mut cur: Option<SshConfigEntry> = None;

    for raw in content.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(2, |c: char| c.is_whitespace() || c == '=');
        let key = parts.next().unwrap_or("").trim().to_ascii_lowercase();
        let val = parts.next().unwrap_or("").trim().trim_matches('"');
        if key == "host" {
            if let Some(prev) = cur.take() {
                entries.push(prev);
            }
            if val.contains('*') || val.contains('?') || val.is_empty() {
                continue;
            }
            let alias = val.split_whitespace().next().unwrap_or(val).to_string();
            cur = Some(SshConfigEntry {
                alias,
                hostname: None,
                user: None,
                port: None,
                identity_file: None,
                proxy_jump: None,
            });
            continue;
        }
        if let Some(entry) = cur.as_mut() {
            match key.as_str() {
                "hostname" => entry.hostname = Some(val.to_string()),
                "user" => entry.user = Some(val.to_string()),
                "port" => entry.port = val.parse().ok(),
                "identityfile" => entry.identity_file = Some(val.to_string()),
                "proxyjump" => entry.proxy_jump = Some(val.to_string()),
                _ => {}
            }
        }
    }
    if let Some(prev) = cur.take() {
        entries.push(prev);
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ssh_config_ignoring_wildcards() {
        let cfg = r#"
Host *
    ServerAliveInterval 30

Host prod-api
    HostName 10.0.1.25
    User deploy
    Port 2222
    IdentityFile ~/.ssh/id_ed25519
    ProxyJump bastion.example.com
"#;
        let out = parse_ssh_config(cfg);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].alias, "prod-api");
        assert_eq!(out[0].hostname.as_deref(), Some("10.0.1.25"));
        assert_eq!(out[0].port, Some(2222));
        assert_eq!(out[0].proxy_jump.as_deref(), Some("bastion.example.com"));
    }
}
