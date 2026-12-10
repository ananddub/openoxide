# Docker development panel

From the repository root, build and start the development panel. The first startup installs Node dependencies and compiles Rust, so allow time for the initial build.

```sh
docker compose --env-file /dev/null -f compose.dev.yml up -d --build --wait --wait-timeout 900
```

Open http://127.0.0.1:18000 and register a local account. The container bind-mounts the repository at `/app`. Vite applies frontend changes with HMR. Nodemon rebuilds Rust and restarts the web server and queue worker when their sources change. Reverb handles the dashboard's WebSocket connections.

Docker volumes hold `target/`, `node_modules/`, and `storage/` (including SQLite and the generated application key). A separate public volume keeps Vite's `public/hot` file independent of a Vite server running on the host. Compose supplies the container environment and masks the repository's `.env`. On startup, the container aligns the unprivileged panel user's UID and GID with the checkout owner so it can read owner-only source files.

Restart the panel after changing Node dependencies or adding a database migration. Startup refreshes the Node dependencies if the package files changed and applies pending migrations. Rebuild the image after changing the Dockerfile or entrypoint.

```sh
docker compose --env-file /dev/null -f compose.dev.yml logs -f panel
docker compose --env-file /dev/null -f compose.dev.yml restart panel
docker compose --env-file /dev/null -f compose.dev.yml down
```

| Service | Default host port | Override |
| --- | --- | --- |
| Panel | `18000` | `OPENOXIDE_DEV_WEB_PORT` |
| Reverb | `18080` | `OPENOXIDE_DEV_REVERB_PORT` |
| Vite and HMR | `15173` | `OPENOXIDE_DEV_VITE_PORT` |
| Reverse tunnel | `17443` | `OPENOXIDE_DEV_TUNNEL_PORT` |
| Terminal WebSocket | `18001` | `OPENOXIDE_DEV_TERMINAL_PORT` |

## Agent build

The `storage/` volume hides builds that `scripts/build-host.sh` stages in the checkout. Copy them into the panel before the first **Setup Server**, which publishes them:

```sh
./scripts/build-host.sh x86_64
tar -C storage/app -cf - agent |
  docker compose --env-file /dev/null -f compose.dev.yml exec -T --user openoxide panel \
    sh -c 'mkdir -p storage/app && tar -C storage/app -xf -'
```

A release that is already published takes precedence. To replace it, run `agent:publish` in the container with a new `--version`.

With the default ports, the panel's root URL redirects to the sign-in or registration page, which returns HTTP 200. Vite returns HTTP 200. Reverb returns HTTP 101 and sends a `pusher:connection_established` frame. The WebSocket stays open until the probe times out.

```sh
curl -fsSL -o /dev/null -w '%{http_code}\n' http://127.0.0.1:18000/
curl -fsS -o /dev/null -w '%{http_code}\n' http://127.0.0.1:15173/@vite/client
curl --http1.1 --include --no-buffer --max-time 3 \
  -H 'Origin: http://127.0.0.1:18000' \
  -H 'Connection: Upgrade' \
  -H 'Upgrade: websocket' \
  -H 'Sec-WebSocket-Version: 13' \
  -H 'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==' \
  'http://127.0.0.1:18080/app/openoxide-dev?protocol=7&client=js&version=8.6.0'
```

## SSH and reverse tunnel

The **Servers** page registers the Docker host automatically, attaches an Ed25519 key, and shows the server with a **This Host** badge. Copy the **Local host SSH** public key from **SSH Keys** to authorize it on the host account listed on the server. With a native installation, use the same **SSH Keys** page to copy the public key.

To set up the Docker host in one step, register your panel account and then run:

```sh
sudo ./scripts/provision-local-ssh.sh
```

The script enables `sshd`, allows key-only root login, generates `deploy/.local-ssh/id_ed25519`, trusts it in root's `authorized_keys`, records the panel account in `deploy/.local-ssh/panel.env`, and recreates the panel. It is safe to re-run. Reload the **Servers** page afterwards so OpenOxide imports the key. If more than one account exists, choose one with `sudo OPENOXIDE_CURRENT_HOST_OWNER_ID=<id> ./scripts/provision-local-ssh.sh`.

The host SSH daemon must accept connections on the Docker host-gateway address. Set `OPENOXIDE_CURRENT_HOST_PORT` if the daemon uses a different port. For native installations, pass a panel-readable output directory as the script's argument, then set `OPENOXIDE_CURRENT_HOST_KEY` to the generated `id_ed25519` path and `OPENOXIDE_CURRENT_HOST_OWNER_ID` to your account ID. To revoke the credential, remove its entry from root's `authorized_keys`. For a Vagrant guest, add it as a remote server using the connection details from `vagrant ssh-config`.

The reverse tunnel defaults to a loopback publication and advertises the published port to the agent on the Docker host. For a VM or other remote host to dial back, publish on a host IP it can reach and advertise that same endpoint. For example, if the local libvirt bridge address is `192.168.122.1`:

```sh
OPENOXIDE_DEV_TUNNEL_BIND=192.168.122.1 \
OPENOXIDE_DEV_TUNNEL_PUBLIC=192.168.122.1:17443 \
docker compose --env-file /dev/null -f compose.dev.yml up -d --wait --wait-timeout 900
```

Allow inbound TCP on the published tunnel port from the managed machine if the host firewall filters that path. The SSH connection test and the agent's reverse tunnel are separate checks.

## SSH and tunnel verification

| Test | Result |
| --- | --- |
| Panel to Fedora through `host.docker.internal:22` | HTTP 422, connection refused. The system SSH daemon was inactive. |
| Panel to Fedora through a temporary key-only SSH daemon bound to `172.17.0.1:12223` | HTTP 200. The russh probe identified Fedora Linux 45. |
| Panel directly to the Vagrant guest at `192.168.122.82:22` | HTTP 422, connection refused on the Docker-to-libvirt path. |
| Panel to the Vagrant guest through a temporary TCP relay from `172.17.0.1:12222` to `192.168.122.82:22` | HTTP 200. The russh probe identified Ubuntu 24.04.2 LTS. SSH authentication and command execution took place on the guest. |
| Vagrant guest back to `192.168.122.1:17443` | A temporary `openoxide-host` 0.1.1 process authenticated over the published tunnel. The panel reported `connected` and `live: true`. An invalid token produced `ERR unauthorized`. |

The successful paths required no firewall rule changes on this machine. The probe SSH daemon and relay were temporary. To repeat the Fedora test against the system SSH daemon, start it and ensure it listens on a Docker-reachable interface. For the Vagrant test, allow Docker-to-libvirt forwarding or relay the guest's SSH port through the host. The relay used for verification was `socat TCP4-LISTEN:12222,bind=172.17.0.1,reuseaddr,fork TCP4:192.168.122.82:22`.
