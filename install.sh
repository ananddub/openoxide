#!/usr/bin/env bash
# OpenOxide installer.
#   curl -sSL https://raw.githubusercontent.com/ananddub/openoxide/master/install.sh | bash                # Docker (default)
#   curl -sSL https://raw.githubusercontent.com/ananddub/openoxide/master/install.sh | bash -s -- --binary # binary + systemd
#
# Modes:
#   (default)  Docker. Installs Docker if missing (get.docker.com), makes sure the daemon is running, creates
#              ~/openoxide, pulls the prebuilt dubeyanand/openoxide image (never builds from source)
#              and starts it with `docker compose up -d --no-build --wait`. Also sets up the local "Host": installs
#              sshd, creates an ed25519 key in <dir>/local-ssh, trusts it for root and wires OPENOXIDE_CURRENT_HOST*
#              into .env (skip with OPENOXIDE_LOCAL_HOST=0).
#   --binary   Download the release tarball, verify its sha256, install to /opt/openoxide and run it as the
#              `openoxide` systemd service (needs systemd, curl, tar; root or sudo).
#   --docker   Same as the default. OPENOXIDE_INSTALL_MODE=docker|binary also selects the mode.
# Options via environment: PORT (8000), OPENOXIDE_VERSION (latest), OPENOXIDE_DIR (/opt/openoxide for binary,
#   ~/openoxide for docker outside a checkout), OPENOXIDE_IMAGE.
set -Eeuo pipefail
trap 'rc=$?; echo "error: install.sh failed (exit $rc) at line $LINENO: $BASH_COMMAND" >&2' ERR

repo="ananddub/openoxide"
raw="https://raw.githubusercontent.com/${repo}/master"
mode="${OPENOXIDE_INSTALL_MODE:-}"

for arg in "$@"; do
    case "$arg" in
        --docker) mode=docker ;;
        --binary) mode=binary ;;
        -h|--help) sed -n '2,17p' "${BASH_SOURCE[0]:-$0}" 2>/dev/null || true; exit 0 ;;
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
    if ! docker info >/dev/null 2>&1 && ! as_root docker info >/dev/null 2>&1; then
        if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
            as_root systemctl enable --now docker || true
        else
            as_root service docker start || true
        fi
        for _ in $(seq 1 15); do as_root docker info >/dev/null 2>&1 && break; sleep 1; done
    fi
    # Without access to the socket (not root, not in the docker group) fall back to sudo for every docker call.
    if docker info >/dev/null 2>&1; then docker_cmd=(docker)
    elif as_root docker info >/dev/null 2>&1; then docker_cmd=(sudo docker)
    else die "cannot reach the Docker daemon (is it running?)"; fi
    "${docker_cmd[@]}" compose version || die "the docker compose plugin is missing: https://docs.docker.com/compose/install/linux/"
    # Non-root users: join the docker group for future shells (this run keeps using sudo docker).
    if [ "$(id -u)" -ne 0 ] && [ "${docker_cmd[0]}" = sudo ] && getent group docker >/dev/null 2>&1 && ! id -nG | tr ' ' '\n' | grep -qx docker; then
        as_root usermod -aG docker "${USER:-$(id -un)}" \
            && echo "Added ${USER:-$(id -un)} to the docker group (takes effect on next login)." || true
    fi
}

port_in_use() {
    if command -v ss >/dev/null 2>&1; then ss -tln 2>/dev/null | awk '{print $4}' | grep -Eq "[:.]$1\$"
    else return 1; fi
}

# Lets the panel container manage this machine as the local "Host" over SSH (host.docker.internal -> host sshd).
# Idempotent: reuses the key, never duplicates the authorized_keys entry, only appends missing .env values.
# Skip with OPENOXIDE_LOCAL_HOST=0.
install_ssh_server() {
    { command -v sshd >/dev/null 2>&1 || [ -x /usr/sbin/sshd ]; } && return 0
    echo "Installing the OpenSSH server..."
    if command -v apt-get >/dev/null 2>&1; then
        as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y openssh-server openssh-client || { as_root apt-get update && as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y openssh-server openssh-client; }
    elif command -v dnf >/dev/null 2>&1; then as_root dnf install -y openssh-server openssh-clients
    elif command -v yum >/dev/null 2>&1; then as_root yum install -y openssh-server openssh-clients
    elif command -v apk >/dev/null 2>&1; then as_root apk add --no-cache openssh
    elif command -v pacman >/dev/null 2>&1; then as_root pacman -S --noconfirm openssh
    else return 1; fi
}

