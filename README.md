<div align="center">

# OpenOxide

**A self-hosted PaaS written in Rust.**
Deploy apps, Compose/Swarm stacks and databases to your own servers, and run DNS, certificates, secrets, backups and alerts from one panel.

![Rust](https://img.shields.io/badge/Rust-1.99-orange?logo=rust)
![React](https://img.shields.io/badge/Inertia-React%20%2B%20TypeScript-61dafb?logo=react)
![License](https://img.shields.io/badge/license-PolyForm%20Noncommercial%201.0.0-blue)

</div>

OpenOxide is built on [Laravel for Rust](https://laravel.com/rust/docs) with an Inertia + React + TypeScript + Tailwind frontend. Repository: <https://github.com/ananddub/openoxide>

| | |
| --- | --- |
| **Single panel process** | Web server, queue worker, scheduler and Reverb (WebSocket) run together as one `serve:all` process in the production container. |
| **Static Rust agent** | `openoxide-host` is a static `musl` binary (5.8 MB for the x86_64 `agent` profile build, measured locally) that runs as a systemd service on each managed server. |
| **NAT-friendly** | Hosts talk to the panel over mTLS gRPC, dialed directly or through an outbound tunnel. SSH is the bootstrap and fallback. |
| **Typed, not stringly** | Remote operations go through typed builders (`crates/os`, `crates/builder`) instead of hand-written shell strings. |

**Stack:** Rust 1.99 (edition 2024) with [Laravel for Rust](https://laravel.com/rust/docs) 0.4 and Axum, SQLite (the only driver compiled into this build), Inertia + React 19 + TypeScript + Tailwind, `@xyflow/react` for the topology canvas, CodeMirror for the editors, xterm.js for the terminal, Traefik on managed servers.

## Architecture

```mermaid
flowchart LR
    B[Browser] -- HTTP / WebSocket --> P

    subgraph Panel["OpenOxide panel (serve:all, one container)"]
        P[Web + Inertia UI]
        Q[Queue worker]
        S[Scheduler]
        R[Reverb]
        X{{ServerExecutor}}
        P --- X
        Q --- X
        S --- X
    end

    X -- "mTLS gRPC (direct)" --> H
    X -- "mTLS gRPC (dial-out tunnel :7443)" --> H
    X -. "SSH (russh) bootstrap / fallback" .-> H

    subgraph Server["Managed server"]
        H["openoxide-host<br/>(systemd, static musl)"]
        T[Traefik proxy]
        D[Docker / Swarm]
        H --> D
        H --> T
        T --> D
    end
```

| Path | Purpose |
| --- | --- |
| `src/` | Panel: handlers, models, jobs, services, routes |
| `resources/js/` | Inertia React pages and components |
| `crates/host_runner` | The `openoxide-host` agent |
| `crates/agent_grpc` | gRPC protocol shared by panel and host |
| `crates/wasm_monitor` | WASM guest modules pushed to hosts |
| `crates/os` | Typed SSH/OS, Docker, Git and systemd builders (`russh`) |
| `crates/builder` | Typed build and deploy plans |
| `crates/dns` | DNS provider clients |

**Transports.** `ServerExecutor` (`src/services/server_executor.rs`) is the single place that decides how a command reaches a server. A live host carries `exec`, `exec_stream`, `upload` and `shell` over gRPC. A host behind NAT dials the panel's tunnel listener; a reachable host can be dialed through the server's `grpc_endpoint`. Otherwise the same calls run over SSH. Deployments, the Traefik proxy and the browser terminal all use it.

**Agent lifecycle.** "Setup Server" installs Docker, uploads the published binary (SHA-256 verified) and starts the `openoxide-host` service. Upgrades keep the previous binary as `*.prev` and roll back automatically if the new build does not start or reconnect; `laravel agent:rollback <server>` does it by hand. The server needs systemd.

## Features

| Area | What you get |
| --- | --- |
| **Applications** | 6 source types (including **Drop**, an uploaded archive) and 6 builders: Dockerfile, Nixpacks, Railpack, Heroku buildpacks, Paketo buildpacks, static sites. Deployments, logs, rollbacks, Git webhooks (GitHub, GitLab, Gitea, Bitbucket). |
| **Stacks** | Compose and Swarm stacks for multi-service projects. |
| **Databases** | PostgreSQL, MySQL, MariaDB, MongoDB, Redis, libSQL. |
| **Templates, Git, registries** | One-click service templates, Git providers (with OAuth), container registries, tags. |
| **DNS** | 7 providers: Cloudflare, Route 53, OVH, Porkbun, Hostinger, Infomaniak, Spaceship. Zones, records, sync, batch edits. |
| **Web server & TLS** | Traefik proxy managed per server; certificates (issue, install, regenerate). |
| **Secrets** | Vault providers for secret references, SSH key management. |
| **S3 backups** | Service backups to S3-compatible destinations. |
| **Schedules** | Scoped schedules with run history and cancellation. |
| **Projects & environments** | Group services into projects with environments and per-environment variables. |
| **Topology canvas** | Live architecture canvas of a stack's services, domains, volume backups and schedules. Right-click a node for Open, View Logs and Open Terminal; runtime icons are shown per service. |
| **Traefik `/infra` editor** | Browse and edit Traefik configuration files on each server from the panel. |
| **Analytics** | Per-service access-log analytics (with GeoIP) and live server metrics. |
| **Servers** | One-click setup, live metrics, browser terminal (gRPC shell, SSH PTY fallback). |
| **Notifications** | 12 channels: Slack, Telegram, Discord, Lark, SMTP, Resend, Gotify, ntfy, Mattermost, Pushover, Telnyx SMS, custom webhooks. |
| **API** | `/api/v1` with bearer API tokens (deployments, deploy, cancel, schedules, run). |
| **Audit log** | Recorded actions with configurable retention. |

![OpenOxide stack architecture topology canvas showing services, domains, volume backups, and schedules](docs/screenshots/architecture.png)
*Stack architecture canvas showing services, domains, volume backups, and schedules.*

![Right-click menu on the architecture canvas opening logs and a terminal](docs/screenshots/architecture-rightclick-demo.gif)
*Right-clicking a service on the canvas to open its logs or a terminal.*

## Quick Start

### One-line install

Installs OpenOxide on **Docker Swarm** by default (like Dokploy): installs Docker if missing, initializes Swarm, creates the `openoxide-swarm` and `openoxide-internal` overlay networks and deploys the `openoxide-panel` stack (Postgres + panel):

```sh
curl -sSL https://raw.githubusercontent.com/ananddub/openoxide/master/install.sh | bash
```

Pass `--docker` for plain Docker Compose or `--binary` for the release binary as a systemd service (or set `OPENOXIDE_INSTALL_MODE=docker|binary`); `--sqlite` keeps SQLite instead of Postgres on Swarm. A machine that already runs a Compose or systemd install is upgraded in place in that mode unless you pass `--swarm` (with `--sqlite --migrate-from-compose` to move Compose data over). Use `PORT=9000` for another port and `OPENOXIDE_VERSION=v0.1.0` to pin a release. Re-running upgrades in place and keeps your `.env` and data. Open the printed URL (default `http://<your-ip>:8000`) and register the first account.

### From a checkout

```sh
git clone https://github.com/ananddub/openoxide.git && cd openoxide
./install.sh --docker          # Docker Compose; pulls the prebuilt image (never builds from source)
docker compose up -d           # or skip the script: panel on http://localhost:8000
```

### Publishing a release (no CI/CD)

Releases are built and published from your machine with one command:

```sh
./scripts/release.sh v0.1.0              # GitHub Release (tarball + .sha256) and Docker Hub image
./scripts/release.sh v0.1.0 --no-docker  # GitHub Release only
./scripts/release.sh v0.1.0 --no-gh      # Docker Hub image only (tarball is still built in dist/)
```

It builds the frontend, the `openoxide-host` agent and the panel binary, writes `dist/openoxide-linux-<arch>.tar.gz` plus `.sha256`, uploads them with `gh release create` (or `gh release upload --clobber` when the tag exists), then builds and pushes `dubeyanand/openoxide:<version>` and `:latest`. Prerequisites: `gh auth login`, and `docker login` to Docker Hub.

Key `.env` / Compose variables:

| Variable | Default | Purpose |
| --- | --- | --- |
| `PORT` | `8000` | Panel HTTP port |
| `APP_URL` | `http://<host>:<PORT>` | Public URL. In production the panel only answers on this host; others get `400`. Edit it and re-run the installer to change. |
| `REVERB_PORT` | `8080` | Realtime (WebSocket) port |
| `TUNNEL_PORT` | `7443` | Where NAT'd hosts dial in |
| `OPENOXIDE_PUBLIC_URL` | empty | Set when hosts reach the panel through a different address |
| `REVERB_APP_KEY` / `REVERB_APP_SECRET` | generated | Realtime credentials |

- The container applies migrations on every start. The database is SQLite (the only driver compiled into this build).
- Data (database, `storage/`, and the `agent-ca/` certificate authority) lives in the `openoxide_storage` volume. `docker compose down` keeps it; `docker compose down -v` deletes it.
- Logs: `docker compose logs -f`. Stop: `docker compose stop`. Update: use the dashboard or re-run the installer. `docker compose pull && docker compose up -d` also works, except after a dashboard update, which pins a local `openoxide-managed` image that cannot be pulled; re-running the installer removes the pin.

## Updates

The sidebar shows the running version and an **Update** badge when a newer stable release is published. The panel admin (the first registered user, or `OPENOXIDE_CURRENT_HOST_OWNER_ID`) opens it, reads the changelog and clicks **Update Now**. The updater runs outside the panel (its own systemd unit, or a Docker sidecar), so it survives the restart. It verifies the release, backs up the database, migrates, checks health and rolls back if the new panel is not healthy. The panel is read-only until that check passes. Connected agents are then updated, each with its own result.

- **Limits.** SQLite only. The updater does not rewrite `compose.yml`. `scripts/release.sh` builds only for the machine it runs on, so publish from x86_64: the panel image is single-architecture, and only the agent architectures the release ships are updated. An update cannot start while a deployment is running.

### Maintainer setup (once)

Releases are signed with a dedicated Ed25519 key. The `.sha256` files and git tags cannot stand in for it, and neither can the agent CA, which each panel generates for itself. Updates stay disabled until the public half is committed.

1. Create the key outside the repository, then back it up offline. If it is lost, every install needs a manual upgrade to trust a new one.
   ```sh
   (umask 077 && mkdir -p ~/.config/openoxide && openssl genpkey -algorithm ed25519 -out ~/.config/openoxide/release.key)
   ```
2. Append the public half to `deploy/release.pub`. The file must hold exactly one key.
   ```sh
   openssl pkey -in ~/.config/openoxide/release.key -pubout >> deploy/release.pub
   ```
3. Commit `deploy/release.pub` and merge it, with this feature, into `master` **before** releasing: the key is compiled into the panel, and the installer downloads `compose.yml` from `master`.
4. Publish a stable tag. `release.sh` stops before publishing anything if the key and `deploy/release.pub` do not match.
   ```sh
   OPENOXIDE_RELEASE_SIGNING_KEY=~/.config/openoxide/release.key ./scripts/release.sh vX.Y.Z
   ```
   `OPENOXIDE_RELEASE_NOTES=notes.md` sets the changelog and `OPENOXIDE_RELEASE_MIN_VERSION=vA.B.C` the oldest version that may update directly. Pre-release tags are never announced. Do not use `--no-docker` (Docker installs need the image) or `--no-gh` (panels read the manifest from the GitHub release).
5. Upgrade each existing install once by re-running the installer. Panels older than this feature cannot update themselves. Later releases appear in the sidebar.

To rotate the key, put the new public key in `deploy/release.pub` and publish one release signed with the **old** key, with `OPENOXIDE_UPDATE_PUBLIC_KEY=<old base64 body>` set. Sign later releases with the new key. A panel that skips that transition release needs a manual upgrade.

| Variable | Default | Purpose |
| --- | --- | --- |
| `OPENOXIDE_UPDATE_MODE` | detected | `binary`, `docker` or `off` |
| `OPENOXIDE_UPDATE_FEED` | latest GitHub release | Signed release manifest URL |
| `OPENOXIDE_UPDATE_PUBLIC_KEY` | `deploy/release.pub` | Trusted signing key |

## Development & Building `openoxide-host`

Live-reload dev container (web server, queue worker, scheduler, Vite):

```sh
docker compose -f compose.dev.yml up   # panel on http://127.0.0.1:18000
```

Build the static host agent and the WASM monitor (needs `rustup target add x86_64-unknown-linux-musl wasm32-unknown-unknown` and a C compiler):

```sh
scripts/build-host.sh [x86_64|aarch64] [--publish]
```

It stages the binaries in `storage/app/agent/`; the panel publishes a staged build the first time server setup needs it. To publish and roll out a release, use `scripts/release-host.sh [x86_64] [aarch64] [--rollout]`.

Checks:

```sh
cargo test --workspace        # all Rust tests (filter: cargo test deployments)
cargo clippy --all-targets
cargo fmt
npm run types:check           # TypeScript
npm run check                 # frontend lint/format
npm run build                 # production frontend assets
cargo run -- route:list       # or `laravel route:list`
```

Tests live in `tests/` and in separate `*_test.rs` files, never inline in production code. HTTP feature tests use subsystem fakes (`queue::fake`, `mail::fake`, ...).

## Security (mTLS)

- Panel and hosts authenticate with mTLS; the panel runs its own certificate authority (`agent-ca/` in the storage volume).
- The host token is `{server_id}.{secret}`, compared in constant time. Rotate it with `laravel agent:token <server>`.
- The host enforces an exec allow-list (`docker`, `git`, `mkdir`, `test`, `tee`) with validated subcommands and upload roots.
- The service runs as root, so the host token and the browser terminal give root on the server. The terminal is on by default; set `OPENOXIDE_AGENT_ALLOW_SHELL=false` to turn it off.
- Remote operations use typed builders rather than interpolated shell strings.
- Report vulnerabilities privately through [GitHub security advisories](https://github.com/ananddub/openoxide/security/advisories/new), not public issues.

## Contributing

Issues and pull requests are welcome. Before opening a PR run `cargo fmt`, `cargo clippy --all-targets`, `cargo test --workspace`, `npm run types:check` and `npm run check`. Keep handlers resource-oriented and SQL portable (schema builder and `#[model]` query builder).

## License

Released under the [PolyForm Noncommercial License 1.0.0](LICENSE.md). You are free to use, modify and self-host OpenOxide for noncommercial purposes. Selling it, reselling it, or offering it as a paid or hosted SaaS is not allowed without a separate commercial license from the author. To request one, open an issue at <https://github.com/ananddub/openoxide>.
