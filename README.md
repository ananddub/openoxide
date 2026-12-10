<p align="center"><a href="https://laravel.com" target="_blank"><img src="https://raw.githubusercontent.com/laravel/art/master/logo-lockup/5%20SVG/2%20CMYK/1%20Full%20Color/laravel-logolockup-cmyk-red.svg" width="400" alt="Laravel Logo"></a></p>

## About Laravel

Laravel for Rust is a full-stack web framework built for ambitious applications. We believe building software should be a productive, rewarding experience from day one. Laravel gives you everything you need out of the box by handling the foundational pieces of modern web development, such as:

- [Simple, fast routing engine](https://laravel.com/rust/docs/routing).
- Modern frontends in React or Vue with [Inertia](https://laravel.com/rust/docs/inertia).
- Expressive [request validation](https://laravel.com/rust/docs/validation).
- Multiple back-ends for [session](https://laravel.com/rust/docs/session) and [cache](https://laravel.com/rust/docs/cache) storage.
- Expressive, intuitive [database ORM](https://laravel.com/rust/docs/models).
- Database agnostic [schema migrations](https://laravel.com/rust/docs/migrations).
- [Robust background job processing](https://laravel.com/rust/docs/queues).
- [Concurrent task management](https://laravel.com/rust/docs/tasks).
- [Durable, fault-tolerant workflows](https://laravel.com/rust/docs/workflows).
- [Real-time event broadcasting](https://laravel.com/rust/docs/broadcasting).

Laravel is accessible, powerful, and provides tools required for large, robust applications.

## Quick Start

Needs only Docker with the Compose plugin.

```sh
git clone <this repo> openoxide && cd openoxide
./install.sh
```

`install.sh` writes a `.env` with fresh random secrets, builds the image, starts the panel and waits until it is healthy, then prints the URL (default `http://<your-ip>:8000`). Open it and register the first account. Use `PORT=9000 ./install.sh` for another port.

Or skip the script: `docker compose up -d --build` (panel on `http://localhost:8000`).

- One container runs the web server, queue worker, scheduler and Reverb, and applies migrations on every start.
- The database is SQLite (the only driver compiled into this build), stored in the volume.
- Data (database, `storage/`, and the `agent-ca/` certificate authority) lives in the `openoxide_storage` volume. `docker compose down` keeps it; `docker compose down -v` deletes it.
- Ports: `PORT` (panel, 8000), `REVERB_PORT` (8080), `TERMINAL_PORT` (8001), `TUNNEL_PORT` (7443, where managed hosts dial in). Set `OPENOXIDE_PUBLIC_URL` when hosts reach the panel through another address.
- Browse the panel at the host in `APP_URL` (the installer sets your machine's IP); other hostnames get `400 Bad Request` in production. Edit `APP_URL` in `.env` and re-run `./install.sh` to change it.
- Logs: `docker compose logs -f`. Stop: `docker compose stop`. Update: `git pull && ./install.sh`.
- Contributors: use `compose.dev.yml` (live-reload dev container) instead.

## OpenOxide host (gRPC + WASM)

Each managed server runs a small `openoxide-host` (`crates/host_runner`) as a systemd service. The panel talks to it over gRPC (`crates/agent_grpc`): `ExecTask`, `UploadFile`, the PTY `Shell`, and WASM guest modules (`crates/wasm_monitor`) pushed with `PushModule`. A host behind NAT dials the panel's tunnel listener (`OPENOXIDE_TUNNEL_LISTEN`); a reachable host can be dialed through the server's `grpc_endpoint`. SSH stays the bootstrap and fallback path.

- **One facade:** `ServerExecutor` (`src/services/server_executor.rs`) is the only place that checks `server.transport` and `agent::is_live`. A live host (and `transport != ssh`) carries `exec`, `exec_stream`, `upload` and `shell` over gRPC; otherwise (and `transport != agent`) the same calls run over SSH (`oxos` + `russh`). Deployments, the Traefik proxy and the browser terminal all use it.
- **Release:** `scripts/release-host.sh [x86_64] [aarch64] [--rollout]` builds the static musl `openoxide-host` and `wasm_monitor.wasm`, publishes whatever changed, and with `--rollout` queues host updates. Versions are `<host_runner version>+<content hash>`, which the host computes from its own binary, so no manual bump is needed. `scripts/build-host.sh` only stages (in `storage/app/agent/`); setup and updates auto-publish a staged build that was never published. `agent:publish` and `module:publish` publish single files.
- **Rollback:** an upgrade keeps the running binary and unit as `*.prev`. If the new host does not start, or a host that was connected does not reconnect with the new build within `OPENOXIDE_AGENT_RECOVERY_WAIT_SECONDS`, the panel restores them. `laravel agent:rollback <server>` does it by hand. A rolled-back release is not retried automatically on that server; a new release, or running setup again, is.
- **Install:** "Setup Server" over SSH installs Docker, uploads the published binary (SHA-256 verified) to `/usr/local/bin/openoxide-host` and starts the `openoxide-host` systemd service (`deploy/openoxide-host.service`) with `/etc/openoxide/agent.env` (`OPENOXIDE_TOKEN`, `OPENOXIDE_TUNNEL_URL`, and `OPENOXIDE_ALLOW_SHELL=1` unless `OPENOXIDE_AGENT_ALLOW_SHELL=false`). Modules are synced to the host each time it connects. The server needs systemd; without it (Alpine/OpenRC) the install fails and SSH stays the transport, and Snap Docker is not supported. Re-running setup on a server with the older `openoxide-agent` container copies its deploy files from `/var/lib/openoxide/bin/{apps,compose,db}` into `/opt/openoxide` (existing files win, originals are kept), then removes the container; check compose stacks that use relative bind mounts afterwards. Logs: `journalctl -u openoxide-host`.
- **Terminal:** the Servers page terminal uses the host's gRPC `Shell` when connected and an SSH PTY when it is not. The gRPC shell is a root shell on the host itself.
- **Processes:** run the web server, `queue:work` and the scheduler (`schedule:work`, or `schedule:run` from cron every minute); `npm run dev` and the dev container start all of them. The scheduler checks heartbeats every 15 s, marks silent hosts unreachable, restarts the service over SSH, and alerts once through the user's notification channels if the server stays down. Use a shared cache store (`database` or `redis`) so `without_overlapping` and `on_one_runner` coordinate.
- **Commands:** jobs and handlers queue rows in `agent_commands` when the host link lives in another process; the web process that holds the link dispatches them and writes output back, so it works across processes on SQLite and Postgres without Redis.
- **Live UI:** set `BROADCAST_CONNECTION=reverb` plus the `REVERB_*`/`VITE_REVERB_*` values to stream metrics to the Servers page; without them the page polls every 10 s.
- **Security:** the host token is `{server_id}.{secret}`, compared in constant time; rotate it with `laravel agent:token <server>`. The host enforces an exec allow-list (`docker`, `git`, `mkdir`, `test`, `tee`) with validated subcommands and upload roots; the shell is off unless `OPENOXIDE_ALLOW_SHELL=1`. The service runs as root, so the host token and the browser terminal (on by default) give root on the server; set `OPENOXIDE_AGENT_ALLOW_SHELL=false` to turn the terminal off.

Host settings live in `src/config/agent.rs` (`OPENOXIDE_*` variables in `.env.example`).

## Learning Laravel

Laravel for Rust has extensive and thorough [documentation](https://laravel.com/rust/docs), making it a breeze to get started with the framework. If you're new to Laravel for Rust, start with the [installation guide](https://laravel.com/rust/docs/installation).

## Code of Conduct

In order to ensure that the Laravel community is welcoming to all, please review and abide by the [Code of Conduct](https://laravel.com/docs/contributions#code-of-conduct).

## Security Vulnerabilities

Please review [our security policy](https://github.com/laravel/rust/security/policy) on how to report security vulnerabilities.

## License

Laravel for Rust is open-sourced software licensed under the [MIT license](https://opensource.org/licenses/MIT).