sshd_bin() { command -v sshd 2>/dev/null || { [ -x /usr/sbin/sshd ] && echo /usr/sbin/sshd; }; }

provision_local_host() {
    local dir="$1" keydir="$1/local-ssh"
    [ "${OPENOXIDE_LOCAL_HOST:-1}" != 0 ] || return 0
    [ "$(uname -s)" = Linux ] || { echo "Skipping local Host SSH setup (Linux only); add this machine under Servers."; return 0; }

    install_ssh_server || { echo "warning: could not install openssh-server; add the local Host manually under Servers." >&2; return 0; }
    command -v ssh-keygen >/dev/null 2>&1 || { echo "warning: ssh-keygen missing; skipping local Host SSH setup." >&2; return 0; }
    local sshd; sshd="$(sshd_bin)" || true
    [ -n "$sshd" ] || { echo "warning: sshd not found; skipping local Host SSH setup." >&2; return 0; }

    # Key-only root login: the panel needs root to install its host agent.
    as_root mkdir -p /run/sshd /etc/ssh
    local dropin=/etc/ssh/sshd_config.d/99-openoxide-local.conf wanted='PermitRootLogin prohibit-password'
    if [ -d /etc/ssh/sshd_config.d ] && grep -Eqi '^[[:space:]]*Include[[:space:]].*sshd_config\.d' /etc/ssh/sshd_config 2>/dev/null; then
        if [ "$(as_root cat "$dropin" 2>/dev/null || true)" != "$wanted" ]; then
            printf '%s\n' "$wanted" | as_root tee "$dropin" >/dev/null
            as_root chmod 600 "$dropin"
        fi
    elif ! as_root grep -q '^# openoxide-local' /etc/ssh/sshd_config 2>/dev/null; then
        as_root sed -i "1i # openoxide-local\n$wanted" /etc/ssh/sshd_config
    fi
    as_root "$sshd" -t || { as_root rm -f "$dropin"; echo "warning: sshd config invalid; skipping local Host SSH setup." >&2; return 0; }
    # Read sshd -T fully before filtering: `| awk '...; exit'` makes sshd die of SIGPIPE, which pipefail turns into a silent exit.
    local sshd_conf; sshd_conf="$(as_root "$sshd" -T || true)"
    case "$(printf '%s\n' "$sshd_conf" | awk '$1 == "permitrootlogin" { print $2 }')" in
        no|forced-commands-only) echo "warning: another sshd config blocks root key login (grep -ri permitrootlogin /etc/ssh)." >&2; return 0 ;;
    esac
    if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
        as_root systemctl enable --now ssh || as_root systemctl enable --now sshd || true
        as_root systemctl reload ssh || as_root systemctl reload sshd || true
    else
        as_root service ssh start || as_root service sshd start || true
    fi

    # Keypair owned by root, mounted read-only into the container.
    as_root mkdir -p "$keydir"
    as_root chmod 700 "$keydir"
    as_root test -s "$keydir/id_ed25519" || {
        as_root rm -f "$keydir/id_ed25519" "$keydir/id_ed25519.pub"
        as_root ssh-keygen -t ed25519 -N '' -C openoxide-local -f "$keydir/id_ed25519"
    }
    as_root chmod 600 "$keydir/id_ed25519"

    local root_home pub blob authorized
    root_home="$(getent passwd root | cut -d: -f6)"; root_home="${root_home:-/root}"
    authorized="$root_home/.ssh/authorized_keys"
    pub="$(as_root ssh-keygen -y -f "$keydir/id_ed25519")"
    blob="$(printf '%s' "$pub" | awk '{print $2}')"
    as_root mkdir -p "$root_home/.ssh"
    as_root chmod 700 "$root_home/.ssh"
    as_root touch "$authorized"
    as_root grep -qF "$blob" "$authorized" || printf '%s openoxide-local\n' "$pub" | as_root tee -a "$authorized" >/dev/null
    as_root chmod 600 "$authorized"
    ! command -v restorecon >/dev/null 2>&1 || as_root restorecon -R "$root_home/.ssh" || true

    # Containers reach sshd through the docker bridge; ufw drops that unless allowed.
    local ssh_port
    ssh_port="$(printf '%s\n' "$sshd_conf" | awk '$1 == "port" { print $2; exit }')"; ssh_port="${ssh_port:-22}"
    if command -v ufw >/dev/null 2>&1 && as_root ufw status | grep -q '^Status: active'; then
        as_root ufw allow from 172.16.0.0/12 to any port "$ssh_port" proto tcp comment openoxide-local || true
    fi

    set_env() { grep -q "^$1=" .env 2>/dev/null || printf '%s=%s\n' "$1" "$2" >> .env; }
    set_env OPENOXIDE_CURRENT_HOST host.docker.internal
    set_env OPENOXIDE_CURRENT_HOST_PORT "$ssh_port"
    set_env OPENOXIDE_CURRENT_HOST_USER root
    set_env OPENOXIDE_CURRENT_HOST_OWNER_ID 1
    set_env OPENOXIDE_CURRENT_HOST_KEY /run/openoxide/local-ssh/id_ed25519
    set_env OPENOXIDE_LOCAL_SSH_DIR "$keydir"
    echo "Local Host SSH ready (root key login on port $ssh_port)."
}

