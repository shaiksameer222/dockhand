use anyhow::{bail, Result};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocketStatus {
    Accessible(PathBuf),
    PermissionDenied(PathBuf),
    NotFound,
}

/// Checks standard and rootless Docker socket paths and reports whether the current user can read/write them.
pub fn check_docker_socket() -> SocketStatus {
    let candidates = candidate_sockets();
    let mut denied: Option<PathBuf> = None;

    for path in candidates {
        if !path.exists() {
            continue;
        }
        if can_open_rw(&path) {
            return SocketStatus::Accessible(path);
        }
        if denied.is_none() {
            denied = Some(path);
        }
    }

    match denied {
        Some(p) => SocketStatus::PermissionDenied(p),
        None => SocketStatus::NotFound,
    }
}

pub fn candidate_sockets() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(dh) = std::env::var("DOCKER_HOST") {
        if let Some(p) = dh.strip_prefix("unix://") {
            out.push(PathBuf::from(p));
        }
    }
    out.push(PathBuf::from("/var/run/docker.sock"));
    out.push(PathBuf::from("/run/docker.sock"));
    if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR") {
        out.push(PathBuf::from(runtime).join("docker.sock"));
    }
    if let Ok(home) = std::env::var("HOME") {
        out.push(PathBuf::from(home).join(".docker/run/docker.sock"));
    }
    out
}

#[cfg(unix)]
fn can_open_rw(path: &Path) -> bool {
    use std::os::unix::net::UnixStream;
    UnixStream::connect(path).is_ok()
}

#[cfg(not(unix))]
fn can_open_rw(_path: &Path) -> bool {
    true
}

