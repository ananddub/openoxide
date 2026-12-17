#!/usr/bin/env bash
# OpenOxide installer.
#   curl -sSL https://raw.githubusercontent.com/ananddub/openoxide/master/install.sh | bash                 # Docker Swarm (default)
#   curl -sSL https://raw.githubusercontent.com/ananddub/openoxide/master/install.sh | bash -s -- --docker  # plain Docker Compose
#   curl -sSL https://raw.githubusercontent.com/ananddub/openoxide/master/install.sh | bash -s -- --binary  # binary + systemd
#
# Modes:
#   (default)  Docker Swarm, same as --swarm. Installs Docker if missing (get.docker.com), initializes Swarm when this
#              host is not in one, creates the `openoxide-swarm` and `openoxide-internal` overlay networks and the
#              Docker secrets, and deploys the `openoxide-panel` stack: one panel service on a manager node,
#              with SQLite (WAL) on the `openoxide-storage` volume and stop-first updates. Also sets up the local "Host": installs sshd, creates an ed25519 key in <dir>/local-ssh,
#              trusts it for root (or for the sudo user when sshd refuses root) and wires OPENOXIDE_CURRENT_HOST*
#              into .env (skip with OPENOXIDE_LOCAL_HOST=0; pick the account with OPENOXIDE_CURRENT_HOST_USER).
#              OPENOXIDE_DOMAIN=panel.example.com routes the panel through Traefik.
#              Existing installs are never switched silently: without an explicit mode flag, a machine that already
#              runs the Compose install or the systemd binary install is upgraded in place in that same mode.
#   --swarm    Explicit form of the default.
#   --sqlite   Accepted for compatibility; Swarm installs always use SQLite.
#   --migrate-from-compose
#              Swarm only: move an existing Compose install to Swarm by copying its SQLite data into the Swarm
#              volume. Without it, an explicit --swarm next to a Compose install refuses to run.
#   --docker   Opt in to plain Docker Compose. Pulls the prebuilt dubeyanand/openoxide image (never builds from
#              source) into ~/openoxide and starts it with `docker compose up -d --no-build --wait`.
#   --binary   Opt in to the release tarball: verifies its sha256, installs to /opt/openoxide and runs it as the
#              `openoxide` systemd service (needs systemd, curl, tar; root or sudo). Sets up the local "Host" the
#              same way, with the key in <dir>/storage/app/local-ssh and the panel on 127.0.0.1.
#   OPENOXIDE_INSTALL_MODE=swarm|docker|binary also selects the mode.
# Options via environment: PORT (8000), TUNNEL_PORT (7443, docker), OPENOXIDE_HOST (address the panel is reached on),
#   OPENOXIDE_VERSION (latest), OPENOXIDE_DIR (/opt/openoxide for binary; ~/openoxide, or the running install, for
#   docker outside a checkout), OPENOXIDE_IMAGE. Set ones are saved in .env, so later re-runs keep them.
# With `curl ... | bash` put them after the pipe: `curl ... | PORT=9000 bash`.
# `a && b || c` is used on purpose throughout.
# shellcheck disable=SC2015
set -Eeuo pipefail
# shellcheck disable=SC2154  # rc is assigned inside the trap
trap 'rc=$?; echo "error: install.sh failed (exit $rc) at line $LINENO: $BASH_COMMAND" >&2' ERR

repo="ananddub/openoxide"
raw="https://raw.githubusercontent.com/${repo}/master"
mode="${OPENOXIDE_INSTALL_MODE:-}"
migrate_compose=0

for arg in "$@"; do
    case "$arg" in
        --docker) mode=docker ;;
        --binary) mode=binary ;;
        --swarm) mode=swarm ;;
        --sqlite) ;;
        --migrate-from-compose) migrate_compose=1 ;;
        -h|--help) sed -n '2,31p' "${BASH_SOURCE[0]:-$0}" 2>/dev/null || true; exit 0 ;;
        *) echo "unknown argument: $arg (use --swarm, --docker or --binary)" >&2; exit 2 ;;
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

# Swarm is the default, but an existing Compose or systemd install keeps its mode unless a mode was asked for.
detect_existing_install() {
    local d=()
    if command -v docker >/dev/null 2>&1; then
        if docker info >/dev/null 2>&1; then d=(docker)
        elif command -v sudo >/dev/null 2>&1 && sudo -n docker info >/dev/null 2>&1; then d=(sudo docker); fi
    fi
    if [ "${#d[@]}" -gt 0 ] && [ -n "$("${d[@]}" ps -aq --filter label=com.docker.compose.project=openoxide --filter label=com.docker.compose.service=panel 2>/dev/null | head -n1)" ]; then
        echo docker; return
    fi
    if command -v systemctl >/dev/null 2>&1 && systemctl list-unit-files openoxide.service 2>/dev/null | grep -q '^openoxide\.service'; then
        echo binary
    fi
}
if [ -z "$mode" ]; then
    mode="$(detect_existing_install)"
    if [ -n "$mode" ]; then
        echo "==> Found an existing $mode install; upgrading it in place (pass --swarm to switch; see --migrate-from-compose)."
    else
        mode=swarm
    fi
fi
case "$mode" in docker|binary|swarm) ;; *) die "unknown mode '$mode' (swarm, docker or binary)";; esac

