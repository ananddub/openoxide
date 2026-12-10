# OpenOxide (`openoxide-laravel`) — Project Overview

OpenOxide is a **self-hosted PaaS control panel** (in the spirit of Dokploy / Coolify). You install the panel once, connect your servers, and deploy applications, Docker Compose / Swarm stacks and managed databases to them from a web UI or an API. The backend is **Rust** (the `laravel-rust` framework on Axum/Tokio); the frontend is **React 19 + TypeScript** served through **Inertia**.

> Status note: this overview was written from a read-only inspection of the repository (routes, handlers, models, crates, pages, migrations, tests). Anything described here has code behind it; see [Known Limitations](#10-known-limitations--honest-scope-notes) for the caveats. Nothing in this document was verified by running a live deployment.

---

## 1. Tech Stack

| Layer | Technology |
| --- | --- |
| Web framework | `laravel-rust` 0.2 (Laravel-style framework for Rust) on **Axum 0.8** + **Tokio**; features: `database-sqlite`, `redis`, `sqs`, `s3`, `reverb` |
| Database | **SQLite** (`DB_CONNECTION=sqlite`) via the framework's SQLx-based query builder; the code is written to stay portable to Postgres |
| Realtime | Laravel Reverb–compatible WebSocket server + `laravel-echo` / `pusher-js` on the client |
| Frontend | **React 19**, **TypeScript**, **Inertia v3**, **Vite** (Vite Plus `vp` toolchain), **Tailwind CSS 4**, shadcn / Base UI, `lucide-react`, `sonner` |
| Frontend extras | `@xyflow/react` + dagre (architecture canvas), `@xterm/xterm` (terminals), CodeMirror 6 (YAML/Compose editor & diffs), world-map traffic analytics |
| Remote ops | gRPC (`tonic`-style, in `agent_grpc`), `russh` SSH, mTLS (`rcgen`, `x509-parser`) |
| Other Rust deps | `jsonwebtoken`, `lettre` (SMTP), `maxminddb` (GeoIP for analytics), `cronexpr`, `mimalloc` |
| Remote agent | `openoxide-host`: static **musl** binary running a **wasmi** WebAssembly module runtime |

Rust edition 2024, resolver 3, `rust-version = 1.99`.

---

## 2. Workspace Structure

```
openoxide-laravel/
├── src/                     Panel application (library name: `app`)
│   ├── app.rs               Application::configure(): migrations, auth, routing, middleware, schedules
│   ├── routes/              web / api / channels / projects / infrastructure / integrations / settings
│   ├── http/                handlers (resource-oriented), dto, guards, middleware (Inertia)
│   ├── models/              ~30 models (project, service, server, deployment, certificate, dns, …)
│   ├── services/            agent (gRPC/mTLS/session), deploy engine, analytics, git, vault, S3, DNS, notifications, terminal, templates, proxy/routing, ssh
│   ├── actions/             backups, certificates, deployments, dns, schedules, server_leases, services
│   ├── jobs/                queued jobs (deploy, setup server, backup, schedules, certificates, analytics, retention, agent recovery, route sync, deploy logs)
│   ├── events/ listeners/   deployment-finished, audit-log, dashboard, agent events
│   ├── console/             CLI commands (e.g. `host:publish`)
│   └── config/              typed config sections (agent, analytics, retention, servers, services…)
├── crates/
│   ├── os            (pkg `oxos`)  System-operations toolkit: local + remote exec, SSH (russh), Docker, Git, rsync, rclone, archives, files/dirs, systemd services, firewall, WireGuard, network, ports, disk, GPU, etc.
│   ├── builder       Build/deploy planning: Dockerfile, Nixpacks, Railpack, Heroku & Paketo buildpacks, static sites, Compose, Swarm, Traefik labels
│   ├── platform      Backups (DB + volume), server setup, Traefik config generation, git-provider clients (GitHub/GitLab/Gitea/Bitbucket/custom + OAuth), AI clients, mTLS CA/cert issuing
│   ├── dns           Managed-DNS provider clients (zones & records)
│   ├── agent_grpc    gRPC protocol + client (proto build), TLS, keepalives, tunnel handshake
│   ├── host_runner   The `openoxide-host` binary (agent): gRPC server, WASM module host, PTY shell, sandbox, tunnel dial-out, mTLS
│   ├── sh_macros     Proc macros (`sh!` / IR) that compile shell-style scripts into a typed command IR
│   └── wasm_monitor  WASM guest module (monitoring: Docker container stats, host metrics) built for `wasm32-unknown-unknown`
├── resources/js/            Inertia pages + components
├── database/migrations/     62 migrations (Rust schema-builder files)
├── docker/ (dev, toolbox)   Dev container image and the optional toolbox image
├── deploy/                  openoxide-host.service (systemd unit)
├── scripts/build-host.sh    Build/stage/publish openoxide-host + monitor.wasm
├── compose.dev.yml          One-command dev environment
└── tests/                   ~48 feature/integration test files
```

`default-members` excludes `wasm_monitor` (it is built explicitly for wasm), so plain `cargo build/test` skips it.

---

## 3. Architecture & How It Works

### 3.1 Panel ↔ remote server communication

The panel manages servers through a small agent (`openoxide-host`) and talks to it over **gRPC** (`openoxide.agent.v1.AgentService`). Three paths exist:

1. **Direct gRPC** — the panel dials the agent's gRPC endpoint (reachable public/private IP).
2. **Dial-out tunnel** — for servers behind NAT / private networks. The agent opens an outbound connection to the panel's tunnel listener (`OPENOXIDE_TUNNEL_LISTEN`, default dev port `7443`), performs a hello/ACK handshake, and the panel then speaks gRPC *over that connection*. No inbound port is needed on the server.
3. **SSH fallback** — the panel uses `russh` (via `crates/os`) for bootstrap, setup, recovery and as a fallback executor when the agent is not available.

**mTLS.** The panel acts as its own certificate authority. It issues a per-server leaf certificate carrying **both** `ServerAuth` and `ClientAuth` extended key usages (so the same cert works whichever side dials — direct or tunnel). Connections use **HTTP/2 keepalive** (interval + timeout) and **TCP keepalive** to detect dead links quickly; agents silent for ~45s (configurable) are marked unreachable, with a boot grace period so agents can reconnect after a panel restart.

### 3.2 The `openoxide-host` agent

A deliberately "dumb" **static musl binary** installed as a **systemd service** (`deploy/openoxide-host.service`). It only provides generic primitives; behaviour lives in **WASM modules** the panel pushes and invokes:

- RPCs: `Invoke` (stream to a module), `PushModule` / `RollbackModule` / `ModuleSync` (sha256-verified, smoke-tested, atomic swap, previous version kept), `Shell` (PTY + resize), `ExecTask`, `UploadFile`, `Heartbeat`, `StreamContainerStats`.
- Guest primitives: allow-listed `exec` (no shell), confined `fs_read/fs_write/fs_list`, HTTP over allow-listed unix sockets (Docker socket), and streaming output.
- Sandboxing: fuel budgets, memory caps, concurrency cap (32 guests).
- **Optional `openoxide-toolbox` container**: run allow-listed programs inside a long-lived helper container through the Docker API, so the host itself only needs Docker.
- **Auto-recovery / upgrade**: if an agent goes unreachable, the `RecoverAgent` job restarts it over SSH and waits for it to dial back; upgrades are staged from published releases (`agent_releases`, per-server held version, upgrade endpoint).
- Built and staged by `scripts/build-host.sh` (see §8).

### 3.3 Typed builder pattern

All OS / Docker / Git / systemd / file / build operations go through typed builders in `crates/os` and `crates/builder` (plus the `sh!` IR macro in `sh_macros`) instead of ad-hoc shell strings. The same operation description can therefore run **locally, over SSH, or through the agent**, which keeps the deploy engine independent of *where* a command executes. This is also a project rule: if a builder method is missing, it is reported rather than worked around with raw shell.

### 3.4 Deploy flow (high level)

`POST /services/{id}/deploy` (rate-limited) → queued `DeployService` job → per-server operation lease / per-service lock → plan (`services/deploy/plan.rs` maps source + builder to a `builder` spec) → clone/build/pull → deploy (container, Compose, or `docker stack deploy`) → Traefik route sync → `DeploymentFinished` event → notifications + audit log + dashboard broadcast. Logs stream over WebSockets.

---

## 4. Feature Inventory

Everything below is backed by routes, handlers, pages or crates in the repo.

### 4.1 Projects & environments
- Projects contain **Environments**; each environment holds shared variables and **Services**.
- Environment-level variables with service-level overrides; editable env rows UI.
- **Service Templates** gallery (`/templates`, with files and logos) and one-click `install_template`.
- Minimal, Dokploy-style **create flows** for Applications and Compose services.
- Tags on projects; domains, ports, mounts, security (basic-auth style), redirects per service.

### 4.2 Applications
- **Sources (6):** GitHub, GitLab, Gitea, Bitbucket, Custom Git (SSH key), Docker image (incl. private registry).
- **Builders (6):** Dockerfile, Nixpacks, Railpack, Static (optional SPA mode), Heroku buildpacks, Paketo buildpacks.
- Git **submodules**, branch/repo pickers via provider APIs, OAuth (GitHub manifest flow, GitLab/Gitea/Bitbucket) and **push webhooks** (`/webhooks/{github,gitlab,gitea,bitbucket}`) with rotatable webhook secrets.
- **Deploy cancel**, **manual rollback**, and **auto-restore** of the previous deployment on failure; **per-service deploy locks** and per-server operation leases (one install/restart/setup at a time).
- Stop / restart, clear deployment history, deployment log viewer.

### 4.3 Docker Compose & Swarm stacks
- Compose from **raw YAML** (CodeMirror editor with lint/diff) or from a **Git repo**.
- Two run modes: plain **Docker Compose**, or **Swarm stack** (`docker stack deploy`).
- **Stale-network recovery** when Compose networks are left behind (test: `compose_stale_network.rs`).
- **Container selector** for terminals/logs in multi-container services.

### 4.4 Managed databases
- Engines in the deploy engine: **PostgreSQL** (incl. pgvector), **MySQL**, **MariaDB**, **MongoDB**, **Redis** — plus **libSQL** appears in code.
- Connection cards, resource settings, **S3-compatible backups** (scheduled and on demand, retention policies) and **restore** (`backup_restores`).
- Dump/restore commands use `pipefail` and `--routines` (MySQL/MariaDB) so failures and stored routines aren't silently lost.
- Volume backups also exist alongside database backups.

### 4.5 Domains, Traefik & certificates
- Per-service domains, with automatic Traefik routing; **Traefik web server management** page (`/infra`): per-server status, start/stop/restart/apply, logs, config, and a file browser/editor for Traefik dynamic config.
- **Certificates:** issue/renew/regenerate, **install onto a server** (installations), with an **`auto_renew`** option and renewal history.

### 4.6 Observability
- **Visual topology / Architecture canvas** (React Flow + dagre) showing services and their relationships.
- **Per-service HTTP analytics:** requests chart, geography/traffic world map (GeoIP), collected from Traefik access logs, with sync endpoint.
- **Live logs** and **WebSocket terminals** into containers and servers (xterm, container selector); per-server and per-service metrics from the monitor WASM module; retention jobs prune old data.

### 4.7 Schedules (cron)
- **Global and scoped** schedules: **Host**, **Remote Server**, or **Service** scope; command or script.
- Cron input with validation, enable/disable, **Run now**, **run history**, and **cancel a running schedule**. Also triggerable over the API.

### 4.8 DNS management
- **7 providers:** Cloudflare, Hostinger, Infomaniak, OVH, Porkbun, Route 53, Spaceship.
- Provider credential test, zone sync, record sync, create/update/delete (including **batch delete**), validation, and auto-sync.

### 4.9 Vault integration
- HashiCorp **Vault / OpenBao** providers. Env values can contain `${{vault.<provider>.<path>:<field>}}`; references are resolved **at deploy time** (unterminated references and multi-line secrets are rejected with clear errors).

### 4.10 Notifications
- **12 channels in code:** Slack, Telegram, Discord, Lark, SMTP, Resend, Gotify, ntfy, Mattermost, Pushover, custom webhook, and SMS (Telnyx). *(The original brief said 11; the code has 12.)*
- Per-channel **event toggles**, channel test button, and an **in-app notification inbox** (read/unread; realtime).

### 4.11 Security, auth & governance
- Session auth (login/register), profile, password, **session management** (list/revoke others).
- **`/api/v1` Bearer API tokens** (deployments list/get/create/cancel, schedule get/run, version) with token management UI.
- **Audit log** with JSON viewer and CSV/export.
- **SSH keys** (generate/import), **Tags**, **Container registries**, **S3 destinations**, **Mail providers**, **Git providers**.
- Rate limits on deploy, backup and analytics-sync routes.

### 4.12 Server management
- Add server, connection test, **automated server setup** (installs Docker, Traefik, agent; supports a supported-OS list; requires root/sudo), live setup stream, agent panel (status, upgrade, uninstall), container listing, terminal.

### 4.13 Frontend pages (`resources/js/pages`)
`Welcome`, `auth/Login`, `auth/Register`, `Projects`, `ProjectShow`, `ServiceShow` (tabs: General, Deployments, Logs, Domains, Backups, Schedules, Analytics, Architecture, Advanced…), `Deployments`, `DeploymentShow`, `Servers`, `Infra`, `Certificates`, `Schedules`, `DnsProviders`, `DnsZones`, `DnsRecords`, `GitProviders`, `Registry`, `Destinations`, `Vault`, `Mail`, `Notifications`, `SshKeys`, `Tags`, `Settings`, `Error`.

---

## 5. Database & Migrations

- **SQLite** by default (`storage/database.sqlite`; in dev, a named volume). The same app is written with the schema builder / query builder, so switching to Postgres should only need `.env` + Cargo driver changes.
- **62 forward-only migrations** (Rust files, `database/migrations/`): users, cache, jobs, ssh_keys, servers (+agent/runtime/proxy/grpc fields), projects, services (many option columns), deployments (+rollback columns), tags, destinations, vault_providers, registries, git_providers, environments, mail_providers, notification_channels, audit_logs, schedules (+scope/script), schedule_runs, server_metrics, agent_releases, agent_commands, agent_modules, certificates, server_setups, operation leases, DNS tables, service analytics tables, api_tokens, in_app_notifications, retention indexes.
- **Secrets are stored encrypted** (provider credentials, tokens, keys) using the framework's encryption.
- Sessions, cache and queue use the database driver by default; Redis/SQS are enabled as optional drivers.

---

## 6. Background Processing

Queued jobs (`queue:work`) and a scheduler (`schedule:work`) run alongside the web server: deploys, server setup, backups, schedule runs, certificate install, route sync, analytics collection, deploy-log persistence, retention cleanup, and agent recovery. The scheduler also ticks agent bookkeeping (e.g. panel-start recording every 30s, gRPC maintenance every 15s).

---

## 7. Getting Started (Dev)

**Docker-based dev environment**

```sh
docker compose -f compose.dev.yml up --build
```

This starts a single `panel` container (8 CPU / 16 GB cap) with the Rust server, queue worker, scheduler and Vite. Default host ports (all bound to 127.0.0.1 unless noted):

| Purpose | Default port |
| --- | --- |
| Web UI | `18000` |
| Reverb WebSocket | `18080` |
| Vite HMR | `15173` |
| Terminal | `18001` |
| Agent tunnel | `17443` (bind configurable) |

Override with `OPENOXIDE_DEV_*` variables. The container reaches the Docker host over SSH (`host.docker.internal`) using a key provisioned by `scripts/provision-local-ssh.sh` into `deploy/.local-ssh/`.

**Without Docker** (needs Rust toolchain, Node, and a `.env`): `npm run dev` runs server, queue worker, scheduler and Vite together; `cargo run -- migrate` applies migrations. Note that `.env.example` defaults to Postgres, so set `DB_CONNECTION=sqlite` and a SQLite `DATABASE_URL` for the SQLite setup used in dev.

**Building the agent**

```sh
rustup target add x86_64-unknown-linux-musl wasm32-unknown-unknown
scripts/build-host.sh [x86_64|aarch64] [--publish]
```

Builds `openoxide-host` (feature `tls` is required for mTLS) plus `monitor.wasm`, stages them under `storage/app/agent/`, and with `--publish` (or `laravel host:publish`) registers them in the DB. Server setup also auto-publishes staged builds.

**Tests & checks**

```sh
cargo test --workspace      # Rust: panel feature tests + every crate's tests
cargo clippy --all-targets
cargo fmt
npm run types:check         # tsc --noEmit
npm run check               # lint/format (Vite Plus)
npm run build               # production frontend build (build:ssr for SSR)
```

Tests are in separate files (never inline `#[cfg(test)]`): ~48 feature files in `tests/` (deployments, rollbacks, backups, DNS, certificates, schedules, vault, notifications, terminal, analytics, API tokens, mTLS, git-provider e2e for Gitea/GitLab, etc.) plus per-crate suites (e.g. `host_runner` gRPC/mTLS/tunnel/sandbox/stress/perf).

---

## 8. Project Conventions (short)

- Handlers are lean and resource-oriented (`index/show/store/update/destroy`); non-CRUD actions become focused sub-resource modules (e.g. `deployment_rollbacks`, `schedule_cancellations`).
- No database-specific SQL; use the schema/query builder.
- All remote operations go through the local `os` crate over SSH (no extra agents beyond the host binary / gRPC layer already in place).
- Always use typed builders (`OsCli`, `sh!`, `crates/builder`) rather than raw shell strings.

---

## 9. Suggested Reading Order

1. `src/app.rs` and `src/routes/` — what the panel exposes.
2. `src/services/deploy/` (+ `crates/builder`) — how a deploy is planned and executed.
3. `src/services/agent/` and `crates/host_runner/README.md` — the agent, mTLS and tunnel.
4. `resources/js/pages/ServiceShow.tsx` and `components/services/` — the main UI.

---

## 10. Known Limitations & Honest Scope Notes

- **Young project:** version `0.1.0`, `publish = false`, built on `laravel-rust` 0.2 — a pre-1.0 framework. Expect rough edges and API churn.
- **Single-node panel:** default storage is SQLite with database-backed queue/cache/sessions; there is no documented HA or multi-panel setup. Postgres portability is a design goal, not something verified here.
- **Server setup requirements:** needs root (or working sudo), a supported Linux distro (see `validation::supported_os`), and Docker Engine (Snap Docker is rejected). Remote servers must be able to reach the panel URL (a `localhost` panel URL is rejected for remote setup). The agent image is flagged unsupported on some CPU architectures; builds target x86_64 and aarch64 musl.
- **Agent is Linux-only**, and host/Docker features assume Docker Engine on the target.
- **Notification channel count:** 12 channels exist in code (including SMS via Telnyx), not 11.
- **DNS:** only the 7 listed providers; no generic RFC 2136 / other providers.
- **Databases:** libSQL has engine support in the deploy engine but is not part of the advertised five-engine set; managed DBs are Docker containers on your servers (not a hosted/replicated DB service).
- **Backups:** to S3-compatible destinations only.
- **Build tooling** (Nixpacks, Railpack, buildpacks) depends on those tools/images being available on the build server; behaviour is as good as the upstream tools.
- **Realtime features** (live logs, terminals, inbox) require the Reverb/WebSocket and terminal ports to be reachable from the browser.
- **Unverified here:** this document is based on code inspection; real-world behaviour on diverse servers (NAT'd hosts, Swarm clusters, large deployments) has not been validated by this review. The test suite includes real-provider e2e tests (Gitea/GitLab) that need those services available.
