# Dockhand — Docker Control Center

A self-contained **Rust** tool for controlling and monitoring Docker engines from anywhere — via a **modern Ubuntu-dark web UI**, an **interactive `ratatui` TUI**, and **agentless SSH tunneling** (`russh`).

## Highlights

- **Single Binary:** Embedded React + TypeScript + Tailwind + `xterm.js` web app (`rust-embed`) + Axum REST/WebSocket API + interactive terminal UI (`ratatui`).
- **Control From Anywhere:**
  - **Local Engine:** Direct Unix socket connection via `bollard` `0.22` with mandatory API version negotiation.
  - **Agentless SSH Client:** Pure-Rust `russh` `direct-streamlocal` socket tunnel with TOFU host-key verification, an 8-channel budget semaphore (safe under OpenSSH `MaxSessions 10`), `~/.ssh/config` import, and lightweight remote `/proc` host metrics.
  - **Remote Web + TUI:** Scoped Personal Access Tokens (`dhk_...`) let you control any remote Dockhand server from your terminal with `dockhand connect`.
- **Production Security:**
  - First-run setup with bootstrap token when bound non-loopback.
  - Argon2id password hashing, hashed sessions with device/IP management, **RBAC** (`admin` / `operator` / `viewer`), **TOTP 2FA** + recovery codes, persistent rate limiting, CSRF `Origin` checks, security headers, secret redaction in Inspect JSON, audit log, and **AES-256-GCM** encrypted vault with key rotation (`dockhand vault rotate`).
- **Full Docker & Compose Ops:**
  - Streaming **Pull Image** progress bars + live Docker Hub search + platform override.
  - Guided **New Container** wizard (quick templates, `docker run` importer/preview, dynamic ports/volumes/env/labels, resource & capability limits).
  - Live logs (stream filters, pause, export), interactive `xterm.js` PTY console, process list (`top`), FS diff, granular prune, bulk actions, persistent 30-day metric rollups, Prometheus `/metrics`, webhook alerts, and allowlisted Compose Studio.

## Quick Start

```bash
# Build web UI + release binary
make build

# Run the web control center (binds 127.0.0.1:8080 by default)
./target/release/dockhand serve

# Install as a system service (recommended — no manual `usermod -aG docker` needed)
sudo ./target/release/dockhand install --service --bind 0.0.0.0:8080

# Or install just for your user (no sudo — great for remote TUI or rootless Docker)
./target/release/dockhand install --user

# Diagnose Docker socket access, group permissions, and service health
dockhand doctor

# Open the interactive TUI (from any machine)
dockhand connect http://SERVER_IP:8080 --token dhk_your_pat_token
```

See [docs/CLI.md](docs/CLI.md) for TUI shortcuts and install options.

## License

Dual-licensed under `MIT OR Apache-2.0`.
