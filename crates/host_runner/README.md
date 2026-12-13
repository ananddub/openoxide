# host_runner (`openoxide-host`)

A deliberately dumb static binary. It serves `openoxide.agent.v1.AgentService` and gives
`.wasm` guest modules four generic OS primitives; every behaviour beyond that lives in modules
the panel pushes (`PushModule`) and calls (`Invoke`), so new features never need a new host.

## gRPC surface

| RPC | Purpose |
| --- | --- |
| `Invoke(module, action, payload) -> stream InvokeChunk` | Generic dispatch to any loaded module. Frames: `DATA`/`STDOUT`/`STDERR`/`EVENT`, then one terminal `RESULT` or `ERROR` (with trap kind). |
| `PushModule` / `RollbackModule` / `ModuleSync` | sha256-verified, compiled and smoke-tested before an atomic swap; the old file stays as `.wasm.prev`. In-flight runs finish on the old code, heartbeats never notice. |
| `Shell` (PTY + resize), `ExecTask`, `UploadFile`, `Heartbeat`, `RunModule` | Unchanged host services. |

## Guest primitives (import module `oxide`, see `src/abi.rs`)

1. `exec` – allow-listed programs, no shell, process group killed on timeout/cancel; `"stream": true` forwards output as chunks.
2. `fs_read` / `fs_write` (atomic temp + rename) / `fs_list` – confined to `fs_roots` (`/opt/openoxide`, `/var/lib/openoxide`, `OPENOXIDE_FS_ROOTS`).
3. `unix_http` / `unix_http_stream` – HTTP/1.1 over allow-listed unix sockets (`/var/run/docker.sock`, `OPENOXIDE_DOCKER_SOCKET`) or loopback TCP.
4. `emit_chunk` – streams bytes to the `Invoke` caller through a small bounded channel: a slow consumer blocks the guest, a gone consumer aborts it.

Wasmi interprets each core module with a per-invocation linear-memory cap clamped to the
host ceiling. Guest execution uses a fuel budget scaled to the requested timeout and capped
independently of the wall-clock deadline that applies at host calls. Fuel measures
interpreter work, so a compute-heavy guest can time out before its wall-clock deadline.
Up to 32 guest invocations can run concurrently on blocking threads while the
current-thread Tokio runtime handles gRPC.

`StreamContainerStats` queries the Docker Engine over its Unix socket with up to eight
simultaneous samples. It reports an unavailable status when no configured Docker socket
can be reached. The monitor guest's `containers` action uses `unix_http` and accepts an
optional `{"socket":"/path/to/docker.sock"}` payload for an allow-listed socket.

## Toolbox mode

Runs the allow-listed programs (`ExecTask` and guest `exec`) inside a long-lived container
through the Docker Engine API, so the host needs only Docker. Off unless one of these is set;
flags win over variables.

| Variable | Flag | Default |
| --- | --- | --- |
| `OPENOXIDE_TOOLBOX_IMAGE` | `--toolbox-image` | `dubeyanand/openoxide-toolbox:latest` |
| `OPENOXIDE_TOOLBOX_CONTAINER` | `--toolbox-container` | `openoxide-toolbox` |

The image is pulled automatically from Docker Hub on first use if not present locally, or you can build it locally:

```sh
docker build -t dubeyanand/openoxide-toolbox docker/toolbox
```

The container is created and started on first use with host networking, the Docker socket and
every `fs_roots` entry mounted at its host path. After changing the image or roots, remove it
(`docker rm -f openoxide-toolbox`) so it is recreated.

* Only `fs_roots` are shared: host `~/.ssh`, `~/.docker/config.json` and other paths are not visible.
* `Shell` (PTY) and the `fs_*`, `unix_http` and upload services still run on the host.
* Timeout and cancellation kill the process tree found through the host's `/proc`, so the host
  must share a PID view with the Docker daemon.

## Release builds and performance checks

The existing `agent` and `wasm` Cargo profiles enable size optimization, LTO and stripping.
`crates/wasm_monitor/build.sh` writes a separate guest artifact and applies `wasm-opt -Oz`
when Binaryen is on `PATH`. Pass an output path to stage the optimized guest directly.

```sh
cargo build -p host_runner --profile agent
cargo build -p host_runner --profile agent --target x86_64-unknown-linux-musl
crates/wasm_monitor/build.sh
OPENOXIDE_BENCH_WASM="$PWD/target/wasm32-unknown-unknown/wasm/wasm_monitor.optimized.wasm" \
    cargo test -p host_runner --test perf -- --nocapture
```

The Linux benchmark reports loopback gRPC latency, process CPU time, `VmRSS`, `VmHWM`,
and DHAT heap allocations. It also checks eight concurrent streams, a cut in-memory link
and malformed uploads. Without `OPENOXIDE_BENCH_WASM`, it uses a small embedded Wasm guest.

## Connectivity

* Direct: `OPENOXIDE_GRPC_LISTEN` (default `127.0.0.1:50051`), `OPENOXIDE_TOKEN` bearer, optional TLS via `OPENOXIDE_TLS_CERT`/`OPENOXIDE_TLS_KEY`; add `OPENOXIDE_TLS_CLIENT_CA` to require a client certificate signed by that CA (mTLS). A partial TLS set is a startup error, never a silent downgrade.
* Dial-out (NAT, Vagrant): `OPENOXIDE_TUNNEL_URL=panel:port` (+ `OPENOXIDE_TUNNEL_TLS=1`). For mTLS also set `OPENOXIDE_TUNNEL_CA` (the only root trusted for the panel's certificate), `OPENOXIDE_TUNNEL_CLIENT_CERT`/`OPENOXIDE_TUNNEL_CLIENT_KEY` and optionally `OPENOXIDE_TUNNEL_SERVER_NAME`. The panel provisions all of these under `/etc/openoxide/certs/` on install. The host dials the panel's `OPENOXIDE_TUNNEL_LISTEN`, authenticates with one hello line, then serves gRPC on that socket while the panel is the HTTP/2 client. Redial uses exponential backoff (1 s to 60 s) with ±25 % jitter.
* The panel keeps SSH as the default fallback whenever no host link is live.