# Address the panel is reached on (APP_URL, sslip.io domains, remote hosts dialing back).
# Prefer the public IP (cloud VMs behind 1:1 NAT only expose a private IP locally), then LAN IP, then localhost.
is_ip() { grep -Eq '^([0-9]{1,3}\.){3}[0-9]{1,3}$' <<<"$1"; }
is_ipv6() { case "$1" in *[!0-9a-fA-F:.]*) return 1 ;; *:*:*) return 0 ;; *) return 1 ;; esac; }
is_public_ipv4() {
    is_ip "$1" && ! grep -Eq '^(0\.|10\.|127\.|169\.254\.|172\.(1[6-9]|2[0-9]|3[01])\.|192\.168\.|100\.(6[4-9]|[7-9][0-9]|1[01][0-9]|12[0-7])\.|2(2[4-9]|[3-5][0-9])\.)' <<<"$1"
}
# IPv6 literals need brackets inside a URL.
url_of() { if is_ipv6 "$1"; then printf 'http://[%s]:%s' "$1" "$2"; else printf 'http://%s:%s' "$1" "$2"; fi; }

# First answer of the right family from the lookup services.
lookup_ip() {
    local flag="$1" check="$2" svc cand
    shift 2
    for svc in "$@"; do
        cand="$(curl "$flag" -fsS --max-time 3 "$svc" 2>/dev/null | tr -d '[:space:]' || true)"
        if "$check" "$cand"; then printf '%s' "$cand"; return 0; fi
    done
}

