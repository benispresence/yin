#!/usr/bin/env bash
# Starts the download that scripts/package.sh made, with its own start file, as
# somebody does who double-clicks it. Takes some seconds.
set -euo pipefail
cd "$(dirname "$0")/.."
dir=$(mktemp -d)
pid=
fail() { echo "FAIL: $1"; cat "$dir/log"; exit 1; }
export YIN_NO_BROWSER=1 BROWSER=true HOME=$dir/home
mkdir "$HOME"
case $(uname) in
MINGW* | MSYS*)
    # Out of the ZIP file, and with the folder that a user has.
    /c/Windows/System32/tar.exe -x -f build/downloads/yin-windows.zip -C "$(cygpath -w "$dir")"
    USERPROFILE=$(cygpath -w "$HOME")
    export USERPROFILE
    start() { MSYS2_ARG_CONV_EXCL='*' cmd.exe /c "$(cygpath -w "$dir/yin-windows/Yin.cmd")" "$@" >"$dir/log" 2>&1 </dev/null & pid=$!; }
    stop() { taskkill //F //IM yin.exe >/dev/null 2>&1 || true; wait "$pid" || true; }
    ;;
*)
    tar -xzf build/downloads/yin-*.tar.gz -C "$dir"
    start() { "$dir"/yin-*/Yin.command "$@" >"$dir/log" 2>&1 </dev/null & pid=$!; }
    stop() { pkill -f '^\./yin run .*127\.0\.0\.1:18641' || true; wait "$pid" || true; }
    ;;
esac
trap 'stop; rm -rf "${dir:?}"' EXIT
code() { curl -s -m 5 -o /dev/null -w '%{http_code}' -H 'Accept: text/html' "$1" || true; }
own() { tr -d '\r' <"$dir/log" | sed -n 's/^control this node: //p'; }
at=(--rpc 127.0.0.1:18641 --p2p 127.0.0.1:31641)
start --dev --slot 1 "${at[@]}"
for _ in $(seq 60); do [ "$(code http://127.0.0.1:18641/block/1)" = 200 ] && break; sleep 0.5; done
[ "$(code http://127.0.0.1:18641/block/1)" = 200 ] || fail "no block"
[ "$(code "$(own)/accounts")" = 200 ] || fail "no controls"
stop
# The main network keeps its files in the user's folder, with a key that is made there.
start "${at[@]}" --no-seeds --router off --ipfs off
for _ in $(seq 60); do [ "$(code http://127.0.0.1:18641/)" = 200 ] && [ -n "$(own)" ] && break; sleep 0.5; done
curl -s -m 60 -o /dev/null -d "name=first" "$(own)/accounts/new"
stop
grep -q "chain ID 496" "$dir/log" || fail "not the main network"
[ -s "$HOME/Yin/keys/first.key" ] && [ -s "$HOME/Yin/node.json" ] || fail "no key in the user's folder"
echo "ok: the download starts, on both networks, and keeps its keys in the user's folder"