#[cfg(unix)]
fn is_root() -> bool {
    Command::new("id")
        .arg("-u")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_root() -> bool {
    false
}

fn current_username() -> String {
    std::env::var("SUDO_USER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("USER").ok())
        .or_else(|| {
            Command::new("whoami")
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        })
        .unwrap_or_default()
}

pub fn permission_fix_hint(path: &Path) -> String {
    let user = current_username();
    let user_disp = if user.is_empty() { "$USER" } else { &user };
    format!(
        "Permission denied accessing {}. Either:\n  \
         1) Run as a system service (recommended, no usermod needed): sudo dockhand install --service\n  \
         2) Grant your user Docker access: sudo usermod -aG docker {user_disp} && newgrp docker\n  \
         3) Run diagnostics anytime: dockhand doctor",
        path.display()
    )
}

/// Diagnoses binary placement, Docker daemon, socket permissions, compose plugin, and systemd status.
pub fn cmd_doctor() -> Result<()> {
    println!("Dockhand Doctor — System & Permission Check\n");

    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "unknown".into());
    println!("[info] Binary:       {exe}");

    let on_path = Command::new("which")
        .arg("dockhand")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if on_path {
        println!("[ok]   PATH:         `dockhand` is installed on PATH");
    } else {
        println!("[warn] PATH:         `dockhand` is not in PATH (run `dockhand install`)");
    }

    let docker_cli = Command::new("docker")
        .args(["--version"])
        .output()
        .ok()
        .filter(|o| o.status.success());
    match docker_cli {
        Some(o) => println!(
            "[ok]   Docker CLI:   {}",
            String::from_utf8_lossy(&o.stdout).trim()
        ),
        None => println!("[warn] Docker CLI:   not found (fine if using TUI to control a remote server)"),
    }

    let compose_cli = Command::new("docker")
        .args(["compose", "version", "--short"])
        .output()
        .ok()
        .filter(|o| o.status.success());
    match compose_cli {
        Some(o) => println!(
            "[ok]   Compose:      v{}",
            String::from_utf8_lossy(&o.stdout).trim()
        ),
        None => println!("[info] Compose:      docker compose plugin not detected"),
    }

    match check_docker_socket() {
        SocketStatus::Accessible(p) => {
            println!("[ok]   Docker Sock:  {} (accessible)", p.display());
        }
        SocketStatus::PermissionDenied(p) => {
            println!("[fail] Docker Sock:  {} (permission denied)", p.display());
            println!("\n{}\n", permission_fix_hint(&p));
        }
        SocketStatus::NotFound => {
            println!("[warn] Docker Sock:  no Docker socket found (is Docker daemon running?)");
            println!("       Check: sudo systemctl status docker");
        }
    }

    #[cfg(unix)]
    {
        let user = current_username();
        if !user.is_empty() {
            let groups = Command::new("id")
                .args(["-nG", &user])
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();
            let in_docker = groups.split_whitespace().any(|g| g == "docker");
            if in_docker || is_root() {
                println!("[ok]   Permissions:  user '{user}' has Docker access");
            } else {
                println!("[warn] Permissions:  user '{user}' is NOT in the 'docker' group");
                println!("       Not required if running `sudo dockhand install --service`.");
            }
        }
        if Command::new("systemctl").arg("--version").output().is_ok() {
            let active = Command::new("systemctl")
                .args(["is-active", "dockhand"])
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_else(|| "inactive".into());
            println!("[info] Service:      dockhand.service is {active}");
        }
    }

    let cfg_path = crate::cli_client::CliConfig::default_path();
    if cfg_path.exists() {
        println!("[ok]   Remote CLI:   saved config at {}", cfg_path.display());
    } else {
        println!("[info] Remote CLI:   no remote profile yet (run `dockhand connect <url> --token <dhk_...>`)");
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn cmd_install(
    service: bool,
    user_local: bool,
    bind: &str,
    grant_docker_access: bool,
    yes: bool,
) -> Result<()> {
    let self_exe = std::env::current_exe()?;
    let target = if user_local {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        PathBuf::from(home).join(".local/bin/dockhand")
    } else {
        PathBuf::from("/usr/local/bin/dockhand")
    };

    if service && !is_root() {
        bail!(
            "Installing the systemd service requires root.\nRun: sudo {} install --service --bind {bind}",
            self_exe.display()
        );
    }

    if !user_local && !is_root() {
        bail!(
            "Installing to {} requires root.\nOptions:\n  \
             1) System-wide + service (recommended, no usermod needed):\n     sudo {} install --service --bind {bind}\n  \
             2) Current user only (no sudo, for TUI or rootless Docker):\n     {} install --user",
            target.display(),
            self_exe.display(),
            self_exe.display()
        );
    }

    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if self_exe.canonicalize().ok() != target.canonicalize().ok() {
        // Atomic copy to avoid ETXTBSY if overwriting running binary
        let tmp = target.with_extension("tmp");
        std::fs::copy(&self_exe, &tmp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
        }
        std::fs::rename(&tmp, &target)?;
        println!("[ok] Installed binary -> {}", target.display());
    } else {
        println!("[ok] Binary already at {}", target.display());
    }

    if grant_docker_access {
        let user = current_username();
        if !user.is_empty() && user != "root" {
            let status = if is_root() {
                Command::new("usermod")
                    .args(["-aG", "docker", &user])
                    .status()?
            } else {
                Command::new("sudo")
                    .args(["usermod", "-aG", "docker", &user])
                    .status()?
            };
            if status.success() {
                println!(
                    "[ok] Added '{user}' to 'docker' group. Log out and back in (or run `newgrp docker`)."
                );
            } else {
                println!("[warn] Could not add '{user}' to 'docker' group automatically.");
            }
        }
    }

    if service {
        install_systemd_service(&target, bind)?;
        return Ok(());
    }

    // Check socket permissions and offer clear guidance
    match check_docker_socket() {
        SocketStatus::Accessible(p) => {
            println!("[ok] Docker socket accessible at {}", p.display());
        }
        SocketStatus::PermissionDenied(p) => {
            println!("\n[warn] {}", permission_fix_hint(&p));
            if !yes && !grant_docker_access && is_root() {
                print!("\nGrant Docker group access to '{}' now? [y/N]: ", current_username());
                io::stdout().flush().ok();
                let mut ans = String::new();
                if io::stdin().read_line(&mut ans).is_ok()
                    && ans.trim().eq_ignore_ascii_case("y")
                {
                    let user = current_username();
                    let _ = Command::new("usermod").args(["-aG", "docker", &user]).status();
                    println!("[ok] Added '{user}' to 'docker' group.");
                }
            }
        }
        SocketStatus::NotFound => {
            println!("[info] No local Docker socket found (fine if connecting to remote servers with `dockhand connect`).");
        }
    }

    if user_local {
        println!("\nTip: Ensure ~/.local/bin is in your PATH, then run:");
        println!("  dockhand          # launch TUI");
        println!("  dockhand doctor   # verify Docker access");
    }
    Ok(())
}

fn install_systemd_service(bin_path: &Path, bind: &str) -> Result<()> {
    let data_dir = Path::new("/var/lib/dockhand");
    std::fs::create_dir_all(data_dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(data_dir, std::fs::Permissions::from_mode(0o700))?;
    }

    let unit = format!(
        "[Unit]\n\
         Description=Dockhand Docker Control Center\n\
         After=network-online.target docker.service\n\
         Wants=network-online.target\n\n\
         [Service]\n\
         Type=simple\n\
         ExecStart={} serve --bind {bind}\n\
         Environment=DOCKHAND_DATA_DIR=/var/lib/dockhand\n\
         Restart=on-failure\n\
         RestartSec=5\n\
         NoNewPrivileges=true\n\
         ProtectSystem=full\n\
         PrivateTmp=true\n\n\
         [Install]\n\
         WantedBy=multi-user.target\n",
        bin_path.display()
    );

    let unit_path = Path::new("/etc/systemd/system/dockhand.service");
    std::fs::write(unit_path, unit)?;
    println!("[ok] Wrote {}", unit_path.display());

    let reload = Command::new("systemctl").arg("daemon-reload").status()?;
    if !reload.success() {
        bail!("systemctl daemon-reload failed");
    }
    let enable = Command::new("systemctl")
        .args(["enable", "--now", "dockhand"])
        .status()?;
    if !enable.success() {
        bail!("systemctl enable --now dockhand failed");
    }

    println!("[ok] Dockhand service is running on http://{bind}");
    println!("     (No `usermod -aG docker` needed — the service accesses Docker directly.)");
    if !bind.starts_with("127.0.0.1") && !bind.starts_with("localhost") {
        println!("     Check startup bootstrap token: journalctl -u dockhand -n 30");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_sockets_includes_standard_path() {
        let list = candidate_sockets();
        assert!(list.iter().any(|p| p == Path::new("/var/run/docker.sock")));
    }

    #[test]
    fn permission_hint_mentions_both_service_and_usermod() {
        let hint = permission_fix_hint(Path::new("/var/run/docker.sock"));
        assert!(hint.contains("dockhand install --service"));
        assert!(hint.contains("usermod -aG docker"));
        assert!(hint.contains("dockhand doctor"));
    }
}
