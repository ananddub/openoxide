#!/usr/bin/env bash
# Local release: builds, packages dist/openoxide-linux-<arch>.tar.gz (+ .sha256), publishes it to GitHub
# Releases with `gh`, and pushes dubeyanand/openoxide:<version> + :latest. No CI/CD involved.
#
# Usage: scripts/release.sh <version-tag> [--no-docker] [--no-gh]     e.g. scripts/release.sh v0.1.0
#   --no-docker   skip the docker build + Docker Hub push
#   --no-gh       skip the GitHub Release upload (the tarball is still built in dist/)
# Dashboard updates need a signed manifest: set OPENOXIDE_RELEASE_SIGNING_KEY to the Ed25519 private key.
# OPENOXIDE_RELEASE_NOTES (file) becomes the changelog; OPENOXIDE_RELEASE_MIN_VERSION bounds upgrades.
# Needs: node/npm, rust, `gh auth login` (GitHub), `docker login` (Docker Hub).
set -euo pipefail

cd "$(dirname "$0")/.."
# Cap parallelism so a release build does not freeze the desktop (override: OPENOXIDE_BUILD_JOBS=8).
export CARGO_BUILD_JOBS="${OPENOXIDE_BUILD_JOBS:-4}"
signing_key="${OPENOXIDE_RELEASE_SIGNING_KEY:-}"
repo="ananddub/openoxide"
image="dubeyanand/openoxide"
toolbox_image="dubeyanand/openoxide-toolbox"

version=""
docker_push=1
gh_upload=1
while [ $# -gt 0 ]; do
    case "$1" in
        --no-docker) docker_push=0 ;;
        --no-gh) gh_upload=0 ;;
        -h|--help) sed -n '2,10p' "$0"; exit 0 ;;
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

# Panels verify with the key compiled into them, so a mismatch must stop the release before anything is published.
# OPENOXIDE_UPDATE_PUBLIC_KEY (base64 body) names the key panels trust today, for the one release that rotates it.
if [[ "$version" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] && (( gh_upload || docker_push )) && [ -z "$signing_key" ]; then
    echo "Set OPENOXIDE_RELEASE_SIGNING_KEY to publish a signed stable release." >&2
    exit 1
fi
if [ -n "$signing_key" ]; then
    public_key="$(openssl pkey -in "$signing_key" -pubout | sed -n 2p)"
    trusted="${OPENOXIDE_UPDATE_PUBLIC_KEY:-$(sed -e '/^#/d' -e '/^-----/d' deploy/release.pub | tr -d '[:space:]')}"
    [ -n "$public_key" ] && [ "$public_key" = "$trusted" ] || {
        echo "OPENOXIDE_RELEASE_SIGNING_KEY does not match deploy/release.pub (it must hold exactly that one public key)" >&2
        exit 1
    }
fi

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
OPENOXIDE_VERSION="$version" nice -n 10 cargo build --release --locked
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

manifest=""
if [ -n "$signing_key" ] && [[ "$version" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "==> signed release manifest"
    args=(--version "$version" --key "$signing_key" --artifact "${arch}=dist/${name}.tar.gz")
    [ -z "${OPENOXIDE_RELEASE_NOTES:-}" ] || args+=(--notes "$OPENOXIDE_RELEASE_NOTES")
    [ -z "${OPENOXIDE_RELEASE_MIN_VERSION:-}" ] || args+=(--min-version "$OPENOXIDE_RELEASE_MIN_VERSION")
    "$bin" release:manifest "${args[@]}"
    manifest="dist/openoxide-release.jwt"
else
    echo "==> no signed manifest (pre-release tag or no OPENOXIDE_RELEASE_SIGNING_KEY): panels will not offer this release"
fi

if [ "$docker_push" -eq 1 ]; then
    echo "==> docker ${image}:${version}"
    nice -n 10 docker build --build-arg "CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS}" --build-arg "OPENOXIDE_VERSION=${version}" -t "${image}:${version}" -t "${image}:latest" .
    docker push "${image}:${version}"
    if [ -n "$manifest" ]; then
        "$bin" release:manifest "${args[@]}" --image "$(docker image inspect --format '{{index .RepoDigests 0}}' "${image}:${version}")"
    fi
fi

if [ "$gh_upload" -eq 1 ]; then
    echo "==> GitHub Release ${version}"
    assets=("dist/${name}.tar.gz" "dist/${name}.tar.gz.sha256")
    [ -z "$manifest" ] || assets+=("$manifest")
    if gh release view "$version" --repo "$repo" >/dev/null 2>&1; then
        gh release upload "$version" "${assets[@]}" --repo "$repo" --clobber
    else
        gh release create "$version" "${assets[@]}" --repo "$repo" --target "$(git rev-parse HEAD)" --title "OpenOxide ${version}" --generate-notes
    fi
fi

if [ "$docker_push" -eq 1 ]; then
    docker push "${image}:latest"
    echo "==> docker ${toolbox_image}:${version}"
    nice -n 10 docker build -t "${toolbox_image}:${version}" -t "${toolbox_image}:latest" docker/toolbox
    docker push "${toolbox_image}:${version}"
    docker push "${toolbox_image}:latest"
fi

echo "Released ${version}."
