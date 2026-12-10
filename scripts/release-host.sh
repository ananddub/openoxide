#!/usr/bin/env bash
# Builds, publishes and optionally rolls out `openoxide-host` and its modules in one step.
#
# Usage: scripts/release-host.sh [x86_64] [aarch64] [--rollout]
#   --rollout   queue updates for outdated servers (needs `queue:work` running).
set -euo pipefail

cd "$(dirname "$0")/.."
arches=()
rollout=()
for arg in "$@"; do
    case "$arg" in
        x86_64|aarch64) arches+=("$arg") ;;
        --rollout) rollout=(--rollout) ;;
        *) echo "unknown argument: $arg" >&2; exit 2 ;;
    esac
done
[ ${#arches[@]} -gt 0 ] || arches=(x86_64)

# Build everything before publishing anything, so a failed build releases nothing.
for arch in "${arches[@]}"; do
    scripts/build-host.sh "$arch"
done
for arch in "${arches[@]}"; do
    cargo run -q -- host:publish --arch "$arch" ${rollout[@]+"${rollout[@]}"}
done
