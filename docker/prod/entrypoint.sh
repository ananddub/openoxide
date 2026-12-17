#!/bin/sh
set -eu

# The dashboard updater runs Compose, whose interpolation would prefer a variable exported here over `.env`.
[ "${1:-}" != update:run ] || exec openoxide-laravel "$@"

# Return freed memory to the OS promptly instead of holding it in mimalloc's arenas.
export MIMALLOC_PURGE_DELAY="${MIMALLOC_PURGE_DELAY:-0}"
export MIMALLOC_ARENA_EAGER_COMMIT="${MIMALLOC_ARENA_EAGER_COMMIT:-0}"

mkdir -p storage/app storage/logs
touch storage/database.sqlite

# Docker secrets arrive as files (`NAME_FILE`); read them into the variables the panel expects.
for name in APP_KEY REVERB_APP_SECRET; do
    eval "file=\${${name}_FILE:-}"
    if [ -n "$file" ] && [ -r "$file" ]; then
        eval "${name}=\$(cat \"\$file\")"
        export "$name"
    fi
done
if [ -n "${DB_PASSWORD_FILE:-}" ] && [ -r "$DB_PASSWORD_FILE" ]; then
    DATABASE_URL="postgres://${DB_USERNAME:-openoxide}:$(cat "$DB_PASSWORD_FILE")@${DB_HOST:-postgres}:5432/${DB_DATABASE:-openoxide}"
    export DATABASE_URL
fi

# A generated key is persisted on the volume so sessions survive restarts.
if [ -z "${APP_KEY:-}" ]; then
    key_file=storage/app-key
    [ -s "$key_file" ] || openoxide-laravel key:generate --show > "$key_file"
    APP_KEY=$(cat "$key_file")
    export APP_KEY
fi

# Publish to Reverb over loopback; REVERB_HOST is the public address and may not route from inside the VM.
export REVERB_INTERNAL_URL="${REVERB_INTERNAL_URL:-http://127.0.0.1:${REVERB_SERVER_PORT:-8080}}"

# One-off commands (`compose run panel migrate`) stop here.
[ "$#" -eq 0 ] || exec openoxide-laravel "$@"

# Stage the bundled host agent, replacing the previous release's so upgraded panels can update hosts.
mkdir -p storage/app/agent
cp -r /opt/openoxide/agent/. storage/app/agent/

openoxide-laravel migrate --force

# Panel, queue worker, scheduler and Reverb share one process (one runtime, DB pool and allocator).
exec openoxide-laravel serve:all
