# OpenOxide

**A self-hosted PaaS written in Rust.** Deploy applications, Compose and Swarm stacks and databases to your own servers, and manage DNS, certificates, secrets, backups and notifications from one panel.

Built on [Laravel for Rust](https://laravel.com/rust/docs) with an Inertia + React + TypeScript + Tailwind frontend.

- **Light:** the whole panel (web server, queue worker, scheduler and Reverb) runs as one process in one container, using about **37 MiB of RAM** in production.
- **Tiny agent:** `openoxide-host` is a static `musl` binary of about **3 MB** that runs as a systemd service on each managed server.
- **Direct and NAT-friendly:** hosts talk to the panel over mTLS gRPC, either dialed directly or through an outbound tunnel. SSH remains the bootstrap and fallback.
- **Typed, not stringly:** remote operations go through typed builders instead of hand-written shell strings.

Repository: <https://github.com/ananddub/openoxide>

## Features

**Deploy**

- **Applications** with 6 source types, including **Drop** (upload an archive), and 6 builders: Dockerfile, Nixpacks, Railpack, Heroku buildpacks, Paketo buildpacks and static sites. Deployments, logs, rollbacks and webhooks.
- **Compose and Swarm stacks** for multi-service projects.
- **Databases:** PostgreSQL, MySQL, MariaDB, MongoDB, Redis and libSQL.
- **Templates** for one-click services, plus Git providers, container registries and tags.

**Networking and security**

- **DNS** across 7 providers: Cloudflare, Route 53, OVH, Porkbun, Hostinger, Infomaniak and Spaceship. Manage zones and records, with sync and batch edits.
- **Web server:** a Traefik proxy managed per server, with **Certificates** (issue, install, regenerate).
- **Vault** providers for secrets, and SSH key management.
- **API tokens** and an **Audit log**.

**Operations**

- **S3 backups** to S3-compatible destinations.
- **Scoped schedules** with run history and cancellation.
- **Topology canvas** to see projects, services and servers and how they connect.
- **Servers:** one-click setup, live metrics, and a browser terminal (gRPC shell, SSH PTY fallback).
- **12 notification channels:** Slack, Telegram, Discord, Lark, SMTP, Resend, Gotify, ntfy, Mattermost, Pushover, Telnyx SMS and custom webhooks.

## Quick start

You only need Docker with the Compose plugin.

```sh
git clone https://github.com/ananddub/openoxide.git && cd openoxide
./install.sh
```

`install.sh` writes a `.env` with fresh random secrets, builds the image, starts the panel and waits until it is healthy, then prints the URL (default `http://<your-ip>:8000`). Open it and register the first account. Use `PORT=9000 ./install.sh` for another port.

Or skip the script:

```sh
docker compose up -d --build   # panel on http://localhost:8000
```

- The container runs the web server, queue worker, scheduler and Reverb, and applies migrations on every start.
- The database is SQLite (the only driver compiled into this build). Data (database, `storage/` and the `agent-ca/` certificate authority) lives in the `openoxide_storage` volume. `docker compose down` keeps it; `docker compose down -v` deletes it.
- Ports: `PORT` (panel, 8000), `REVERB_PORT` (8080), `TERMINAL_PORT` (8001), `TUNNEL_PORT` (7443, where managed hosts dial in). Set `OPENOXIDE_PUBLIC_URL` when hosts reach the panel through another address.
- In production the panel only answers on the host in `APP_URL`; other hostnames get `400 Bad Request`. Edit `APP_URL` in `.env` and re-run `./install.sh` to change it.
- Logs: `docker compose logs -f`. Stop: `docker compose stop`. Update: `git pull && ./install.sh`.

## Development setup

Use the live-reload dev container, which starts the web server, queue worker and scheduler:

```sh
docker compose -f compose.dev.yml up
```

Build the static host agent and the WASM monitor (needs `rustup target add x86_64-unknown-linux-musl wasm32-unknown-unknown` and a C compiler):

```sh
scripts/build-host.sh [x86_64|aarch64] [--publish]
```

It stages the binaries in `storage/app/agent/`; the panel publishes a staged build the first time server setup needs it. To publish and roll out a release, use `scripts/release-host.sh [x86_64] [aarch64] [--rollout]`.

Useful commands:

```sh
cargo run -- route:list      # or `laravel route:list`
cargo clippy --all-targets
cargo fmt
npm run types:check
npm run check
npm run build
```

## Architecture

```text
 Browser ──HTTP/WebSocket──▶ OpenOxide panel (Rust, Inertia + React)
                               │  ServerExecutor
        ┌──────────────────────┼───────────────────────┐
        ▼                      ▼                       ▼
  mTLS gRPC (direct)   mTLS gRPC (dial-out tunnel)   SSH (russh)
        └───────────────▶ openoxide-host (systemd) ◀───┘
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

**Transports.** `ServerExecutor` (`src/services/server_executor.rs`) is the single place that picks how a command reaches a server. A live host carries `exec`, `exec_stream`, `upload` and `shell` over gRPC. A host behind NAT dials the panel's tunnel listener, and a reachable host can be dialed through the server's `grpc_endpoint`. Otherwise the same calls run over SSH. Deployments, the Traefik proxy and the browser terminal all use it.

**Agent lifecycle.** "Setup Server" installs Docker, uploads the published binary (SHA-256 verified) and starts the `openoxide-host` systemd service. Upgrades keep the previous binary as `*.prev` and roll back automatically if the new build does not start or reconnect; `laravel agent:rollback <server>` does it by hand. The server needs systemd.

**Live UI.** Set `BROADCAST_CONNECTION=reverb` and the `REVERB_*` values to stream metrics to the Servers page; without them the page polls every 10 seconds.

Host settings live in `src/config/agent.rs` (`OPENOXIDE_*` variables in `.env.example`).

## Security

- Panel and hosts authenticate with mTLS; the panel runs its own certificate authority (`agent-ca/` in the storage volume).
- The host token is `{server_id}.{secret}`, compared in constant time. Rotate it with `laravel agent:token <server>`.
- The host enforces an exec allow-list (`docker`, `git`, `mkdir`, `test`, `tee`) with validated subcommands and upload roots.
- The service runs as root, so the host token and the browser terminal give root on the server. The terminal is on by default; set `OPENOXIDE_AGENT_ALLOW_SHELL=false` to turn it off.
- Remote operations use typed builders (`crates/os`, `crates/builder`) rather than interpolated shell strings.
- Report vulnerabilities privately through [GitHub security advisories](https://github.com/ananddub/openoxide/security/advisories/new), not public issues.

## Testing

```sh
cargo test              # all tests
cargo test deployments  # filter by name
```

Tests live in `tests/` and in separate `*_test.rs` files next to the code, never inline in production files. HTTP feature tests use subsystem fakes (`queue::fake`, `mail::fake`, and so on).

## Contributing

Issues and pull requests are welcome at <https://github.com/ananddub/openoxide>. Before opening a PR, run `cargo fmt`, `cargo clippy --all-targets`, `cargo test`, `npm run types:check` and `npm run check`. Keep handlers resource-oriented, and keep SQL portable by using the schema builder and `#[model]` query builder.

## License

OpenOxide is open-sourced software licensed under the MIT license. See [LICENSE.md](LICENSE.md).
