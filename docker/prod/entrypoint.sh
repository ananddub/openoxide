#!/bin/bash
set -eu

mkdir -p storage/app storage/logs
touch storage/database.sqlite

# Stage the bundled host agent so server setup finds something to publish.
[ -d storage/app/agent ] || cp -r /opt/openoxide/agent storage/app/agent

# A generated key is persisted on the volume so sessions survive restarts.
if [ -z "${APP_KEY:-}" ]; then
    key_file=storage/app-key
    [ -s "$key_file" ] || openoxide-laravel key:generate --show > "$key_file"
    APP_KEY=$(cat "$key_file")
    export APP_KEY
fi

openoxide-laravel migrate --force

openoxide-laravel serve &
openoxide-laravel queue:work &
openoxide-laravel schedule:work &
if [ "${BROADCAST_CONNECTION:-}" = reverb ]; then
    openoxide-laravel reverb:start &
fi

# One process dying takes the container down so the restart policy recovers all of them.
trap 'kill $(jobs -p) 2>/dev/null; exit 0' TERM INT
wait -n
kill $(jobs -p) 2>/dev/null || true
exit 1
