#!/bin/sh
# Lets the OpenOxide panel manage this machine over SSH as root. Safe to re-run.
#   sudo ./scripts/provision-local-ssh.sh [key-dir]
set -eu
umask 077

if [ "$(id -u)" != 0 ]; then
    echo "Run with sudo: sudo $0" >&2
    exit 1
fi

repo=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
key_dir=${1:-"$repo/deploy/.local-ssh"}
key="$key_dir/id_ed25519"
panel_env="$key_dir/panel.env"
root_home=$(getent passwd root | cut -d: -f6)
owner=$(stat -c %u:%g "$repo")

# The panel can write to the checkout, so never follow its links as root.
for path in "$key_dir" "$key" "$key.pub" "$panel_env"; do
    if [ -L "$path" ]; then
        echo "Refusing to use symlink $path" >&2
        exit 1
    fi
done

dropin=/etc/ssh/sshd_config.d/99-openoxide-local.conf
wanted='PermitRootLogin prohibit-password'
systemctl enable --now sshd
if [ "$(cat "$dropin" 2>/dev/null || true)" != "$wanted" ]; then
    printf '%s\n' "$wanted" > "$dropin"
    chmod 600 "$dropin"
    if ! sshd -t; then
        rm -f "$dropin"
        exit 1
    fi
    systemctl reload sshd
fi
# sshd keeps the first value it reads, so an earlier file can win over ours.
case $(sshd -T | awk '$1 == "permitrootlogin" { print $2 }') in
    no | forced-commands-only)
        echo "Another sshd config file still blocks root key login; check: grep -ri permitrootlogin /etc/ssh" >&2
        exit 1
        ;;
esac

mkdir -p -- "$key_dir"
if [ ! -s "$key" ]; then
    rm -f -- "$key" "$key.pub"
    ssh-keygen -q -t ed25519 -N '' -C openoxide-local -f "$key"
fi
public_key=$(ssh-keygen -y -f "$key")
chmod 700 "$key_dir"
chmod 600 "$key"
chown -h "$owner" "$key_dir" "$key"
if [ -e "$key.pub" ]; then
    chown -h "$owner" "$key.pub"
fi

authorized="$root_home/.ssh/authorized_keys"
mkdir -p "$root_home/.ssh"
chmod 700 "$root_home/.ssh"
touch "$authorized"
blob=$(printf '%s\n' "$public_key" | awk '{ print $2 }')
# Replaces any earlier entry for this key, including restricted ones.
updated=$(awk -v blob="$blob" 'index($0, blob) == 0' "$authorized")
printf '%s\n' "${updated:+$updated
}$public_key" > "$authorized"
chmod 600 "$authorized"
if command -v restorecon >/dev/null; then
    restorecon -R "$root_home/.ssh"
fi
echo "root SSH access is ready for $key"

# A custom key directory is for native installs, which have no dev container.
[ -z "${1:-}" ] || exit 0

compose() {
    docker compose --env-file /dev/null -f "$repo/compose.dev.yml" "$@"
}
compose up -d --wait --wait-timeout 900

owner_id=${OPENOXIDE_CURRENT_HOST_OWNER_ID:-}
if [ -z "$owner_id" ]; then
    owner_id=$(compose exec -T --user openoxide panel node --no-warnings -e '
        const { DatabaseSync } = require("node:sqlite");
        const db = new DatabaseSync("/app/storage/database.sqlite", { readOnly: true });
        const users = db.prepare("select id from users").all();
        if (users.length === 1) console.log(users[0].id);
    ')
fi
case $owner_id in
    '' | *[!0-9]*)
        echo "Register exactly one panel account and re-run, or pick one:" >&2
        echo "  sudo OPENOXIDE_CURRENT_HOST_OWNER_ID=<user id> $0" >&2
        exit 1
        ;;
esac

printf 'OPENOXIDE_CURRENT_HOST_OWNER_ID=%s\n' "$owner_id" > "$panel_env"
chown -h "$owner" "$panel_env"
compose up -d --wait --wait-timeout 900

echo "Done. Reload http://127.0.0.1:18000/servers, then use Test, Setup Server and Terminal."
