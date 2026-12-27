#!/usr/bin/env bash
# Builds the wallet's WebAssembly and puts the browser extension together in
# build/extension. Needs Rust with `rustup target add wasm32-unknown-unknown`.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root/wallet"
cargo build --release --lib --target wasm32-unknown-unknown --target-dir "$root/target/wallet"
page=$root/build/wallet-page
out=$root/build/extension
rm -rf "$page" "$out"
mkdir -p "$page"
mkdir "$page/fonts"
cp "$root"/src/ui/fonts/*.woff2 "$root/src/ui/fonts/LICENSE" "$page/fonts/"
cp web/* "$root/src/ui/base.css" "$root/src/ui/morph.js" "$root/src/ui/tips.js" "$root/src/ui/alive.js" "$root/target/wallet/wasm32-unknown-unknown/release/yin_wallet.wasm" "$page/"
cp -R extension "$out"
cp -R "$page"/* "$out/"
echo "the browser extension is in $out"
