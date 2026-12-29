use dockhand_core::{
    ensure_within_root, mask_env_content, ComposeFileEntry, DockhandError, Result,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const MAX_COMPOSE_FILE_BYTES: u64 = 1024 * 1024; // 1 MiB

/// Lists Compose YAML and `.env` files inside the configured allowlisted roots (depth <= 3).
pub fn list_files_in_roots(roots: &[String]) -> Vec<ComposeFileEntry> {
    let mut out = Vec::new();
    for root in roots {
        let root_path = Path::new(root);
        if !root_path.is_dir() {
            continue;
        }
        walk_dir(root_path, root_path, 0, &mut out);
    }
    out.sort_by(|a, b| a.abs_path.cmp(&b.abs_path));
    out
}

fn walk_dir(root: &Path, dir: &Path, depth: usize, out: &mut Vec<ComposeFileEntry>) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            if matches!(name.as_str(), ".git" | "node_modules" | "target") {
                continue;
            }
            walk_dir(root, &path, depth + 1, out);
        } else if meta.is_file() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let kind = if name == ".env" || name.ends_with(".env") {
                "env"
            } else if name.ends_with("compose.yml")
                || name.ends_with("compose.yaml")
                || name == "docker-compose.yml"
                || name == "docker-compose.yaml"
            {
                "yaml"
            } else {
                continue;
            };
            let rel_path = path
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| name.clone());
            out.push(ComposeFileEntry {
                root: root.to_string_lossy().to_string(),
                rel_path,
                abs_path: path.to_string_lossy().to_string(),
                kind: kind.to_string(),
                size_bytes: meta.len(),
            });
        }
    }
}

/// Validates that `abs_path` lies inside one of the allowlisted `roots`.
pub fn resolve_allowed_file(roots: &[String], abs_path: &str) -> Result<PathBuf> {
    let target = Path::new(abs_path);
    for root in roots {
        if let Ok(resolved) = ensure_within_root(Path::new(root), target) {
            return Ok(resolved);
        }
    }
    Err(DockhandError::Forbidden(
        "file path is outside allowlisted compose_roots".into(),
    ))
}

pub fn read_compose_file(
    roots: &[String],
    abs_path: &str,
    reveal_env: bool,
) -> Result<(String, bool)> {
    let path = resolve_allowed_file(roots, abs_path)?;
    let meta = fs::metadata(&path)?;
    if meta.len() > MAX_COMPOSE_FILE_BYTES {
        return Err(DockhandError::BadRequest("file exceeds 1 MiB limit".into()));
    }
    let content = fs::read_to_string(&path)?;
    let is_env = path
        .file_name()
        .map(|n| {
            let s = n.to_string_lossy().to_lowercase();
            s == ".env" || s.ends_with(".env")
        })
        .unwrap_or(false);
    if is_env && !reveal_env {
        return Ok((mask_env_content(&content), true));
    }
    Ok((content, false))
}

/// Writes a Compose file atomically (temp file in same dir + rename).
pub fn write_compose_file(roots: &[String], abs_path: &str, content: &str) -> Result<()> {
    if content.len() as u64 > MAX_COMPOSE_FILE_BYTES {
        return Err(DockhandError::BadRequest(
            "content exceeds 1 MiB limit".into(),
        ));
    }
    let path = resolve_allowed_file(roots, abs_path)?;
    let parent = path
        .parent()
        .ok_or_else(|| DockhandError::BadRequest("invalid file path".into()))?;
    let tmp = parent.join(format!(".dockhand-tmp-{}", uuid::Uuid::new_v4()));
    fs::write(&tmp, content)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

/// Runs `docker compose -f <file> <subcommand>` directly via argv (no shell interpolation).
pub fn run_local_compose(roots: &[String], abs_path: &str, action: &str) -> Result<String> {
    let path = resolve_allowed_file(roots, abs_path)?;
    let args: Vec<&str> = match action {
        "config" => vec!["config", "--quiet"],
        "up" => vec!["up", "-d", "--remove-orphans"],
        "down" => vec!["down"],
        "restart" => vec!["restart"],
        "pull" => vec!["pull"],
        _ => {
            return Err(DockhandError::BadRequest(
                "unsupported compose action".into(),
            ))
        }
    };
    let parent = path
        .parent()
        .ok_or_else(|| DockhandError::BadRequest("invalid compose directory".into()))?;
    let output = Command::new("docker")
        .arg("compose")
        .arg("-f")
        .arg(&path)
        .args(&args)
        .current_dir(parent)
        .output()
        .map_err(|e| DockhandError::DockerUnavailable(format!("docker compose failed: {e}")))?;

    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
    .trim()
    .to_string();

    if !output.status.success() {
        return Err(DockhandError::BadRequest(if combined.is_empty() {
            format!("docker compose {action} exited with {}", output.status)
        } else {
            combined
        }));
    }
    Ok(if combined.is_empty() {
        format!("docker compose {action} succeeded")
    } else {
        combined
    })
}
