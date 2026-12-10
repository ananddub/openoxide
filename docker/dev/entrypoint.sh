#!/bin/sh
set -eu

if [ "$(id -u)" = 0 ]; then
    source_uid=$(stat -c %u /app)
    source_gid=$(stat -c %g /app)
    if [ "$source_uid" = 0 ]; then
        source_uid=$(id -u openoxide)
        source_gid=$(id -g openoxide)
    fi

    if [ "$(id -g openoxide)" != "$source_gid" ]; then
        groupmod --non-unique --gid "$source_gid" openoxide
    fi
    if [ "$(id -u openoxide)" != "$source_uid" ]; then
        usermod --non-unique --uid "$source_uid" --gid "$source_gid" openoxide
    fi

    # Existing Docker volumes may still be owned by the previous container UID.
    for directory in storage target node_modules public /usr/local/cargo; do
        if [ "$(stat -c %u:%g "$directory")" != "$source_uid:$source_gid" ]; then
            chown -R "$source_uid:$source_gid" "$directory"
        fi
    done
    export HOME=/home/openoxide
    exec setpriv --reuid=openoxide --regid=openoxide --init-groups "$0" "$@"
fi

dependency_stamp=node_modules/.openoxide-package-lock
dependency_checksum=$(sha256sum package.json package-lock.json)
if [ ! -x node_modules/.bin/concurrently ] ||
    [ "$(cat "$dependency_stamp" 2>/dev/null || true)" != "$dependency_checksum" ]; then
    npm ci
    printf '%s\n' "$dependency_checksum" > "$dependency_stamp"
fi

umask 077
key_file=storage/dev-app-key
if [ ! -s "$key_file" ]; then
    cargo run --locked -- key:generate --show > "$key_file.tmp"
    mv "$key_file.tmp" "$key_file"
fi
APP_KEY=$(cat "$key_file")
export APP_KEY
umask 022

touch storage/database.sqlite
cargo run --locked -- migrate --force

exec node_modules/.bin/concurrently --kill-others --names server,queue,scheduler,vite,reverb \
    "npm run dev:server -- --watch crates --watch build.rs --watch deploy --watch proto --watch wit --ext rs,sql,toml,lock,env,service,proto,wit" \
    "npm run dev:queue -- --watch crates --watch build.rs --watch deploy --watch proto --watch wit --ext rs,sql,toml,lock,env,service,proto,wit" \
    "npm run dev:scheduler -- --watch crates --watch build.rs --watch deploy --watch proto --watch wit --ext rs,sql,toml,lock,env,service,proto,wit" \
    "npm run dev:vite -- --config docker/dev/vite.config.ts" \
    "./target/debug/openoxide-laravel reverb:start"
