#!/usr/bin/env bash
# One-shot OpenOxide installer: ./install.sh   (PORT=9000 ./install.sh to change the port)
set -euo pipefail
cd "$(dirname "$0")"

command -v docker >/dev/null 2>&1 || { echo "docker is not installed: https://docs.docker.com/engine/install/" >&2; exit 1; }
docker compose version >/dev/null 2>&1 || { echo "the docker compose plugin is not installed: https://docs.docker.com/compose/install/" >&2; exit 1; }
docker info >/dev/null 2>&1 || { echo "cannot reach the Docker daemon (is it running, and are you in the docker group?)" >&2; exit 1; }

random() { openssl rand -hex "$1" 2>/dev/null || head -c "$1" /dev/urandom | od -An -tx1 | tr -d ' \n'; }

# Reuse the user's own value when the variable is already set in the environment or .env.
port="${PORT:-}"
if [ -z "$port" ] && [ -f .env ]; then port="$(sed -n 's/^PORT=//p' .env | tail -n1)"; fi
port="${port:-8000}"

if [ ! -f .env ]; then
    host="$(hostname -I 2>/dev/null | awk '{print $1}')"
    host="${host:-localhost}"
    cat > .env <<ENV
PORT=${port}
APP_URL=http://${host}:${port}
REVERB_HOST=${host}
REVERB_APP_KEY=$(random 8)
REVERB_APP_SECRET=$(random 16)
ENV
    echo "Created .env (APP_URL=http://${host}:${port})."
fi

docker compose -f compose.yml up -d --build --wait

url="$(sed -n 's/^APP_URL=//p' .env | tail -n1)"
cat <<MSG

OpenOxide is running: ${url:-http://localhost:${port}}
Open it and register the first account.

  logs:    docker compose logs -f
  stop:    docker compose stop
  remove:  docker compose down        (add -v to delete all data)
  update:  git pull && ./install.sh
MSG
