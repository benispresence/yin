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
for _ in $(seq 60); do [ "$(code $url/block/1)" = 200 ] && break; sleep 0.5; done

# What everybody sees
page $url/ | grep -q "Latest blocks" || fail "no explorer"
curl -s $url/ | grep -q '"client"' || fail "a program that asks for / gets no JSON"
page $url/ | grep -q "data-left=" || fail "no countdown to the next block"
page -D "$dir/head" $url/ >/dev/null
grep -qi "^content-security-policy: default-src 'none'" "$dir/head" || fail "no content security policy"
grep -qi "^access-control-allow-origin" "$dir/head" && fail "other sites may read the pages"
for p in blocks block/1 validators stakes stake/1 consensus pending; do [ "$(code $url/$p)" = 200 ] || fail "/$p"; done
for p in block/999999 stake/999 stake/x tx/0x12 address/0x12 accounts send mining; do [ "$(code $url/$p)" = 404 ] || fail "/$p is there"; done
page "$url/search?q=%3Cscript%3Ealert(1)%3C/script%3E" >"$dir/r"
grep -q "<script>alert" "$dir/r" && fail "a search can put a script into the page"
[ "$(page -o /dev/null -w '%{redirect_url}' "$url/search?q=1")" = $url/block/1 ] || fail "search for a block"
echo "explorer: every page is there, and none runs what others wrote"

# The wiki: every topic, and every link in it, for visitors and for the owner
for who in "$url" "$own"; do
    base=${who#"$url"}
    page "$who/wiki" >"$dir/wiki"
    topics=$(grep -oE "href=\"$base/wiki/[a-z]+\"" "$dir/wiki" | cut -d'"' -f2 | sort -u)
    [ "$(echo "$topics" | wc -l)" -eq "$(ls "$(dirname "$0")"/../wiki/*.md | wc -l)" ] || fail "the wiki lacks a topic"
    for t in $topics; do page "$url$t"; done >"$dir/wiki"
    for to in $(grep -oE 'href="/[^"#]*' "$dir/wiki" | cut -d'"' -f2 | sort -u); do
        [ "$(code "$url$to")" = 200 ] || fail "the wiki leads to $to, which isn't there"
    done
done
[ "$(code $url/wiki/nothing)" = 404 ] || fail "a topic that isn't there"
page $url/stakes | grep -q 'class="help" href="/wiki/stake"' || fail "the page for stakes doesn't lead to its topic"
page "$url/wiki?q=slippage" | grep -q 'href="/wiki/swap' || fail "the wiki's search"
page "$url/wiki?q=%22%3E%3Cscript%3Ealert(1)" | grep -q "<script>alert" && fail "the wiki's search can put a script into the page"
echo "wiki: every topic and every link is there"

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
# A stake: nothing leaves before the owner said yes, and it is there after.
# The first four accounts have stakes that validate from the beginning.
a=$(rpc eth_accounts '[]' | grep -oE '0x[0-9a-f]{40}' | sed -n 5p)
staked=$(rpc yin_staking '[]' | grep -oE '"staked":"0x[0-9a-f]*"')
fields=(--data-urlencode "from=$a" --data-urlencode "amount=250" --data-urlencode "days=5555")
page "${fields[@]}" "$own/stakes/start" >"$dir/r"
grep -q "with 200% extra for the time" "$dir/r" && grep -q "what 2[^0-9]*778 days earn" "$dir/r" || fail "no page to check a stake"
rpc yin_stakes "[\"$a\"]" | grep -q '"result":\[\]' || fail "a stake began before the owner said yes"
page "${fields[@]}" -d sure=yes -o /dev/null -w '%{redirect_url}' "$own/stakes/start" | grep -q "done=Sent" || fail "starting a stake"
for _ in $(seq 20); do rpc yin_stakes "[\"$a\"]" | grep -q '"days":"0x15b3"' && break; sleep 0.5; done
rpc yin_stakes "[\"$a\"]" | grep -q '"shares":"0x28a857425466f80000"' || fail "250 YIN for 5555 days are not 750 shares"
page "$own/stakes" | grep -q "Your stakes" || fail "the page lacks the stake"
page $url/address/$a | grep -q "250 YIN for" || fail "the explorer lacks the stake"
page $url/stakes >"$dir/r"
grep -q "Your stakes" "$dir/r" && fail "everybody sees the owner's page"
grep -q "All <span>5</span>" "$dir/r" && grep -q "Ended <span>0</span>" "$dir/r" || fail "the overview counts the stakes wrong"
grep -q "Now: .*% a year" "$dir/r" || fail "the overview lacks the yield for the ratio"
page $url/stake/5 | grep -q "Yield now" || fail "the stake has no page"
rpc yin_stake '["0x5"]' | grep -qE '"state":"(pending|active)"' || fail "yin_stake lacks a stake that is active"
page "${fields[@]/5555/5556}" "$own/stakes/start" -o /dev/null -w '%{redirect_url}' | grep -q "problem=" || fail "5556 days"
page -d id=5 "$own/stakes/end" | grep -q "You get" || fail "no page to check the end of a stake"
page -d id=5 -d sure=yes -o /dev/null "$own/stakes/end"
for _ in $(seq 20); do rpc yin_stakes "[\"$a\"]" | grep -q '"result":\[\]' && break; sleep 0.5; done
rpc yin_stakes "[\"$a\"]" | grep -q '"result":\[\]' || fail "ending the stake"
rpc yin_staking '[]' | grep -q "$staked" || fail "coins stayed in the contract"
page "$url/stakes?show=ended" >"$dir/r"
grep -q "stake/5\"" "$dir/r" && grep -q "Ended <span>1</span>" "$dir/r" || fail "the overview forgot the stake that ended"
page "$url/stakes?show=active" | grep -q "stake/5\"" && fail "the ended stake still counts as active"
page $url/stake/5 | grep -q "Paid out" || fail "the ended stake has no page"
rpc yin_stake '["0x5"]' | grep -q '"state":"ended"' || fail "yin_stake forgot the stake that ended"
page -d id=1 -d sure=yes -o /dev/null -w '%{redirect_url}' "$own/stakes/end" | grep -q "problem=" || fail "a stake that validates can end early"
echo "staking: starts and ends from the owner's pages"
echo "controls: only the owner's address and pages can use them"

# After a restart, on an address that others can reach
kill $pid && wait $pid 2>/dev/null || true
start 0.0.0.0:18621
for _ in $(seq 60); do page $url/ >/dev/null && break; sleep 0.5; done
grep -q "/ui/" "$dir/log" && fail "the controls are open to the network"
[ "$(code "$own/accounts")" != 200 ] || fail "the old address still opens the controls"
rpc yin_stake '["0x5"]' | grep -q '"state":"ended"' || fail "after a restart, the node forgot the stake that ended"
echo "restart: a node that others can reach has no controls"
