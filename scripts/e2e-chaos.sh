#!/usr/bin/env bash
# Runs the ignored end-to-end + chaos tests (tests/e2e_chaos.rs) against throwaway `docker:dind` sandboxes.
#   scripts/e2e-chaos.sh [cargo test filter]
# Every sandbox is labelled `openoxide-e2e-chaos`, published on a Docker-chosen port and removed with its
# volumes at the end of its test; this script sweeps any leftovers (a crashed run) afterwards. It never
# touches other containers, so a panel on :18000 stays as it is.
set -euo pipefail
cd "$(dirname "$0")/.."

label=openoxide-e2e-chaos
sweep() {
    ids="$(docker ps -aq --filter "label=$label")"
    # shellcheck disable=SC2086
    [ -z "$ids" ] || docker rm -f -v $ids >/dev/null
}
trap sweep EXIT

# The tests use a throwaway SQLite database, not whatever DATABASE_URL points at.
work="$(mktemp -d)"
trap 'sweep; rm -rf "$work"' EXIT
export DB_CONNECTION=sqlite DATABASE_URL="sqlite:$work/e2e.db"

# The static agent the sandboxes run (musl, like `scripts/build-host.sh`).
export CC_x86_64_unknown_linux_musl="${CC_x86_64_unknown_linux_musl:-clang}"
cargo build -p host_runner --features tls --target x86_64-unknown-linux-musl
export OPENOXIDE_HOST_BIN="${OPENOXIDE_HOST_BIN:-$PWD/target/x86_64-unknown-linux-musl/debug/openoxide-host}"

cargo test --test e2e_chaos "$@" -- --ignored --nocapture --test-threads=1
