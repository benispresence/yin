#!/usr/bin/env bash
# Makes the download for the system that it runs on, in build/downloads:
#   scripts/package.sh
# On a Mac, on Linux, or on Windows with the Bash of Git. Needs Rust from rustup.rs.
set -euo pipefail
cd "$(dirname "$0")/.."
case $(uname) in
Darwin) name=yin-mac targets=(aarch64-apple-darwin x86_64-apple-darwin) ;;
Linux) name=yin-linux-$(uname -m) targets=("$(uname -m)-unknown-linux-musl") ;;
MINGW* | MSYS*) name=yin-windows targets=(x86_64-pc-windows-msvc) ;;
*) echo "there is no download for $(uname)" && exit 1 ;;
esac
# The programs need nothing else on the computer.
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static"
programs=()
for t in "${targets[@]}"; do
    rustup target add "$t"
    cargo build --release --target "$t" --config 'profile.release.strip="symbols"'
    programs+=("${CARGO_TARGET_DIR:-target}/$t/release/yin")
done
out=build/downloads
rm -rf "${out:?}/${name:?}"
rm -f "${out:?}/${name:?}.zip" "${out:?}/${name:?}.tar.gz"
mkdir -p "$out/$name"
cp LICENSE COPYING.GPL "$out/$name/"
if [ "$name" = yin-windows ]; then
    cp "${programs[0]}.exe" packages/windows/* "$out/$name/"
    (cd "$out" && /c/Windows/System32/tar.exe -a -c -f "$name.zip" "$name")
else
    cp Yin.command packages/unix/* "$out/$name/"
    if [ "$name" = yin-mac ]; then
        lipo -create "${programs[@]}" -output "$out/$name/yin"
        # Joining the two loses what a Mac wants to see on every program.
        codesign --force --sign - "$out/$name/yin"
        mkdir "$out/$name/look"
        cp scripts/terminal-font.js src/ui/fonts/DepartureMono-Regular.otf src/ui/fonts/LICENSE "$out/$name/look/"
    else
        cp "${programs[0]}" "$out/$name/yin"
    fi
    chmod 755 "$out/$name/yin" "$out/$name"/*.command
    tar -C "$out" -czf "$out/$name.tar.gz" "$name"
    # A Mac's Finder and its browsers know ZIP files best.
    if [ "$name" = yin-mac ]; then (cd "$out" && zip -qr "$name.zip" "$name"); fi
fi
ls -l "$out/$name".*
