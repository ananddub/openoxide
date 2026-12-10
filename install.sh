#!/usr/bin/env bash
# OpenOxide installer.
#   curl -sSL https://raw.githubusercontent.com/ananddub/openoxide/master/install.sh | bash                # Docker (default)
#   curl -sSL https://raw.githubusercontent.com/ananddub/openoxide/master/install.sh | bash -s -- --binary # binary + systemd
#
# Modes:
#   (default)  Docker. Installs Docker if missing (get.docker.com), makes sure the daemon is running, creates
#              ~/openoxide, pulls the prebuilt dubeyanand/openoxide image (never builds from source)
#              and starts it with `docker compose up -d --no-build --wait`.
#   --binary   Download the release tarball, verify its sha256, install to /opt/openoxide and run it as the
#              `openoxide` systemd service (needs systemd, curl, tar; root or sudo).
#   --docker   Same as the default. OPENOXIDE_INSTALL_MODE=docker|binary also selects the mode.
# Options via environment: PORT (8000), OPENOXIDE_VERSION (latest), OPENOXIDE_DIR (/opt/openoxide for binary,
#   ~/openoxide for docker outside a checkout), OPENOXIDE_IMAGE.
set -euo pipefail

repo="ananddub/openoxide"
raw="https://raw.githubusercontent.com/${repo}/master"
mode="${OPENOXIDE_INSTALL_MODE:-}"

for arg in "$@"; do
    case "$arg" in
        --docker) mode=docker ;;
        --binary) mode=binary ;;
        -h|--help) sed -n '2,14p' "${BASH_SOURCE[0]:-$0}" 2>/dev/null || true; exit 0 ;;
        *) echo "unknown argument: $arg (use --binary or --docker)" >&2; exit 2 ;;
    esac
done

die() { echo "error: $*" >&2; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || die "$1 is required: $2"; }
random() { openssl rand -hex "$1" 2>/dev/null || head -c "$1" /dev/urandom | od -An -tx1 | tr -d ' \n'; }

# A checkout means this script sits next to compose.yml (never true when piped into bash).
src_dir=""
if [ -n "${BASH_SOURCE[0]:-}" ] && [ -f "${BASH_SOURCE[0]}" ]; then
    d="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    [ -f "$d/compose.yml" ] && [ -f "$d/Dockerfile" ] && src_dir="$d"
fi

mode="${mode:-docker}"
case "$mode" in docker|binary) ;; *) die "unknown mode '$mode' (docker or binary)";; esac

# Address the panel is reached on; APP_URL must match it or the panel answers 400 to other Host headers.
# Prefer the public IP (cloud VMs behind 1:1 NAT only expose a private IP locally), then LAN IP, then localhost.
is_ip() { printf '%s' "$1" | grep -Eq '^([0-9]{1,3}\.){3}[0-9]{1,3}$'; }
host="${OPENOXIDE_HOST:-}"
if [ -z "$host" ] && command -v curl >/dev/null 2>&1; then
    for svc in https://api.ipify.org https://checkip.amazonaws.com https://ifconfig.me; do
        cand="$(curl -fsS --max-time 3 "$svc" 2>/dev/null | tr -d '[:space:]' || true)"
        if is_ip "$cand"; then host="$cand"; break; fi
    done
fi
[ -n "$host" ] || host="$(ip -4 route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' | head -n1 || true)"
[ -n "$host" ] || host="$(hostname -I 2>/dev/null | awk '{print $1}' || true)"
host="${host:-localhost}"

wait_http() {
    for _ in $(seq 1 60); do
        curl -fsS -o /dev/null "$1" 2>/dev/null && return 0
        sleep 1
    done
    return 1
}

# Existing values win, so re-running upgrades without changing config.
env_get() { [ -f "$1" ] && sed -n "s/^$2=//p" "$1" | tail -n1 || true; }

# Run privileged commands directly as root, through sudo otherwise.
as_root() {
    if [ "$(id -u)" -eq 0 ]; then "$@"
    else need sudo "run as root or install sudo"; sudo "$@"; fi
}

