#!/usr/bin/env bash
# Starts Yin and opens its pages in the browser. Double-click it in the Finder,
# or run it in a terminal. It takes the options of `yin run`, such as --dev for a
# practice network with coins to play with. Closing the window stops the node.
set -euo pipefail
cd "$(dirname "$0")"
yin=${YIN:-target/release/yin}
if [ ! -x "$yin" ]; then
    echo "Building Yin. This takes a minute, and only the first time."
    command -v cargo >/dev/null || PATH="$HOME/.cargo/bin:$PATH"
    if ! command -v cargo >/dev/null; then
        echo "Yin needs Rust to build. Get it from https://rustup.rs and start this again."
        exit 1
    fi
    cargo build --release
fi
if [ "$(uname)" = Darwin ]; then show=open; else show=xdg-open; fi
opened=
"$yin" run "$@" 2>&1 | while IFS= read -r line; do
    echo "$line"
    case $line in
    "control this node: "*)
        if [ -z "$opened" ]; then
            opened=yes
            "${BROWSER:-$show}" "${line#control this node: }" >/dev/null 2>&1 || echo "Open that address in your browser."
        fi
        ;;
    *"in use"*) echo "Yin seems to run already, maybe in another window." ;;
    esac
done