verify_local_host() {
    [ "${OPENOXIDE_LOCAL_HOST:-1}" != 0 ] && [ -n "$(env_get .env OPENOXIDE_CURRENT_HOST)" ] || return 0
    local port; port="$(env_get .env OPENOXIDE_CURRENT_HOST_PORT)"
    if "${docker_cmd[@]}" compose -f compose.yml exec -T panel ssh -i /run/openoxide/local-ssh/id_ed25519 \
        -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=5 \
        -p "${port:-22}" root@host.docker.internal true; then
        echo "Local Host reachable from the panel container."
    else
        echo "warning: the panel container could not SSH to the host (port ${port:-22}); check sshd and the firewall." >&2
    fi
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

    # The dashboard updater pins the image it installed; re-running the installer means "upgrade".
    [ ! -f .env ] || [ -n "${OPENOXIDE_IMAGE:-}" ] || sed -i '/^OPENOXIDE_IMAGE=openoxide-managed:/d' .env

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
    # The panel needs the real public IPv4 for sslip.io domains even when APP_URL is a custom domain.
    if is_ip "$host" && ! printf '%s' "$host" | grep -Eq '^(0\.|10\.|127\.|169\.254\.|172\.(1[6-9]|2[0-9]|3[01])\.|192\.168\.|2(2[4-9]|[3-5][0-9])\.)' \
        && [ -z "$(env_get .env OPENOXIDE_PUBLIC_IP)" ]; then
        printf 'OPENOXIDE_PUBLIC_IP=%s\n' "$host" >> .env
        echo "Recorded OPENOXIDE_PUBLIC_IP=$host in $dir/.env."
    fi
    # Optional extra: a failure here must never stop the panel from starting.
    provision_local_host "$dir" || echo "warning: local Host SSH setup did not complete; add this machine manually under Servers." >&2
    [ -z "${OPENOXIDE_IMAGE:-}" ] || export OPENOXIDE_IMAGE

    local tunnel="${TUNNEL_PORT:-$(env_get .env TUNNEL_PORT)}"
    for p in "$port" "${tunnel:-7443}"; do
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
    verify_local_host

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

    $sudo systemctl stop openoxide || true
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
REVERB_SERVER_HOST=127.0.0.1
REVERB_SERVER_PORT=8080
OPENOXIDE_TUNNEL_LISTEN=0.0.0.0:7443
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