ensure_docker() {
    [ "$(uname -s)" = Linux ] || command -v docker >/dev/null 2>&1 || die "install Docker Desktop first: https://docs.docker.com/get-docker/"
    if ! command -v docker >/dev/null 2>&1; then
        need curl "install curl"
        echo "Docker not found, installing it with get.docker.com..."
        curl -fsSL https://get.docker.com | as_root sh || die "Docker installation failed: https://docs.docker.com/engine/install/"
    fi
    if ! docker info >/dev/null 2>&1; then
        if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
            as_root systemctl enable --now docker >/dev/null 2>&1 || true
        else
            as_root service docker start >/dev/null 2>&1 || true
        fi
        for _ in $(seq 1 15); do as_root docker info >/dev/null 2>&1 && break; sleep 1; done
    fi
    # Without access to the socket (not root, not in the docker group) fall back to sudo for every docker call.
    if docker info >/dev/null 2>&1; then docker_cmd=(docker)
    elif as_root docker info >/dev/null 2>&1; then docker_cmd=(sudo docker)
    else die "cannot reach the Docker daemon (is it running?)"; fi
    "${docker_cmd[@]}" compose version >/dev/null 2>&1 || die "the docker compose plugin is missing: https://docs.docker.com/compose/install/linux/"
}

port_in_use() {
    if command -v ss >/dev/null 2>&1; then ss -tln 2>/dev/null | awk '{print $4}' | grep -Eq "[:.]$1\$"
    else return 1; fi
}

install_docker() {
    docker_cmd=(docker)
    ensure_docker
    local d=("${docker_cmd[@]}")

    local dir
    if [ -n "$src_dir" ]; then
        dir="$src_dir"
    else
        need curl "install curl"
        dir="${OPENOXIDE_DIR:-$HOME/openoxide}"
        mkdir -p "$dir"
        curl -fsSL "$raw/compose.yml" -o "$dir/compose.yml"
    fi
    cd "$dir"

    local port="${PORT:-$(env_get .env PORT)}"
    port="${port:-8000}"
    if [ ! -f .env ]; then
        # APP_KEY stays empty on purpose: the container generates one and keeps it on its volume.
        cat > .env <<ENV
PORT=${port}
APP_URL=http://${host}:${port}
REVERB_HOST=${host}
REVERB_APP_KEY=$(random 8)
REVERB_APP_SECRET=$(random 16)
ENV
        chmod 600 .env
        echo "Created $dir/.env (APP_URL=http://${host}:${port})."
    fi
    [ -z "${OPENOXIDE_IMAGE:-}" ] || export OPENOXIDE_IMAGE

    local reverb="${REVERB_PORT:-$(env_get .env REVERB_PORT)}" terminal="${TERMINAL_PORT:-$(env_get .env TERMINAL_PORT)}" tunnel="${TUNNEL_PORT:-$(env_get .env TUNNEL_PORT)}"
    for p in "$port" "${reverb:-8080}" "${terminal:-8001}" "${tunnel:-7443}"; do
        if port_in_use "$p" && [ -z "$("${d[@]}" ps -q --filter label=com.docker.compose.project=openoxide 2>/dev/null)" ]; then
            die "port $p is already in use; free it or set PORT=... for the web port"
        fi
    done

    local image="${OPENOXIDE_IMAGE:-dubeyanand/openoxide:latest}"
    if ! "${d[@]}" compose -f compose.yml pull panel; then
        # A locally available image (OPENOXIDE_IMAGE, or loaded earlier) is enough.
        "${d[@]}" image inspect "$image" >/dev/null 2>&1 \
            || die "could not pull $image: it may not be published or public yet (try --binary, or set OPENOXIDE_IMAGE)"
    fi
    "${d[@]}" compose -f compose.yml up -d --no-build --wait

    local url
    url="$(env_get .env APP_URL)"
    cat <<MSG

OpenOxide is running: ${url:-http://localhost:${port}}
Open it and register the first account.

  logs:    docker compose -f $dir/compose.yml logs -f
  stop:    docker compose -f $dir/compose.yml stop
  remove:  docker compose -f $dir/compose.yml down        (add -v to delete all data)
  update:  re-run this installer
MSG
}

install_binary() {
    [ "$(uname -s)" = Linux ] || die "binary mode supports Linux only; use --docker"
    command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ] || die "binary mode needs systemd; use --docker"
    need curl "install curl"; need tar "install tar"; need sha256sum "install coreutils"
    case "$(uname -m)" in
        x86_64|amd64) arch=x86_64 ;;
        aarch64|arm64) arch=aarch64 ;;
        *) die "unsupported architecture: $(uname -m)" ;;
    esac

    local sudo=""
    if [ "$(id -u)" -ne 0 ]; then
        need sudo "run as root or install sudo"
        sudo="sudo"
    fi

    local dir="${OPENOXIDE_DIR:-/opt/openoxide}" name="openoxide-linux-${arch}" version="${OPENOXIDE_VERSION:-}"
    local base
    if [ -n "$version" ]; then base="https://github.com/${repo}/releases/download/${version}"
    else base="https://github.com/${repo}/releases/latest/download"; fi

    local tmp; tmp="$(mktemp -d)"
    trap "rm -rf '$tmp'" EXIT
    echo "Downloading ${name} (${version:-latest})..."
    curl -fSL --progress-bar "$base/${name}.tar.gz" -o "$tmp/${name}.tar.gz" || die "download failed (no such release for ${version:-latest}?); try --docker"
    curl -fsSL "$base/${name}.tar.gz.sha256" -o "$tmp/${name}.tar.gz.sha256" || die "checksum download failed"
    (cd "$tmp" && sha256sum -c "${name}.tar.gz.sha256") || die "sha256 verification failed"
    tar -C "$tmp" -xzf "$tmp/${name}.tar.gz"
    local pkg="$tmp/$name"
    [ -x "$pkg/openoxide-laravel" ] || die "release tarball has no openoxide-laravel binary"

    $sudo systemctl stop openoxide 2>/dev/null || true
    $sudo mkdir -p "$dir"
    # Replace code and assets; keep .env and storage/ (database, certificate authority, keys).
    for item in openoxide-laravel public resources database VERSION .env.example; do
        $sudo rm -rf "${dir:?}/$item"
        $sudo cp -r "$pkg/$item" "$dir/$item"
    done
    $sudo mkdir -p "$dir/storage/logs"
    $sudo rm -rf "$dir/storage/app/agent"
    $sudo mkdir -p "$dir/storage/app"
    $sudo cp -r "$pkg/storage/app/agent" "$dir/storage/app/agent"

    local port="${PORT:-$($sudo cat "$dir/.env" 2>/dev/null | sed -n 's/^PORT=//p' | tail -n1)}"
    port="${port:-8000}"
    if ! $sudo test -f "$dir/.env"; then
        local key
        key="$("$pkg/openoxide-laravel" key:generate --show)"
        $sudo tee "$dir/.env" >/dev/null <<ENV
