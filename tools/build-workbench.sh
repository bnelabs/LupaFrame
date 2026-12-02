#!/bin/sh
set -eu
cd "$(dirname "$0")/.."

destination=${1:-target/workbench}
build_dir=${CARGO_TARGET_DIR:-target}
cargo build --locked --release --target wasm32-unknown-unknown --target-dir "$build_dir" -p lupa-workbench
mkdir -p "$destination/pkg"
wasm-bindgen --target web --no-typescript --out-dir "$destination/pkg" \
  "$build_dir/wasm32-unknown-unknown/release/lupa_workbench.wasm"

cp packaging/workbench/index.html packaging/workbench/app.css packaging/workbench/cases.json "$destination/"
for asset in atlas case fonts; do
  mkdir -p "$destination/$asset"
  cp -R "web/$asset/." "$destination/$asset/"
done
