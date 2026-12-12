#!/bin/sh
set -eu

mkdir -p storage/app storage/logs
touch storage/database.sqlite

# Restaged on every start so an upgraded image reaches an existing volume; server setup only
# publishes builds it has never seen, so this cannot downgrade hosts.
mkdir -p storage/app/agent
cp -r /opt/openoxide/agent/. storage/app/agent/

# A generated key is persisted on the volume so sessions survive restarts.
if [ -z "${APP_KEY:-}" ]; then
    key_file=storage/app-key
    [ -s "$key_file" ] || openoxide-laravel key:generate --show > "$key_file"
    APP_KEY=$(cat "$key_file")
    export APP_KEY
fi

# Publish to Reverb over loopback; REVERB_HOST is the public address and may not route from inside the VM.
export REVERB_INTERNAL_URL="${REVERB_INTERNAL_URL:-http://127.0.0.1:${REVERB_SERVER_PORT:-8080}}"

openoxide-laravel migrate --force

# Panel, queue worker, scheduler and Reverb share one process (one runtime, DB pool and allocator).
exec openoxide-laravel serve:all