APP_NAME=OpenOxide
APP_ENV=production
APP_DEBUG=false
APP_KEY=${key}
APP_URL=http://${host}:${port}
PORT=${port}
SERVER_HOST=0.0.0.0
SERVER_PORT=${port}
DB_CONNECTION=sqlite
DATABASE_URL=sqlite://${dir}/storage/database.sqlite
SESSION_DRIVER=database
CACHE_STORE=database
QUEUE_CONNECTION=database
BROADCAST_CONNECTION=reverb
REVERB_APP_ID=openoxide
REVERB_APP_KEY=$(random 8)
REVERB_APP_SECRET=$(random 16)
REVERB_HOST=${host}
REVERB_PORT=8080
REVERB_SCHEME=http
REVERB_SERVER_HOST=0.0.0.0
REVERB_SERVER_PORT=8080
OPENOXIDE_TUNNEL_LISTEN=0.0.0.0:7443
OPENOXIDE_TERMINAL_PUBLIC_PORT=8001
ENV
        $sudo chmod 600 "$dir/.env"
        echo "Created $dir/.env (APP_URL=http://${host}:${port})."
    fi
    $sudo touch "$dir/storage/database.sqlite"

    $sudo tee /etc/systemd/system/openoxide.service >/dev/null <<UNIT
[Unit]
Description=OpenOxide panel
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
WorkingDirectory=${dir}
EnvironmentFile=${dir}/.env
Environment=TOKIO_WORKER_THREADS=2 DB_MAX_CONNECTIONS=4
ExecStartPre=${dir}/openoxide-laravel migrate --force
ExecStart=${dir}/openoxide-laravel serve:all
Restart=on-failure
RestartSec=3
LimitNOFILE=65536

[Install]
WantedBy=multi-user.target
UNIT
    echo "Running migrations..."
    $sudo bash -c 'cd "$1" && set -a && . ./.env && set +a && ./openoxide-laravel migrate --force' _ "$dir" || die "migrate failed"
    $sudo systemctl daemon-reload
    $sudo systemctl enable --now openoxide

    local url
    url="$($sudo sed -n 's/^APP_URL=//p' "$dir/.env" | tail -n1)"
    echo "Waiting for the panel..."
    wait_http "http://127.0.0.1:${port}/up" || die "the panel did not become healthy; see: journalctl -u openoxide -n 50"
    cat <<MSG

OpenOxide is running: ${url:-http://${host}:${port}}
Open it and register the first account.

  status:  systemctl status openoxide
  logs:    journalctl -u openoxide -f
  stop:    sudo systemctl stop openoxide
  update:  re-run this installer (keeps $dir/.env and $dir/storage)
MSG
}

case "$mode" in
    docker) install_docker ;;
    binary) install_binary ;;
esac
