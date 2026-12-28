use serde_json::Value;

const SENSITIVE_KEY_PARTS: &[&str] = &[
    "SECRET",
    "TOKEN",
    "PASS",
    "PASSWORD",
    "API_KEY",
    "APIKEY",
    "PRIVATE",
    "CREDENTIAL",
    "AUTH",
    "DATABASE_URL",
    "REDIS_URL",
    "DSN",
    "WEBHOOK",
    "SIGNING_KEY",
    "COOKIE",
];

pub fn is_sensitive_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    SENSITIVE_KEY_PARTS.iter().any(|p| upper.contains(p))
}

/// Redacts sensitive environment variable values inside a Docker `inspect` JSON payload.
/// Keeps variable names visible so operators can verify configuration without leaking secrets.
pub fn redact_inspect_json(val: &mut Value) -> usize {
    let mut count = 0;
    if let Some(env_arr) = val
        .get_mut("Config")
        .and_then(|c| c.get_mut("Env"))
        .and_then(|e| e.as_array_mut())
    {
        for entry in env_arr.iter_mut() {
            if let Some(s) = entry.as_str() {
                if let Some((k, _)) = s.split_once('=') {
                    if is_sensitive_env_key(k) {
                        *entry = Value::String(format!("{k}=•••••••• [REDACTED]"));
                        count += 1;
                    }
                }
            }
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn redacts_sensitive_env_entries_only() {
        let mut doc = json!({
            "Name": "/api",
            "Config": {
                "Env": [
                    "NODE_ENV=production",
                    "DB_PASSWORD=topsecret",
                    "JWT_SECRET=abcdef",
                    "PORT=3000"
                ]
            }
        });
        let n = redact_inspect_json(&mut doc);
        assert_eq!(n, 2);
        let envs = doc["Config"]["Env"].as_array().unwrap();
        assert_eq!(envs[0], "NODE_ENV=production");
        assert_eq!(envs[1], "DB_PASSWORD=•••••••• [REDACTED]");
        assert_eq!(envs[2], "JWT_SECRET=•••••••• [REDACTED]");
        assert_eq!(envs[3], "PORT=3000");
    }
}
