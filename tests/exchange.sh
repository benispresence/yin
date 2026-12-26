#!/usr/bin/env bash
# Runs a local chain for about half a minute and uses "Swap" on the owner's
# pages: both kinds of liquidity, swaps, fees, and what burns.
set -euo pipefail
yin=${YIN:-$(dirname "$0")/../target/release/yin}
dir=$(mktemp -d)
"$yin" run --dev --slot 1 --rpc 127.0.0.1:18691 --p2p 127.0.0.1:31691 --quiet >"$dir/log" 2>&1 &
trap 'kill %1 2>/dev/null || true; rm -rf "$dir"' EXIT
url=http://127.0.0.1:18691
fail() { echo "FAIL: $1"; sed -e 's/<[^>]*>/ /g' "$dir/r" 2>/dev/null | tr -s ' \n' ' ' | tail -c 900; exit 1; }
page() { curl -s -m 20 -H 'Accept: text/html' "$@"; }
rpc() { curl -s -m 20 -H 'Content-Type: application/json' -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":$2}" $url; }
text() { sed -e 's/<[^>]*>/ /g' "$1" | tr -s ' \n' ' '; }
value() { grep -oE "\"$1\":\"0x[0-9a-f]+\"" | head -n 1 | cut -d'"' -f4; }
for _ in $(seq 60); do grep -q "control this node" "$dir/log" && break; sleep 0.5; done
own=$(sed -n 's/^control this node: //p' "$dir/log")
a=$(rpc eth_accounts '[]' | grep -oE '0x[0-9a-f]{40}' | sed -n 5p)

# Waits until a block has the transaction, and says whether it worked.
wait_for() {
    for _ in $(seq 60); do
        rpc eth_getTransactionReceipt "[\"$1\"]" >"$dir/receipt"
        grep -q '"status":"0x1"' "$dir/receipt" && return 0
        grep -q '"status":"0x0"' "$dir/receipt" && return 1
        sleep 0.3
    done
    return 1
}
sent() { rpc eth_sendTransaction "[$1]" | grep -oE '0x[0-9a-f]{64}'; }
# Posts a form as the page of its review does, and waits for the transaction.
hidden() { grep -oE '<input type="hidden"[^>]*>' "$dir/r" | sed -E 's/.*name="([^"]*)" value="([^"]*)".*/\1=\2/'; }
confirm() {
    local fields=()
    while IFS= read -r f; do fields+=(--data-urlencode "$f"); done < <(hidden)
    local to
    to=$(page "${fields[@]}" -o /dev/null -w '%{redirect_url}' "$own/swap$1")
    local hash
    hash=$(grep -oE '0x[0-9a-f]{64}' <<<"$to") || { echo "$to"; fail "swap$1 was not sent"; }
    wait_for "$hash" || fail "swap$1 failed on the chain"
}
review() { local to=$1; shift; page "$@" "$own/swap$to" >"$dir/r"; grep -qE "<h1>(Confirm swap|Confirm liquidity|Take out liquidity|Collect fees)</h1>" "$dir/r" && grep -q 'name="sure" value="yes"' "$dir/r" || { page "$@" -o /dev/null -w '%{redirect_url}\n' "$own/swap$to"; fail "no review of swap$to"; }; }
# What the page says about a form that can't be sent
problem() { local to=$1; shift; page "$@" -o /dev/null -w '%{redirect_url}' "$own/swap$to"; }

