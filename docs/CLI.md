# Dockhand Simple CLI + Interactive TUI

One binary, zero clutter.

## Commands

```bash
dockhand                                           # Launch interactive TUI
dockhand connect http://SERVER:8080 --token dhk_.. # Save remote & open TUI
dockhand install --service --bind 0.0.0.0:8080     # Install as systemd service (no usermod needed!)
dockhand install --user                            # Install to ~/.local/bin (no sudo, TUI/rootless)
dockhand doctor                                    # Check Docker socket, group permissions & service
dockhand serve --bind 0.0.0.0:8080                 # Run the web server directly
dockhand user reset-password --username admin --password "..."
dockhand vault rotate
dockhand version
```

## Docker Permissions (No Manual `usermod` Required)

- **Recommended (Server):** Run `sudo dockhand install --service`. The systemd service accesses `/var/run/docker.sock` directly — users do **not** need `usermod -aG docker`.
- **Rootless Docker / Remote TUI:** Run `dockhand install --user` (no sudo needed).
- **Direct `dockhand serve` as a normal user:** Pass `--grant-docker-access` (`sudo dockhand install --grant-docker-access`), or run `dockhand doctor` to see the exact fix.

## Install on Another System

```bash
sudo ./deploy/install.sh --from ./dockhand         # Install CLI/TUI binary
sudo ./deploy/install.sh --service --bind 0.0.0.0:8080  # Or install as server
```

## TUI Keyboard Shortcuts

| Key | Action |
| :--- | :--- |
| `↑` / `↓` (`j`/`k`) | Move selection / scroll logs |
| `Tab` / `1`–`4` | Switch tabs (`Containers`, `Images`, `Hosts`, `Logs`) |
| `s` / `x` / `r` / `p` | Start / Stop / Restart / Pause-Resume container |
| `l` or `Enter` | Open logs (on Containers) / Switch host (on Hosts) |
| `n` | New container popup |
| `i` | Pull image popup |
| `d` | Delete selected container/image (with confirmation) |
| `/` | Filter containers |
| `c` | Connect / switch remote server URL & token |
| `q` | Quit |
