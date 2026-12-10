#!/usr/bin/env bash
# Local release: builds, packages dist/openoxide-linux-<arch>.tar.gz (+ .sha256), publishes it to GitHub
# Releases with `gh`, and pushes dubeyanand/openoxide:<version> + :latest. No CI/CD involved.
#
# Usage: scripts/release.sh <version-tag> [--no-docker] [--no-gh]     e.g. scripts/release.sh v0.1.0
#   --no-docker   skip the docker build + Docker Hub push
#   --no-gh       skip the GitHub Release upload (the tarball is still built in dist/)
# Needs: node/npm, rust, `gh auth login` (GitHub), `docker login` (Docker Hub).
set -euo pipefail

cd "$(dirname "$0")/.."
# Cap parallelism so a release build does not freeze the desktop (override: OPENOXIDE_BUILD_JOBS=8).
export CARGO_BUILD_JOBS="${OPENOXIDE_BUILD_JOBS:-4}"
repo="ananddub/openoxide"
image="dubeyanand/openoxide"

version=""
docker_push=1
gh_upload=1
while [ $# -gt 0 ]; do
    case "$1" in
        --no-docker) docker_push=0 ;;
        --no-gh) gh_upload=0 ;;
        -h|--help) sed -n '2,8p' "$0"; exit 0 ;;
        -*) echo "unknown option: $1" >&2; exit 2 ;;
        *) [ -z "$version" ] || { echo "only one version tag allowed" >&2; exit 2; }; version="$1" ;;
    esac
    shift
done
[[ "$version" =~ ^v[0-9]+\.[0-9]+\.[0-9]+([-.][0-9A-Za-z.]+)?$ ]] || { echo "usage: $0 <version-tag, e.g. v0.1.0> [--no-docker] [--no-gh]" >&2; exit 2; }

case "$(uname -m)" in
    x86_64|amd64) arch="x86_64" ;;
    aarch64|arm64) arch="aarch64" ;;
    *) echo "unsupported architecture: $(uname -m)" >&2; exit 1 ;;
esac

if [ "$gh_upload" -eq 1 ]; then
    command -v gh >/dev/null 2>&1 || { echo "gh CLI not found (or pass --no-gh)" >&2; exit 1; }
    gh auth status >/dev/null 2>&1 || { echo "run 'gh auth login' first (or pass --no-gh)" >&2; exit 1; }
fi
if [ "$docker_push" -eq 1 ]; then
    command -v docker >/dev/null 2>&1 || { echo "docker not found (or pass --no-docker)" >&2; exit 1; }
    docker info >/dev/null 2>&1 || { echo "cannot reach the Docker daemon (or pass --no-docker)" >&2; exit 1; }
    if ! docker info 2>/dev/null | grep -q '^ *Username:'; then
        echo "not logged in to Docker Hub. Run: docker login" >&2
        echo "(or pass --no-docker)" >&2
        exit 1
    fi
fi

echo "==> frontend"
nice -n 10 npm ci
nice -n 10 npm run build

echo "==> openoxide-host agent + wasm monitor"
scripts/build-host.sh "$arch"

echo "==> panel binary"
nice -n 10 cargo build --release --locked
bin="target/release/openoxide-laravel"
[ -x "$bin" ] || { echo "missing $bin" >&2; exit 1; }

echo "==> package"
name="openoxide-linux-${arch}"
stage="dist/${name}"
rm -rf "$stage" "dist/${name}.tar.gz" "dist/${name}.tar.gz.sha256"
mkdir -p "$stage/storage/app" "$stage/storage/logs"
install -m 0755 "$bin" "$stage/openoxide-laravel"
cp -r public resources database "$stage/"
cp -r storage/app/agent "$stage/storage/app/agent"
cp .env.example "$stage/.env.example"
printf '%s\n' "$version" > "$stage/VERSION"
# Never ship local state or secrets.
find "$stage" \( -name '.env' -o -name '.env.*' ! -name '.env.example' -o -name '*.sqlite' -o -name '*.sqlite3' -o -name '*.sqlite-*' \
    -o -name '*.db' -o -name '*.pem' -o -name '*.key' -o -name 'id_ed25519*' -o -name 'id_rsa*' -o -name 'hot' \) -type f -delete
rm -rf "$stage/storage/app/agent-ca" "$stage/storage/app/private"
tar -C dist -czf "dist/${name}.tar.gz" "$name"
(cd dist && sha256sum "${name}.tar.gz" > "${name}.tar.gz.sha256")
rm -rf "$stage"
echo "built dist/${name}.tar.gz ($(wc -c < "dist/${name}.tar.gz") bytes)"

if [ "$gh_upload" -eq 1 ]; then
    echo "==> GitHub Release ${version}"
    assets=("dist/${name}.tar.gz" "dist/${name}.tar.gz.sha256")
    if gh release view "$version" --repo "$repo" >/dev/null 2>&1; then
        gh release upload "$version" "${assets[@]}" --repo "$repo" --clobber
    else
        gh release create "$version" "${assets[@]}" --repo "$repo" --title "OpenOxide ${version}" --generate-notes
    fi
fi

if [ "$docker_push" -eq 1 ]; then
    echo "==> docker ${image}:${version}"
    nice -n 10 docker build --build-arg "CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS}" -t "${image}:${version}" -t "${image}:latest" .
    docker push "${image}:${version}"
    docker push "${image}:latest"
fi

echo "Released ${version}."
