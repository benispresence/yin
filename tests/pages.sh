#!/usr/bin/env bash
# Runs a local chain for about half a minute and uses its pages with curl: the
# block explorer that everybody may see, and the controls that only the owner may.
set -euo pipefail
yin=${YIN:-$(dirname "$0")/../target/release/yin}
dir=$(mktemp -d)
start() { "$yin" run --dev --slot 1 --data "$dir/data" --rpc "$1" --p2p 127.0.0.1:31621 --quiet >"$dir/log" 2>&1 & pid=$!; }
start 127.0.0.1:18621
trap 'kill $pid 2>/dev/null || true; rm -rf "$dir"' EXIT
url=http://127.0.0.1:18621
fail() { echo "FAIL: $1"; tail -n 5 "$dir/log"; exit 1; }
page() { curl -s -m 20 -H 'Accept: text/html' "$@"; }
code() { page -o /dev/null -w '%{http_code}' "$@"; }
rpc() { curl -s -m 20 -H 'Content-Type: application/json' -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":$2}" $url; }
for _ in $(seq 60); do grep -q "control this node" "$dir/log" && break; sleep 0.5; done
own=$(sed -n 's/^control this node: //p' "$dir/log")
sleep 3

# What everybody sees
page $url/ | grep -q "Latest blocks" || fail "no explorer"
curl -s $url/ | grep -q '"client"' || fail "a program that asks for / gets no JSON"
page -D "$dir/head" $url/ >/dev/null
grep -qi "^content-security-policy: default-src 'none'" "$dir/head" || fail "no content security policy"
grep -qi "^access-control-allow-origin" "$dir/head" && fail "other sites may read the pages"
for p in blocks block/1 validators consensus pending; do [ "$(code $url/$p)" = 200 ] || fail "/$p"; done
for p in block/999999 tx/0x12 address/0x12 accounts send mining; do [ "$(code $url/$p)" = 404 ] || fail "/$p is there"; done
page "$url/search?q=%3Cscript%3Ealert(1)%3C/script%3E" >"$dir/r"
grep -q "<script>alert" "$dir/r" && fail "a search can put a script into the page"
[ "$(page -o /dev/null -w '%{redirect_url}' "$url/search?q=1")" = $url/block/1 ] || fail "search for a block"
echo "explorer: every page is there, and none runs what others wrote"

# What only the owner may do
[ "$(code "$own/accounts")" = 200 ] || fail "the owner's pages"
[ "$(code $url/ui/00000000000000000000000000000000/accounts)" = 404 ] || fail "a wrong secret opens the controls"
[ "$(code -d x=1 $url/ui/00000000000000000000000000000000/send)" = 403 ] || fail "a wrong secret can send"
[ "$(code -H 'Origin: https://example.com' -d x=1 "$own/send")" = 403 ] || fail "another website can send forms"
a=$(rpc eth_accounts '[]' | grep -oE '0x[0-9a-f]{40}' | head -n 1)
b=0x00000000000000000000000000000000000000b2
fields=(--data-urlencode "from=$a" --data-urlencode "to=$b" --data-urlencode "amount=1.25")
page "${fields[@]}" "$own/send" | grep -q "Sign and send" || fail "no page to check a transaction"
[ "$(rpc eth_getBalance "[\"$b\",\"latest\"]" | grep -c '"0x0"')" = 1 ] || fail "coins left before the owner said yes"
page "${fields[@]}" -d sure=yes -o /dev/null -w '%{redirect_url}' "$own/send" | grep -q "done=Sent" || fail "sending"
for _ in $(seq 20); do rpc eth_getBalance "[\"$b\",\"latest\"]" | grep -q 0x1158e460913d0000 && break; sleep 0.5; done
rpc eth_getBalance "[\"$b\",\"latest\"]" | grep -q 0x1158e460913d0000 || fail "1.25 YIN did not arrive"
rpc yin_getTransactions "[\"$b\"]" | grep -q '"value":"0x1158e460913d0000"' || fail "the history lacks the transfer"
page $url/address/$b | grep -q "1.25 YIN" || fail "the explorer lacks the transfer"
page -d "name=pages test" -o /dev/null "$own/accounts/new" || fail "a new account"
page "$own/accounts" | grep -q "pages test" || fail "the new account is not there"
echo "controls: only the owner's address and pages can use them"

# After a restart, on an address that others can reach
kill $pid && wait $pid 2>/dev/null || true
start 0.0.0.0:18621
for _ in $(seq 60); do page $url/ >/dev/null && break; sleep 0.5; done
grep -q "/ui/" "$dir/log" && fail "the controls are open to the network"
[ "$(code "$own/accounts")" != 200 ] || fail "the old address still opens the controls"
echo "restart: a node that others can reach has no controls"