lan_ip="$(ip -4 route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' | head -n1 || true)"
host="${OPENOXIDE_HOST:-}"
host="${host#[}"; host="${host%]}"
case "$host" in */*|*" "*) die "OPENOXIDE_HOST is a bare IP or domain, without http:// or a path" ;; esac
! grep -Eq '^[^:]+:[0-9]+$' <<<"$host" || die "OPENOXIDE_HOST must not include a port; use PORT=..."
if [ -z "$host" ] && command -v curl >/dev/null 2>&1; then
    host="$(lookup_ip -4 is_ip https://api.ipify.org https://checkip.amazonaws.com https://ifconfig.me)"
    [ -n "$host" ] || host="$(lookup_ip -6 is_ipv6 https://api6.ipify.org https://icanhazip.com)"
fi
[ -n "$host" ] || host="$lan_ip"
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

# Sets KEY=VALUE, or removes KEY when no value is given. Rewrites in place to keep the file's owner and mode.
env_set() {
    local rest
    rest="$(grep -v "^$2=" "$1" || true)"
    { [ -z "$rest" ] || printf '%s\n' "$rest"; [ -z "${3:-}" ] || printf '%s=%s\n' "$2" "$3"; } > "$1"
}

# The directory of the Compose install already on this machine, whoever ran it.
installed_dir() {
    local id
    id="$("$@" ps -aq --filter label=com.docker.compose.project=openoxide --filter label=com.docker.compose.service=panel | head -n1)"
    [ -z "$id" ] || "$@" inspect --format '{{index .Config.Labels "com.docker.compose.project.working_dir"}}' "$id"
}

# An explicit PORT or OPENOXIDE_HOST on a re-run changes the saved address too; a custom APP_URL (domain, HTTPS)
# is left alone unless OPENOXIDE_HOST is given.
apply_address() {
    local file="$1" port="$2" url old
    [ -n "${PORT:-}${OPENOXIDE_HOST:-}" ] || return 0
    url="$(env_get "$file" APP_URL)"
    old="$(env_get "$file" PORT)"
    if [ -n "${OPENOXIDE_HOST:-}" ]; then
        env_set "$file" APP_URL "$(url_of "$host" "$port")"
        env_set "$file" REVERB_HOST "$host"
    elif [ "${url%":${old:-8000}"}" != "$url" ] && [ "${url#http://}" != "$url" ]; then
        env_set "$file" APP_URL "${url%:*}:${port}"
    fi
    env_set "$file" PORT "$port"
}

# Run privileged commands directly as root, through sudo otherwise.
as_root() {
    if [ "$(id -u)" -eq 0 ]; then "$@"
    else need sudo "run as root or install sudo"; sudo "$@"; fi
}

in_container() { [ -f /.dockerenv ] || [ -f /run/.containerenv ]; }

os_id() { sed -n 's/^ID=//p' /etc/os-release 2>/dev/null | tr -d "\"'"; }

# get.docker.com rejects several distros the panel otherwise supports.
install_engine() {
    local pm=dnf
    command -v dnf >/dev/null 2>&1 || pm=yum
    case "$(os_id)" in
        rocky|almalinux|ol)
            as_root "$pm" install -y dnf-plugins-core \
                && as_root "$pm" config-manager --add-repo https://download.docker.com/linux/centos/docker-ce.repo \
                && as_root "$pm" install -y docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin ;;
        amzn|opencloudos) as_root "$pm" install -y docker ;;
        alpine) as_root apk add --no-cache docker docker-cli-compose && { as_root rc-update add docker default || true; } ;;
        arch|archarm|manjaro) as_root pacman -S --noconfirm docker docker-compose ;;
        *) need curl "install curl"; echo "==> Downloading the Docker install script (get.docker.com)"; curl -fSL --progress-bar https://get.docker.com | as_root sh ;;
    esac
}

# Amazon Linux and OpenCloudOS package Docker without the Compose plugin.
install_compose_plugin() {
    case "$(os_id)" in amzn|opencloudos) ;; *) return 0 ;; esac
    ! "${docker_cmd[@]}" compose version >/dev/null 2>&1 || return 0
    need curl "install curl"
    local bin=/usr/local/lib/docker/cli-plugins/docker-compose
    echo "==> Downloading the docker compose plugin"
    as_root mkdir -p "${bin%/*}" \
        && as_root curl -fSL --progress-bar "https://github.com/docker/compose/releases/latest/download/docker-compose-linux-$(uname -m)" -o "$bin.new" \
        && as_root chmod 755 "$bin.new" && as_root mv "$bin.new" "$bin" \
        || die "could not install the docker compose plugin: https://docs.docker.com/compose/install/linux/"
}

ensure_docker() {
    [ "$(uname -s)" = Linux ] || command -v docker >/dev/null 2>&1 || die "install Docker Desktop first: https://docs.docker.com/get-docker/"
    if ! command -v docker >/dev/null 2>&1; then
        ! in_container || die "this is a container; run the installer on the host (VM or server) itself"
        echo "Docker not found, installing it..."
        install_engine || die "Docker installation failed: https://docs.docker.com/engine/install/"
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
    if command -v snap >/dev/null 2>&1 && snap list docker >/dev/null 2>&1; then
        echo "warning: Docker from snap is not supported for server setup; replace it with Docker Engine (snap remove docker)." >&2
    fi
    install_compose_plugin
    "${docker_cmd[@]}" compose version || die "the docker compose plugin is missing: https://docs.docker.com/compose/install/linux/"
    # Non-root users: join the docker group for future shells (this run keeps using sudo docker).
    if [ "$(id -u)" -ne 0 ] && [ "${docker_cmd[0]}" = sudo ] && getent group docker >/dev/null 2>&1 && [[ " $(id -nG) " != *" docker "* ]]; then
        as_root usermod -aG docker "${USER:-$(id -un)}" \
            && echo "Added ${USER:-$(id -un)} to the docker group (takes effect on next login)." || true
    fi
}

port_in_use() {
    # No `grep -q`: with pipefail its early exit can turn a match into a failed pipeline.
    if command -v ss >/dev/null 2>&1; then ss -tln 2>/dev/null | awk '{print $4}' | grep -E "[:.]$1\$" >/dev/null
    else return 1; fi
}

valid_port() {
    case "$2" in ""|*[!0-9]*|??????*) die "$1 must be a port number, not '$2'" ;; esac
    [ "$2" -ge 1 ] && [ "$2" -le 65535 ] || die "$1 must be between 1 and 65535, not $2"
}

# The file holding the panel's settings, and the address its SSH logins come from: a container on the docker
# bridge by default. Binary mode overrides both.
envfile=.env
ssh_client=172.17.0.2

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

# Values of one `sshd -T` setting, one per line.
sshd_values() { printf '%s\n' "$1" | awk -v key="$2" '$1 == key { for (i = 2; i <= NF; i++) print $i }'; }

# True when $1 matches one of the sshd patterns on stdin; `user@host` entries must also match the panel's address.
name_matches() {
    local pattern
    while read -r pattern; do
        [ -n "$pattern" ] || continue
        case "$pattern" in
            *@*)
                # shellcheck disable=SC2053  # sshd patterns are globs
                [[ $ssh_client == ${pattern#*@} ]] || continue
                pattern="${pattern%@*}" ;;
        esac
        # shellcheck disable=SC2053
        [[ $1 == $pattern ]] && return 0
    done
    return 1
}

# Whether sshd lets this user log in with a key from the panel (PermitRootLogin, Allow/Deny Users/Groups).
ssh_can_login() {
    local user="$1" sshd="$2" conf list group allowed=""
    getent passwd "$user" >/dev/null 2>&1 || return 1
    conf="$(as_root "$sshd" -T -C "user=$user,host=localhost,addr=$ssh_client" 2>/dev/null || true)"
    [ -n "$conf" ] || return 1
    if [ "$user" = root ]; then
        case "$(sshd_values "$conf" permitrootlogin)" in no|forced-commands-only) return 1 ;; esac
    fi
    ! name_matches "$user" <<<"$(sshd_values "$conf" denyusers)" || return 1
    list="$(sshd_values "$conf" allowusers)"
    [ -z "$list" ] || name_matches "$user" <<<"$list" || return 1
    list="$(sshd_values "$conf" allowgroups)"
    for group in $(id -nG "$user"); do
        ! name_matches "$group" <<<"$(sshd_values "$conf" denygroups)" || return 1
        ! name_matches "$group" <<<"$list" || allowed=1
    done
    [ -z "$list" ] || [ -n "$allowed" ]
}

# The account the panel logs in as: the saved one while it still works, else root, else the sudo user.
detect_ssh_user() {
    local user
    for user in "${OPENOXIDE_CURRENT_HOST_USER:-$(env_get "$envfile" OPENOXIDE_CURRENT_HOST_USER)}" root "${SUDO_USER:-}" "$(id -un)"; do
        if [ -n "$user" ] && ssh_can_login "$user" "$1"; then printf '%s\n' "$user"; return 0; fi
        # An explicitly requested user is never swapped for another one.
        [ -z "${OPENOXIDE_CURRENT_HOST_USER:-}" ] || return 1
    done
    return 1
}

authorize_key() {
    local user="$1" pub="$2" home group authorized
    home="$(getent passwd "$user" | cut -d: -f6)"
    [ -n "$home" ] && [ -d "$home" ] || return 1
    group="$(id -gn "$user")"
    authorized="$home/.ssh/authorized_keys"
    as_root install -d -m 700 -o "$user" -g "$group" "$home/.ssh" && as_root touch "$authorized" || return 1
    if ! as_root grep -qF "$(printf '%s' "$pub" | awk '{print $2}')" "$authorized"; then
        # Never glue the key onto an unterminated last line.
        [ -z "$(as_root tail -c1 "$authorized")" ] || printf '\n' | as_root tee -a "$authorized" >/dev/null
        printf '%s openoxide-local\n' "$pub" | as_root tee -a "$authorized" >/dev/null || return 1
    fi
    as_root chown "$user:$group" "$authorized" && as_root chmod 600 "$authorized" || return 1
    ! command -v restorecon >/dev/null 2>&1 || as_root restorecon -R "$home/.ssh" || true
}

# Terminals and the Docker socket forward run as the SSH user itself, without sudo.
join_docker_group() {
    local user="$1"
    [ "$user" != root ] && getent group docker >/dev/null 2>&1 || return 0
    case " $(id -nG "$user") " in *" docker "*) return 0 ;; esac
    if command -v usermod >/dev/null 2>&1; then as_root usermod -aG docker "$user"
    else as_root addgroup "$user" docker; fi
}

# The address a Swarm task reaches this machine on: the docker_gwbridge gateway, else docker0's.
swarm_host_gateway() {
    local net ip
    for net in docker_gwbridge bridge; do
        ip="$("${docker_cmd[@]}" network inspect "$net" --format '{{range .IPAM.Config}}{{.Gateway}} {{end}}' 2>/dev/null | awk '{print $1}')" || true
        [ -z "$ip" ] || { printf '%s\n' "$ip"; return 0; }
    done
    printf '172.17.0.1\n'
}

# Lets the panel manage this machine as the local "Host" over SSH: from its container via host.docker.internal, or
# directly over loopback in binary mode. Idempotent: reuses the key, never duplicates the authorized_keys entry,
# only fills in missing settings. Skip with OPENOXIDE_LOCAL_HOST=0.
provision_local_host() {
    local keydir="$1" address=host.docker.internal key_path=/run/openoxide/local-ssh/id_ed25519
    [ "$mode" != binary ] || { address=127.0.0.1; key_path="$keydir/id_ed25519"; }
    # Swarm's stack deploy ignores extra_hosts, so containers reach sshd through the docker_gwbridge gateway instead.
    [ "$mode" != swarm ] || address="$(swarm_host_gateway)"
    [ "${OPENOXIDE_LOCAL_HOST:-1}" != 0 ] || return 0
    [ "$(uname -s)" = Linux ] || { echo "Skipping local Host SSH setup (Linux only); add this machine under Servers."; return 0; }
    if in_container && [ "${OPENOXIDE_LOCAL_HOST:-}" != 1 ]; then
        echo "Skipping local Host SSH setup inside a container (force with OPENOXIDE_LOCAL_HOST=1)."
        return 0
    fi
    # as_root would exit the whole install, and this step is optional.
    if [ "$(id -u)" -ne 0 ] && ! { command -v sudo >/dev/null 2>&1 && { sudo -n true 2>/dev/null || sudo -v; }; }; then
        echo "warning: no root or sudo access; skipping local Host SSH setup." >&2
        return 0
    fi

    install_ssh_server || { echo "warning: could not install openssh-server; add the local Host manually under Servers." >&2; return 0; }
    command -v ssh-keygen >/dev/null 2>&1 || { echo "warning: ssh-keygen missing; skipping local Host SSH setup." >&2; return 0; }
    local sshd; sshd="$(sshd_bin)" || true
    [ -n "$sshd" ] || { echo "warning: sshd not found; skipping local Host SSH setup." >&2; return 0; }

    as_root mkdir -p /run/sshd
    if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
        as_root systemctl enable --now ssh || as_root systemctl enable --now sshd || true
    else
        as_root service ssh start || as_root service sshd start || true
    fi
    # Read sshd -T fully before filtering: `| awk '...; exit'` makes sshd die of SIGPIPE, which pipefail turns into a silent exit.
    local sshd_conf; sshd_conf="$(as_root "$sshd" -T || true)"

    local user
    user="$(detect_ssh_user "$sshd")" || {
        echo "warning: sshd accepts neither root nor your user (PermitRootLogin, AllowUsers); re-run with sudo from a sudo account or set OPENOXIDE_CURRENT_HOST_USER." >&2
        return 0
    }

    # Keypair owned by root; Docker mode mounts it read-only into the container.
    as_root mkdir -p "$keydir"
    as_root chmod 700 "$keydir"
    as_root test -s "$keydir/id_ed25519" || {
        as_root rm -f "$keydir/id_ed25519" "$keydir/id_ed25519.pub"
        as_root ssh-keygen -t ed25519 -N '' -C openoxide-local -f "$keydir/id_ed25519"
    } || { echo "warning: could not create the local Host SSH key." >&2; return 0; }
    as_root chmod 600 "$keydir/id_ed25519"

    local pub
    pub="$(as_root ssh-keygen -y -f "$keydir/id_ed25519")" \
        || { echo "warning: could not read the local Host SSH key." >&2; return 0; }
    authorize_key "$user" "$pub" || { echo "warning: could not authorize the panel's SSH key for $user." >&2; return 0; }
    join_docker_group "$user" || echo "warning: could not add $user to the docker group." >&2

    # Containers reach sshd through the docker bridge; ufw drops that unless allowed (loopback always passes).
    local ssh_port
    ssh_port="$(printf '%s\n' "$sshd_conf" | awk '$1 == "port" { print $2; exit }')"; ssh_port="${ssh_port:-22}"
    if [ "$mode" != binary ] && command -v ufw >/dev/null 2>&1 && as_root ufw status | grep '^Status: active' >/dev/null; then
        as_root ufw allow from 172.16.0.0/12 to any port "$ssh_port" proto tcp comment openoxide-local || true
    fi

    # Values the operator set win; blank ones (copied from .env.example) are filled in.
    set_env() { [ -n "$(env_get "$envfile" "$1")" ] || env_set "$envfile" "$1" "$2"; }
    # A host.docker.internal left by an earlier Compose-style setup does not resolve inside Swarm.
    [ "$mode" != swarm ] || [ "$(env_get "$envfile" OPENOXIDE_CURRENT_HOST)" != host.docker.internal ] \
        || env_set "$envfile" OPENOXIDE_CURRENT_HOST "$address"
    set_env OPENOXIDE_CURRENT_HOST "$address"
    set_env OPENOXIDE_CURRENT_HOST_PORT "$ssh_port"
    set_env OPENOXIDE_CURRENT_HOST_USER "$user"
    set_env OPENOXIDE_CURRENT_HOST_OWNER_ID 1
    set_env OPENOXIDE_CURRENT_HOST_KEY "$key_path"
    [ "$mode" = binary ] || set_env OPENOXIDE_LOCAL_SSH_DIR "$keydir"
    # sshd may have moved to another port, or stopped accepting the saved user, since the last run.
    if [ "$(env_get "$envfile" OPENOXIDE_CURRENT_HOST)" = "$address" ]; then
        env_set "$envfile" OPENOXIDE_CURRENT_HOST_PORT "$ssh_port"
        env_set "$envfile" OPENOXIDE_CURRENT_HOST_USER "$user"
    fi
    echo "Local Host SSH ready (key login as $user on port $ssh_port)."
}

local_host_configured() {
    [ "${OPENOXIDE_LOCAL_HOST:-1}" != 0 ] && [ -n "$(env_get "$envfile" OPENOXIDE_CURRENT_HOST)" ]
}

# Runs the installed binary the way the service does: from its directory, with .env loaded.
run_panel() {
    # shellcheck disable=SC2016  # $1 and $@ expand in the inner shell
    as_root bash -c 'cd "$1" && shift && set -a && . ./.env && set +a && exec ./openoxide-laravel "$@"' _ "$@"
}

verify_local_host() {
    local_host_configured || return 0
    local address port user from="the panel" check=(true) ssh key
    address="$(env_get "$envfile" OPENOXIDE_CURRENT_HOST)"
    port="$(env_get "$envfile" OPENOXIDE_CURRENT_HOST_PORT)"
    user="$(env_get "$envfile" OPENOXIDE_CURRENT_HOST_USER)"; user="${user:-root}"
    [ "$user" = root ] || check=(sudo -n true)
    if [ "$mode" = binary ]; then
        ssh=(as_root ssh)
        key="$(env_get "$envfile" OPENOXIDE_CURRENT_HOST_KEY)"
    else
        ssh=("${docker_cmd[@]}" compose -f compose.yml exec -T panel ssh)
        key=/run/openoxide/local-ssh/id_ed25519
        from="the panel container"
    fi
    if "${ssh[@]}" -i "$key" -o IdentitiesOnly=yes \
        -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=5 -o LogLevel=ERROR \
        -p "${port:-22}" "$user@$address" "${check[@]}" </dev/null; then
        echo "Local Host reachable from $from as $user."
    elif [ "$user" = root ]; then
        echo "warning: $from could not SSH to the host (port ${port:-22}); check sshd and the firewall." >&2
    else
        echo "warning: $from could not SSH to the host and run sudo as $user (port ${port:-22})." >&2
        echo "         The panel needs passwordless sudo: echo '$user ALL=(ALL) NOPASSWD:ALL' | sudo tee /etc/sudoers.d/openoxide" >&2
    fi
}

# Sets the local Host up (Docker, agent, Traefik) and waits for it, so it is already online when the first account
# registers. On re-runs this retries a local host agent that never connected. Takes the command that runs `host:local`.
setup_local_agent() {
    local_host_configured || return 0
    "$@" host:local </dev/null \
        || echo "warning: the local Host setup did not complete; after registering, open Servers and run Setup Server." >&2
}

# Public addresses are often blocked by a cloud firewall, or unreachable from the LAN behind NAT.
access_notes() {
    if [ -n "$lan_ip" ] && [ "$lan_ip" != "$host" ]; then
        printf 'On the same network: %s\n' "$(url_of "$lan_ip" "$1")"
    fi
    printf 'Not loading? Open TCP %s in the firewall / cloud security group (also %s for remote hosts, 80 and 443 for app domains).' "$1" "$2"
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
        # A second install directory would replace the running one's settings (same Compose project).
        dir="${OPENOXIDE_DIR:-$(installed_dir "${d[@]}")}"
        dir="${dir:-$HOME/openoxide}"
        mkdir -p "$dir" 2>/dev/null && [ -w "$dir" ] \
            || die "cannot write to $dir (OpenOxide was installed there by another user; re-run as that user or with sudo)"
        # A source checkout's compose.yml is the operator's; never overwrite it.
        if [ ! -f "$dir/Dockerfile" ]; then
            echo "==> Downloading compose.yml"
            curl -fSL --progress-bar "$raw/compose.yml" -o "$dir/compose.yml.new"
            mv "$dir/compose.yml.new" "$dir/compose.yml"
        fi
    fi
    cd "$dir"
    dir="$PWD"
    [ ! -f .env ] || [ -w .env ] || die "cannot write to $dir/.env; re-run as its owner or with sudo"

    # The dashboard updater pins the image it installed; re-running the installer means "upgrade".
    [ -n "${OPENOXIDE_IMAGE:-}" ] || [ -z "${OPENOXIDE_VERSION:-}" ] || OPENOXIDE_IMAGE="dubeyanand/openoxide:${OPENOXIDE_VERSION}"
    case "$(env_get .env OPENOXIDE_IMAGE)" in
        openoxide-managed:*) env_set .env OPENOXIDE_IMAGE ;;
    esac

    # The dashboard updater pins the image it installed; re-running the installer means "upgrade".
    [ ! -f .env ] || [ -n "${OPENOXIDE_IMAGE:-}" ] || sed -i '/^OPENOXIDE_IMAGE=openoxide-managed:/d' .env

    local port="${PORT:-$(env_get .env PORT)}"
    port="${port:-8000}"
    local tunnel="${TUNNEL_PORT:-$(env_get .env TUNNEL_PORT)}"
    tunnel="${tunnel:-7443}"
    valid_port PORT "$port"
    valid_port TUNNEL_PORT "$tunnel"
    [ "$port" != "$tunnel" ] || die "PORT and TUNNEL_PORT are both $port"
    # Checked before anything is saved; a port our own panel already publishes is fine.
    local p
    for p in "$port" "$tunnel"; do
        if port_in_use "$p" && [ -z "$("${d[@]}" ps -q --filter label=com.docker.compose.project=openoxide --filter "publish=$p")" ]; then
            die "port $p is already in use; free it or set PORT=... (web) / TUNNEL_PORT=... (host tunnel)"
        fi
    done
    # The local Host's server setup runs Traefik (80, 443) and the host agent (50051) here.
    if [ "${OPENOXIDE_LOCAL_HOST:-1}" != 0 ]; then
        for p in "$port" "$tunnel"; do
            case "$p" in 80|443|50051) echo "warning: port $p is needed by the local Host (Traefik / agent); choose another one." >&2 ;; esac
        done
        if [ -z "$("${d[@]}" ps -q --filter name=openoxide-traefik)" ]; then
            for p in 80 443; do
                ! port_in_use "$p" \
                    || echo "warning: port $p is taken (nginx, apache, another proxy?); Traefik cannot start until it is free." >&2
            done
        fi
    fi

    if [ ! -f .env ]; then
        # APP_KEY stays empty on purpose: the container generates one and keeps it on its volume.
        (umask 077; cat > .env <<ENV
PORT=${port}
APP_URL=$(url_of "$host" "$port")
REVERB_HOST=${host}
REVERB_APP_KEY=$(random 8)
REVERB_APP_SECRET=$(random 16)
ENV
        )
        echo "Created $dir/.env (APP_URL=$(url_of "$host" "$port"))."
    else
        apply_address .env "$port"
    fi
    [ -z "${TUNNEL_PORT:-}" ] || env_set .env TUNNEL_PORT "$TUNNEL_PORT"
    if [ -n "${OPENOXIDE_IMAGE:-}" ]; then
        env_set .env OPENOXIDE_IMAGE "$OPENOXIDE_IMAGE"
        export OPENOXIDE_IMAGE
    fi
    # The panel needs the real public IPv4 for sslip.io domains even when APP_URL is a custom domain.
    if is_public_ipv4 "$host" && { [ -n "${OPENOXIDE_HOST:-}" ] || [ -z "$(env_get .env OPENOXIDE_PUBLIC_IP)" ]; }; then
        env_set .env OPENOXIDE_PUBLIC_IP "$host"
        echo "Recorded OPENOXIDE_PUBLIC_IP=$host in $dir/.env."
    fi
    # Optional extra: a failure here must never stop the panel from starting.
    provision_local_host "$dir/local-ssh" || echo "warning: local Host SSH setup did not complete; add this machine manually under Servers." >&2

    local image
    image="${OPENOXIDE_IMAGE:-$(env_get .env OPENOXIDE_IMAGE)}"
    image="${image:-dubeyanand/openoxide:latest}"
    if ! "${d[@]}" compose -f compose.yml pull panel; then
        # A locally available image (OPENOXIDE_IMAGE, or loaded earlier) is enough.
        "${d[@]}" image inspect "$image" >/dev/null 2>&1 \
            || die "could not pull $image: it may not be published or public yet (try --binary, or set OPENOXIDE_IMAGE)"
    fi
    local arch
    arch="$("${d[@]}" image inspect --format '{{.Architecture}}' "$image" 2>/dev/null || true)"
    case "$(uname -m):$arch" in
        aarch64:amd64|arm64:amd64) echo "warning: $image is built for x86_64 only and may not start on this ARM machine (set OPENOXIDE_IMAGE to an arm64 build)." >&2 ;;
    esac
    if ! "${d[@]}" compose -f compose.yml up -d --no-build --wait; then
        "${d[@]}" compose -f compose.yml logs --tail 40 panel >&2 || true
        die "the panel did not start or become healthy (see the logs above), then re-run this installer"
    fi
    verify_local_host
    setup_local_agent "${d[@]}" compose -f compose.yml exec -T panel openoxide-entrypoint

    local url
    url="$(env_get .env APP_URL)"
    cat <<MSG

OpenOxide is running: ${url:-http://localhost:${port}}
Open it and register the first account.
$(access_notes "$port" "$tunnel")

  logs:    docker compose -f $dir/compose.yml logs -f
  stop:    docker compose -f $dir/compose.yml stop
  remove:  docker compose -f $dir/compose.yml down        (add -v to delete all data)
  update:  re-run this installer
MSG
}

# Creates the Docker secret `$1` from stdin unless it exists; an existing secret is never replaced.
ensure_secret() {
    local name="$1"
    "${docker_cmd[@]}" secret inspect "$name" >/dev/null 2>&1 \
        || "${docker_cmd[@]}" secret create "$name" - >/dev/null
}

# Creates the overlay network `$1` (extra docker flags after it), or checks that an existing one is a Swarm overlay.
ensure_overlay() {
    local name="$1" found
    shift
    if found="$("${docker_cmd[@]}" network inspect --format '{{.Driver}}/{{.Scope}}' "$name" 2>/dev/null)"; then
        [ "$found" = overlay/swarm ] || die "network $name already exists as $found, not a Swarm overlay; remove or rename it"
    else
        "${docker_cmd[@]}" network create --driver overlay "$@" "$name" >/dev/null
    fi
}

install_swarm() {
    docker_cmd=(docker)
    ensure_docker
    local d=("${docker_cmd[@]}")
    need curl "install curl"

    local compose_panel
    compose_panel="$("${d[@]}" ps -aq --filter label=com.docker.compose.project=openoxide --filter label=com.docker.compose.service=panel | head -n1)"
    if [ -n "$compose_panel" ] && [ "$migrate_compose" != 1 ]; then
        die "a Compose-based OpenOxide is installed on this machine; re-run with --migrate-from-compose to move it to Swarm, or remove it first"
    fi

    local dir="${OPENOXIDE_DIR:-$HOME/openoxide}"
    mkdir -p "$dir/local-ssh" 2>/dev/null && [ -w "$dir" ] || die "cannot write to $dir"
    cd "$dir"
    dir="$PWD"
    [ ! -f .env ] || [ -w .env ] || die "cannot write to $dir/.env; re-run as its owner or with sudo"

    local port="${PORT:-$(env_get .env PORT)}" tunnel="${TUNNEL_PORT:-$(env_get .env TUNNEL_PORT)}"
    port="${port:-8000}"; tunnel="${tunnel:-7443}"
    valid_port PORT "$port"
    valid_port TUNNEL_PORT "$tunnel"
    [ "$port" != "$tunnel" ] || die "PORT and TUNNEL_PORT are both $port"

    if [ "$("${d[@]}" info --format '{{.Swarm.LocalNodeState}}')" != active ]; then
        echo "==> Initializing Docker Swarm"
        local advertise=()
        is_ip "$host" && advertise=(--advertise-addr "$host")
        "${d[@]}" swarm init ${advertise[@]+"${advertise[@]}"} >/dev/null
    fi
    [ "$("${d[@]}" info --format '{{.Swarm.ControlAvailable}}')" = true ] \
        || die "this node is a Swarm worker; run the installer on a manager"

    echo "==> Creating the overlay networks (the legacy openoxide bridge is left alone)"
    ensure_overlay openoxide-swarm --attachable
    ensure_overlay openoxide-internal --opt encrypted

    local image="${OPENOXIDE_IMAGE:-dubeyanand/openoxide:${OPENOXIDE_VERSION:-latest}}"
    "${d[@]}" pull "$image" >/dev/null || "${d[@]}" image inspect "$image" >/dev/null 2>&1 \
        || die "could not pull $image"

    echo "==> Creating the Docker secrets"
    ensure_secret openoxide_reverb_secret < <(random 16)
    if ! "${d[@]}" secret inspect openoxide_app_key >/dev/null 2>&1; then
        "${d[@]}" run --rm "$image" key:generate --show | tr -d '\n' | "${d[@]}" secret create openoxide_app_key - >/dev/null
    fi

    if [ ! -f .env ]; then
        (umask 077; cat > .env <<ENV
PORT=${port}
TUNNEL_PORT=${tunnel}
APP_URL=$(url_of "$host" "$port")
REVERB_HOST=${host}
REVERB_APP_KEY=$(random 8)
ENV
        )
    else
        apply_address .env "$port"
    fi
    is_public_ipv4 "$host" && [ -z "$(env_get .env OPENOXIDE_PUBLIC_IP)" ] && env_set .env OPENOXIDE_PUBLIC_IP "$host"

    provision_local_host "$dir/local-ssh" || echo "warning: local Host SSH setup did not complete; add this machine manually under Servers." >&2

    if [ -n "$compose_panel" ]; then
        echo "==> Copying the Compose install's SQLite storage into the Swarm volume"
        local source_volume
        source_volume="$("${d[@]}" inspect --format '{{range .Mounts}}{{if eq .Destination "/app/storage"}}{{.Name}}{{end}}{{end}}' "$compose_panel")"
        [ -n "$source_volume" ] || die "the Compose panel has no storage volume"
        "${d[@]}" stop "$compose_panel" >/dev/null
        "${d[@]}" volume create openoxide-storage >/dev/null
        "${d[@]}" run --rm -v "$source_volume":/from:ro -v openoxide-storage:/to "$image" sh -c 'cp -a /from/. /to/'
    fi

    local flags=(--image "$image")
    [ -z "${OPENOXIDE_DOMAIN:-}" ] || flags+=(--domain "$OPENOXIDE_DOMAIN" --https)
    "${d[@]}" run --rm "$image" swarm:stack "${flags[@]}" > swarm-stack.yml.new
    mv swarm-stack.yml.new swarm-stack.yml

    echo "==> Deploying the openoxide-panel stack"
    # `sudo docker` resets the environment, so hand the .env values over as env arguments instead of sourcing them.
    local env_args=() line key value
    while IFS= read -r line || [ -n "$line" ]; do
        case "$line" in [A-Za-z_]*=*) ;; *) continue ;; esac
        key="${line%%=*}"; value="${line#*=}"
        case "$key" in *[!A-Za-z0-9_]*) continue ;; esac
        case "$value" in
            \"*\") value="${value#\"}"; value="${value%\"}" ;;
            \'*\') value="${value#\'}"; value="${value%\'}" ;;
        esac
        env_args+=("$key=$value")
    done < .env
    local deploy=("${d[@]}")
    if [ "${d[0]}" = sudo ]; then deploy=(sudo env "${env_args[@]}" "${d[@]:1}"); else deploy=(env "${env_args[@]}" "${d[@]}"); fi
    "${deploy[@]}" stack deploy -c swarm-stack.yml --with-registry-auth openoxide-panel
    wait_http "$(url_of 127.0.0.1 "$port")/up" \
        || { "${d[@]}" service logs --tail 40 openoxide-panel_panel >&2 || true; die "the panel did not become healthy (see the logs above)"; }

    # The stack runs on this manager, so its task container is local; `host:local` moves the saved Host to the configured address.
    local panel_task
    panel_task="$("${d[@]}" ps -q --filter name=openoxide-panel_panel | head -n1)"
    [ -z "$panel_task" ] || setup_local_agent "${d[@]}" exec "$panel_task" openoxide-entrypoint

    cat <<MSG

OpenOxide is running on Swarm: $(env_get .env APP_URL)
Open it and register the first account, then add this machine under Servers.

  status:  docker stack ps openoxide-panel
  logs:    docker service logs -f openoxide-panel_panel
  remove:  docker stack rm openoxide-panel        (volumes and secrets are kept)
  update:  Settings > Updates, or re-run this installer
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
    case "$dir" in /*) ;; *) die "OPENOXIDE_DIR must be an absolute path" ;; esac
    [ -z "${PORT:-}" ] || valid_port PORT "$PORT"
    local base
    if [ -n "$version" ]; then base="https://github.com/${repo}/releases/download/${version}"
    else base="https://github.com/${repo}/releases/latest/download"; fi

    local tmp; tmp="$(mktemp -d)"
    # shellcheck disable=SC2064  # expand now: tmp is local and gone by the time the trap runs
    trap "rm -rf '$tmp'" EXIT
    echo "Downloading ${name} (${version:-latest})..."
    curl -fSL --progress-bar "$base/${name}.tar.gz" -o "$tmp/${name}.tar.gz" || die "download failed (no such release for ${version:-latest}?); try --docker"
    echo "==> Verifying checksum"; curl -fsSL "$base/${name}.tar.gz.sha256" -o "$tmp/${name}.tar.gz.sha256" || die "checksum download failed"
    (cd "$tmp" && sha256sum -c "${name}.tar.gz.sha256") || die "sha256 verification failed"
    tar -C "$tmp" -xzf "$tmp/${name}.tar.gz"
    local pkg="$tmp/$name"
    [ -x "$pkg/openoxide-laravel" ] || die "release tarball has no openoxide-laravel binary"

    # .env is root's: read and edit a private copy, then write it back.
    envfile="$tmp/env"
    ssh_client=127.0.0.1
    : > "$envfile"
    ! $sudo test -f "$dir/.env" || $sudo cat "$dir/.env" > "$envfile"

    local port="${PORT:-$(env_get "$envfile" PORT)}"
    port="${port:-8000}"
    local listen
    listen="$(env_get "$envfile" OPENOXIDE_TUNNEL_LISTEN)"
    local existing=1
    $sudo test -f "$dir/.env" || { existing=0; listen=0.0.0.0:7443; }

    $sudo systemctl stop openoxide 2>/dev/null || true
    # With our service stopped, any listener left belongs to something else.
    local p
    for p in "$port" "${listen##*:}"; do
        if [ -n "$p" ] && port_in_use "$p"; then
            $sudo systemctl start openoxide 2>/dev/null || true
            die "port $p is already in use (a Docker install, or another service); free it or set PORT=..."
        fi
    done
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

    if [ "$existing" = 0 ]; then
        local key
        key="$("$pkg/openoxide-laravel" key:generate --show)"
        $sudo install -m 600 /dev/null "$dir/.env"
        $sudo tee "$dir/.env" >/dev/null <<ENV
APP_NAME=OpenOxide
APP_ENV=production
APP_DEBUG=false
APP_KEY=${key}
APP_URL=$(url_of "$host" "$port")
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
        echo "Created $dir/.env (APP_URL=$(url_of "$host" "$port"))."
    fi
    $sudo cat "$dir/.env" > "$envfile"
    if [ "$existing" = 1 ] && [ -n "${PORT:-}${OPENOXIDE_HOST:-}" ]; then
        apply_address "$envfile" "$port"
        env_set "$envfile" SERVER_PORT "$port"
    fi
    if is_public_ipv4 "$host" && { [ -n "${OPENOXIDE_HOST:-}" ] || [ -z "$(env_get "$envfile" OPENOXIDE_PUBLIC_IP)" ]; }; then
        env_set "$envfile" OPENOXIDE_PUBLIC_IP "$host"
        echo "Recorded OPENOXIDE_PUBLIC_IP=$host in $dir/.env."
    fi
    provision_local_host "$dir/storage/app/local-ssh" || echo "warning: local Host SSH setup did not complete; add this machine manually under Servers." >&2
    $sudo tee "$dir/.env" < "$envfile" >/dev/null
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
    run_panel "$dir" migrate --force || die "migrate failed"
    $sudo systemctl daemon-reload
    $sudo systemctl enable --now openoxide

    local url
    url="$(env_get "$envfile" APP_URL)"
    echo "Waiting for the panel..."
    wait_http "http://127.0.0.1:${port}/up" || die "the panel did not become healthy; see: journalctl -u openoxide -n 50"
    verify_local_host
    setup_local_agent run_panel "$dir"
    cat <<MSG

OpenOxide is running: ${url:-$(url_of "$host" "$port")}
Open it and register the first account.
$(access_notes "$port" "${listen##*:}")

  status:  systemctl status openoxide
  logs:    journalctl -u openoxide -f
  stop:    sudo systemctl stop openoxide
  update:  re-run this installer (keeps $dir/.env and $dir/storage)
MSG
}

case "$mode" in
    docker) install_docker ;;
    swarm) install_swarm ;;
    binary) install_binary ;;
esac
