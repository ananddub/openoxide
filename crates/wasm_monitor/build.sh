#!/usr/bin/env bash
set -euo pipefail

workspace=$(cd "$(dirname "$0")/../.." && pwd)
target_dir=${CARGO_TARGET_DIR:-"$workspace/target"}
output=${1:-"$target_dir/wasm32-unknown-unknown/wasm/wasm_monitor.optimized.wasm"}

cargo build --manifest-path "$workspace/Cargo.toml" --target-dir "$target_dir" \
    -p wasm_monitor --target wasm32-unknown-unknown --profile wasm

input="$target_dir/wasm32-unknown-unknown/wasm/wasm_monitor.wasm"
mkdir -p "$(dirname "$output")"
temporary=$(mktemp "${output}.XXXXXX")
trap 'rm -f "$temporary"' EXIT
if command -v wasm-opt >/dev/null 2>&1; then
    wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int "$input" -o "$temporary"
else
    cp "$input" "$temporary"
fi
chmod 0644 "$temporary"
mv -f "$temporary" "$output"
wc -c "$output"
