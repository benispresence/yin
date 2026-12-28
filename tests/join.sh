#!/usr/bin/env bash
# Gets the latest release for this system, as anybody can, starts it on the main
# network, and waits until it knows both built-in nodes. Takes half a minute.
set -euo pipefail
dir=$(mktemp -d)
pid=
trap 'kill $pid 2>/dev/null || true; wait $pid 2>/dev/null || true; rm -rf "${dir:?}"' EXIT
case $(uname) in
Darwin) file=yin-mac.zip ;;
Linux) file=yin-linux-$(uname -m).tar.gz ;;
*) file=yin-windows.zip ;;
esac
cd "$dir"
from=https://github.com/benispresence/yin/releases/latest/download
curl -sSfL -O "$from/$file" -O "$from/SHA256SUMS"
sum=$( (sha256sum "$file" 2>/dev/null || shasum -a 256 "$file") | cut -d' ' -f1)
grep -q "$sum.*$file" SHA256SUMS || { echo "FAIL: $file isn't what SHA256SUMS says"; exit 1; }
case $file in
*.tar.gz) tar -xzf "$file" ;;
*) if [ "$(uname)" = Darwin ]; then unzip -q "$file"; else /c/Windows/System32/tar.exe -x -f "$file"; fi ;;
esac
for yin in "$dir"/yin-*/yin "$dir"/yin-*/yin.exe; do [ -f "$yin" ] && break; done
"$yin" run --data "$dir/data" --rpc 127.0.0.1:18651 --p2p 127.0.0.1:31651 --router off --ipfs off >log 2>&1 &
pid=$!
for _ in $(seq 60); do
    [ "$(grep -cE '^peer (shard\.work|swaysavings\.com):30946 connected' log)" -ge 2 ] && break
    sleep 0.5
done
grep -vE "control this node" log
[ "$(grep -cE '^peer (shard\.work|swaysavings\.com):30946 connected' log)" -ge 2 ] || { echo "FAIL: it doesn't know both built-in nodes"; exit 1; }
echo "ok: $file has the right hash, starts, and joins the main network"
