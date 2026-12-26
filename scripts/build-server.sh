#!/usr/bin/env bash
# Makes the node for Linux servers, as programs that need nothing else there:
#   scripts/build-server.sh [x86_64|aarch64 ...]
# They go to build/server. Needs Rust from rustup.rs, on a Mac or on Linux.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p build/server
[ $# -gt 0 ] || set -- x86_64 aarch64
for arch in "$@"; do
    target=$arch-unknown-linux-musl
    rustup target add "$target" >/dev/null 2>&1 || { echo "rustup can't add $target"; exit 1; }
    name=$(echo "$target" | tr 'a-z-' 'A-Z_')
    env "CARGO_TARGET_${name}_LINKER=rust-lld" cargo build --release --target "$target" \
        --config 'profile.release.strip="symbols"'
    cp "${CARGO_TARGET_DIR:-target}/$target/release/yin" "build/server/yin-$arch"
    echo "built build/server/yin-$arch"
done
