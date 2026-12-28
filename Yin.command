#!/usr/bin/env bash
# Starts Yin and opens its pages in the browser. Double-click it in the Finder,
# or run it in a terminal. It takes the options of `yin run`, such as --dev for a
# practice network with coins to play with. Closing the window stops the node.
set -euo pipefail
cd "$(dirname "$0")"
yin=${YIN:-target/release/yin}
script=scripts/terminal-font.js
font=src/ui/fonts/DepartureMono-Regular.otf
if [ -x ./yin ]; then
    # This is a download, not the source. The next one has another folder, so what
    # is yours goes to one that stays.
    yin=./yin script=look/terminal-font.js font=look/DepartureMono-Regular.otf
    case " $* " in
    *" --data "* | *" --dev "*) ;;
    *)
        set -- --data "$HOME/Yin" "$@"
        echo "Your keys and the chain are in $HOME/Yin. Keep a copy of the keys."
        ;;
    esac
elif [ ! -x "$yin" ]; then
    echo "Building Yin. This takes a minute, and only the first time."
    command -v cargo >/dev/null || PATH="$HOME/.cargo/bin:$PATH"
    if ! command -v cargo >/dev/null; then
        echo "Yin needs Rust to build. Get it from https://rustup.rs and start this again."
        exit 1
    fi
    cargo build --release
fi
if [ "$(uname)" = Darwin ]; then show=open; else show=xdg-open; fi
# Somebody looks at it, so it gets colors and, in the Mac's Terminal, a dark background and
# its own font. The window is as before when Yin stops. YIN_LOOK=plain leaves it alone.
if [ -t 1 ] && [ -z "${NO_COLOR:-}" ]; then
    export CLICOLOR_FORCE=1
    if [ "${TERM_PROGRAM:-}" = Apple_Terminal ] && [ "${YIN_LOOK:-}" != plain ]; then
        font() { osascript -l JavaScript "$script" "$(tty)" "$@" 2>/dev/null || true; }
        before=$(font "$PWD/$font")
        # shellcheck disable=SC2064,SC2086
        trap "printf '\\033]110\\a\\033]111\\a\\033]112\\a'; ${before:+font $before}" EXIT
        printf '\033]10;#f3f9fc\a\033]11;#050b14\a\033]12;#fa298f\a\033[2J\033[H'
        export COLORFGBG="15;0"
    fi
fi
opened=
control='(http://[^[:space:]]+/ui/[0-9a-f]+)'
"$yin" run "$@" 2>&1 | while IFS= read -r line; do
    printf '%s\n' "$line"
    if [ -z "$opened" ] && [[ $line =~ $control ]]; then
        opened=yes
        "${BROWSER:-$show}" "${BASH_REMATCH[1]}" >/dev/null 2>&1 || echo "Open that address in your browser."
    fi
done