# A token that anybody gets for YIN: the wrapped YIN's code at another address
code=$(rpc eth_getCode '["0x0000000000000000000000000000000000000949","latest"]' | grep -oE '0x[0-9a-f]+' | tail -n 1)
size=$(printf '%04x' $(((${#code} - 2) / 2)))
wait_for "$(sent "{\"from\":\"$a\",\"data\":\"0x61${size}80600a5f395ff3${code:2}\"}")" || fail "making a token"
token=$(value contractAddress <"$dir/receipt")
wait_for "$(sent "{\"from\":\"$a\",\"to\":\"$token\",\"value\":\"0x3635c9adc5dea00000\"}")" || fail "getting tokens"
page $url/swap | grep -q "There are no pools yet" || fail "a chain without pools"

# Symmetrical liquidity: a new pool needs both amounts
base=(-d "from=$a" -d with=YIN -d "token=$token" -d slip=50)
page "${base[@]}" -d kind=symmetrical -d a=100 -o /dev/null -w '%{redirect_url}' "$own/swap/add" | grep -q "problem=This%20pool%20is%20new" || fail "a new pool from one amount"
review /add "${base[@]}" -d kind=symmetrical -d a=100 -d b=200
text "$dir/r" | grep -q "You set the first price" || fail "no warning about the first price"
text "$dir/r" | grep -q "not-YIN: $token" || fail "a token with YIN's name looks like YIN"
confirm /add
# With a price, one amount is enough
review /add "${base[@]}" -d kind=symmetrical -d b=20
text "$dir/r" | grep -q "You add YIN ~10 You add not-YIN ~20 " || fail "the other amount is wrong"
confirm /add
echo "symmetrical: a pool begins with both amounts, and takes more by one"

# Asymmetrical liquidity between two prices
review /add "${base[@]}" -d kind=asymmetrical -d fee=3000 -d a=50 -d price=0.5 -d low=0.25 -d high=1
text "$dir/r" | grep -q "Works From 0.25.* to 1.* YIN for 1 not-YIN" || fail "the prices are wrong"
confirm /add
review /add "${base[@]}" -d kind=asymmetrical -d fee=3000 -d b=10 -d low=0.7 -d high=1
text "$dir/r" | grep -q "The price is outside of these two now" || fail "no warning about prices that are elsewhere"
page "${base[@]}" -d kind=asymmetrical -d fee=3000 -d a=10 -d low=0.7 -d high=1 -o /dev/null -w '%{redirect_url}' "$own/swap/add" | grep -q "takes%20only" || fail "the wrong token above the price"
rpc yin_pools '[]' >"$dir/r"
grep -q '"kind":"symmetrical"' "$dir/r" && grep -q '"kind":"asymmetrical"' "$dir/r" || fail "yin_pools lacks a pool"
echo "asymmetrical: between two prices, and with a warning when the price is elsewhere"

# Swaps through both, each time with a part that burns
burned() { rpc yin_exchange '[]' | value burned; }
[ "$(burned)" = 0x0 ] || fail "something burned before the first swap"
swap=(-d "from=$a" -d give=YIN -d "get=$token" -d slip=100)
page -G -d give=YIN -d "get=$token" -d pay=30 $url/swap >"$dir/r"
text "$dir/r" | grep -qE "1 not-YIN = 0.5[0-9]* YIN .*You get at least [0-9.]+ not-YIN" || fail "no price for everybody"
review "" "${swap[@]}" -d pay=30
text "$dir/r" | grep -qE "[0-9]+%: YIN → not-YIN \( ?symmetrical 0.29% ?\)" || fail "a large swap goes only one way"
text "$dir/r" | grep -qE "[0-9]+%: YIN → not-YIN \( ?asymmetrical 0.3% ?\)" || fail "a large swap goes only one way"
confirm ""
one=$(burned)
[ "$one" != 0x0 ] || fail "a swap burned nothing"
block=$(value blockNumber <"$dir/receipt")
page "$url/block/$((block))" >"$dir/r"
text "$dir/r" | grep -q "YIN from swaps and memes" || fail "the block doesn't say what burned"
review "" -d "from=$a" -d "give=$token" -d get=YIN -d receive=5 -d slip=100
text "$dir/r" | grep -qE "You pay not-YIN ~[0-9.]+ You receive YIN 5 " || fail "no swap for an exact amount"
confirm ""
[ "$(burned)" != "$one" ] || fail "a swap for YIN burned nothing"
hash=$(value transactionHash <"$dir/receipt")
page "$url/tx/$hash" >"$dir/r"
text "$dir/r" | grep -qE "Swaps At most .* not-YIN for 5 YIN" || fail "the explorer doesn't explain a swap"
[ "$(rpc eth_getBalance '["0x0000000000000000000000000000000000000948","latest"]' | value result)" = 0x0 ] || fail "burned coins are still there"
page -d "from=$a" -d "give=$token" -d get=YIN -d pay=5000 -o /dev/null -w '%{redirect_url}' "$own/swap" | grep -q "problem=The%20account%20has" || fail "a swap without the coins for it"
# A limit that is not met any more
fields=("${swap[@]}" -d pay=1 -d sure=yes -d limit=9000000000000000000)
page "${fields[@]}" -o /dev/null -w '%{redirect_url}' "$own/swap" | grep -q "moved%20more" || fail "a swap at a worse price than agreed"
echo "swaps: through both kinds at once, and every one burns YIN"

# An agent gets the calls ready to send, and the limit holds
rpc yin_quoteSwap "[\"YIN\",\"$token\",\"1000000000000000000\",\"in\",\"$a\"]" >"$dir/r"
call=$(grep -oE '\{"to":"0x[0-9a-f]*","value":"0x[0-9a-f]*","data":"0x[0-9a-f]*"\}' "$dir/r")
wait_for "$(sent "{\"from\":\"$a\",${call:1}")" || fail "the call from yin_quoteSwap"

# Fees, and everything back
page "$own/swap/liquidity" >"$dir/r"
text "$dir/r" | grep -q "State Earns Fees so far" || fail "the position isn't in use"
text "$dir/r" | grep -q "Part of the pool" || fail "the symmetrical liquidity isn't there"
rpc yin_liquidity "[\"$a\"]" | grep -q '"position":"0x1"' || fail "yin_liquidity lacks the position"
review /take -d "from=$a" -d which=1 -d part=0
confirm /take
review /add -d "from=$a" -d id=1 -d a=5 -d slip=50
confirm /add
review /take -d "from=$a" -d which=1 -d part=100
confirm /take
pool=$(rpc yin_pools '[]' | grep -oE '"pool":"0x[0-9a-f]*","kind":"symmetrical"' | cut -d'"' -f4)
page "$url/swap/pool/$pool" >"$dir/r"
text "$dir/r" | grep -q "0.22% for the liquidity, and 0.07% burns" || fail "the pool has no page"
review /take -d "from=$a" -d "which=$pool" -d part=50
confirm /take
review /take -d "from=$a" -d "which=$pool" -d part=100
confirm /take
page "$own/swap/liquidity" | grep -q "None of your accounts has any" || fail "liquidity is left"
echo "liquidity: fees, more, a half and all of it come back"
[ "$(page -o /dev/null -w '%{http_code}' $url/swap/add)" = 404 ] || fail "everybody sees the owner's forms"
[ "$(page -o /dev/null -w '%{http_code}' $url/swap/pool/0x00000000000000000000000000000000000000aa)" = 404 ] || fail "a pool that isn't there"
