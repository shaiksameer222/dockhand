use crate::{DockhandError, Result};
use std::path::{Component, Path, PathBuf};

/// Validates container, volume, or network names against conservative Docker-safe characters.
pub fn validate_resource_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 128 {
        return Err(DockhandError::BadRequest(
            "name must be between 1 and 128 characters".into(),
        ));
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
    {
        return Err(DockhandError::BadRequest(
            "name contains invalid characters".into(),
        ));
    }
    Ok(())
}

/// Validates a Docker image reference (rejects shell metacharacters and whitespace).
pub fn validate_image_ref(image: &str) -> Result<()> {
    let trimmed = image.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Err(DockhandError::BadRequest("invalid image reference".into()));
    }
    if !trimmed.chars().all(|c| {
        c.is_ascii_alphanumeric() || matches!(c, '/' | ':' | '.' | '_' | '-' | '@')
    }) {
        return Err(DockhandError::BadRequest(
            "image reference contains invalid characters".into(),
        ));
    }
    Ok(())
}

/// Validates a Docker container ID or short ID.
pub fn validate_container_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 128 {
        return Err(DockhandError::BadRequest("invalid container id".into()));
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(DockhandError::BadRequest(
            "container id contains invalid characters".into(),
        ));
    }
    Ok(())
}

/// Resolves `candidate` under an allowlisted root directory and prevents path traversal.
pub fn ensure_within_root(root: &Path, candidate: &Path) -> Result<PathBuf> {
    let canonical_root = root
        .canonicalize()
        .map_err(|_| DockhandError::BadRequest("compose root directory does not exist".into()))?;

    // Reject explicit parent-dir components before canonicalizing when possible.
    if candidate
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(DockhandError::Forbidden(
            "path traversal outside compose root is not allowed".into(),
        ));
    }

    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        canonical_root.join(candidate)
    };

    let canonical_target = joined
        .canonicalize()
        .map_err(|_| DockhandError::NotFound("compose file not found".into()))?;

    if !canonical_target.starts_with(&canonical_root) {
        return Err(DockhandError::Forbidden(
            "path escapes allowlisted compose root".into(),
        ));
    }
    Ok(canonical_target)
}

/// Masks secret values in `.env` files for safe UI preview.
pub fn mask_env_content(raw: &str) -> String {
    raw.lines()
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                return line.to_string();
            }
            if let Some((k, _)) = line.split_once('=') {
                format!("{k}=••••••••")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_shell_metacharacters() {
        assert!(validate_image_ref("nginx:alpine").is_ok());
        assert!(validate_image_ref("ghcr.io/org/app:v1.2@sha256:abc123").is_ok());
        assert!(validate_image_ref("nginx; rm -rf /").is_err());
        assert!(validate_resource_name("my_app-1.0").is_ok());
        assert!(validate_resource_name("bad$(id)").is_err());
    }

    #[test]
    fn masks_env_values() {
        let masked = mask_env_content("# comment\nDB_PASS=supersecret\nAPI_KEY=12345\n");
        assert!(masked.contains("# comment"));
        assert!(masked.contains("DB_PASS=••••••••"));
        assert!(!masked.contains("supersecret"));
        assert!(!masked.contains("12345"));
    }
}
