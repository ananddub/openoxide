#!/usr/bin/env bash
# Builds the static `openoxide-host` (host_runner) and the `wasm_monitor.wasm` guest, stages both under
# storage/app/agent/ (where the panel auto-publishes them when server setup finds nothing published),
# and optionally publishes them into the database right away.
#
# Usage: scripts/build-host.sh [x86_64|aarch64] [--publish] [-- <extra cargo args>]
#   --publish   run `host:publish` against the panel database after staging.
#
# The `tls` feature (default) is required: panel mTLS (direct + tunnel) depends on it.
# Needs `rustup target add <arch>-unknown-linux-musl wasm32-unknown-unknown`.
# Ring needs a C compiler. This uses clang when musl-gcc is unavailable (or `cargo zigbuild` if installed).
set -euo pipefail

cd "$(dirname "$0")/.."
arch="x86_64"
publish=0
extra=()
while [ $# -gt 0 ]; do
    case "$1" in
        x86_64|aarch64) arch="$1" ;;
        --publish) publish=1 ;;
        --) shift; extra=("$@"); break ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
    shift
done

target="${arch}-unknown-linux-musl"
cc_var="CC_${arch}_unknown_linux_musl"
if [ -z "${!cc_var:-}" ] && ! command -v "${arch}-linux-musl-gcc" >/dev/null 2>&1 && command -v clang >/dev/null 2>&1; then
    export "${cc_var}=clang"
fi

if command -v cargo-zigbuild >/dev/null 2>&1; then build=(cargo zigbuild); else build=(cargo build); fi

# The base version only; the panel and the binary both append the binary's content hash.
version="$(cargo metadata --no-deps --format-version 1 | sed -n 's/.*"name":"host_runner","version":"\([^"]*\)".*/\1/p')"

"${build[@]}" -p host_runner --features tls --profile agent --target "$target" ${extra[@]+"${extra[@]}"}
cargo build -p wasm_monitor --target wasm32-unknown-unknown --profile wasm

out="storage/app/agent/${arch}"
modules="storage/app/agent/modules"
mkdir -p "$out" "$modules"
cp "target/${target}/agent/openoxide-host" "$out/openoxide-host"
(cd "$out" && sha256sum openoxide-host | awk '{print $1}' > openoxide-host.sha256)
printf '%s\n' "$version" > "$out/VERSION"
cp "target/wasm32-unknown-unknown/wasm/wasm_monitor.wasm" "$modules/monitor.wasm"

echo "openoxide-host (${arch}) ${version}: $(wc -c < "$out/openoxide-host") bytes, sha256 $(cat "$out/openoxide-host.sha256")"
echo "monitor.wasm: $(wc -c < "$modules/monitor.wasm") bytes, sha256 $(sha256sum "$modules/monitor.wasm" | awk '{print $1}')"

if [ "$publish" -eq 1 ]; then
    cargo run -q -- host:publish --arch "$arch"
else
    echo "Staged. Publish with: laravel host:publish   (or re-run with --publish; server setup also auto-publishes staged builds)"
fi
