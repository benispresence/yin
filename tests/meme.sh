#!/usr/bin/env bash
# Runs a local chain for about a minute, on which a round of the battle of the
# memes takes 42 seconds, and uses "Meme" on the owner's pages: creating memes
# with and without a picture, committing YIN, a launch, what it leaves in the
# pool, taking YIN back, and pictures for other tokens. A second node has to end
# up with the same chain and the same pictures.
set -euo pipefail
yin=${YIN:-$(dirname "$0")/../target/release/yin}
dir=$(mktemp -d)
"$yin" run --dev --slot 1 --day 3 --rpc 127.0.0.1:18695 --p2p 127.0.0.1:31695 --quiet >"$dir/log" 2>&1 &
"$yin" run --dev --slot 1 --day 3 --threads 0 --run-validators none --rpc 127.0.0.1:18696 --p2p 127.0.0.1:31696 --peer 127.0.0.1:31695 --quiet >"$dir/log2" 2>&1 &
trap 'kill %1 %2 2>/dev/null || true; rm -rf "$dir"' EXIT
url=http://127.0.0.1:18695
other=http://127.0.0.1:18696
fail() { echo "FAIL: $1"; sed -e 's/<[^>]*>/ /g' "$dir/r" 2>/dev/null | tr -s ' \n' ' ' | tail -c 900; exit 1; }
page() { curl -s -m 20 -H 'Accept: text/html' "$@"; }
rpc() { curl -s -m 20 -H 'Content-Type: application/json' -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":$2}" "${3:-$url}"; }
text() { sed -e 's/<[^>]*>/ /g' "$1" | tr -s ' \n' ' '; }
has() { text "$dir/r" | grep -qE "$1"; }
value() { grep -oE "\"$1\":\"0x[0-9a-f]+\"" | head -n 1 | cut -d'"' -f4; }
for _ in $(seq 60); do grep -q "control this node" "$dir/log" && break; sleep 0.5; done
own=$(sed -n 's/^control this node: //p' "$dir/log")
accounts=($(rpc eth_accounts '[]' | grep -oE '0x[0-9a-f]{40}'))
a=${accounts[1]} b=${accounts[2]} c=${accounts[3]}

wait_for() {
    for _ in $(seq 100); do
        rpc eth_getTransactionReceipt "[\"$1\"]" >"$dir/receipt"
        grep -q '"status":"0x1"' "$dir/receipt" && return 0
        grep -q '"status":"0x0"' "$dir/receipt" && return 1
        sleep 0.2
    done
    return 1
}
sent() { rpc eth_sendTransaction "[$1]" | grep -oE '0x[0-9a-f]{64}'; }
# Posts a form as the page of its review does, and waits for the transaction.
hidden() { grep -oE '<input type="hidden"[^>]*>' "$dir/r" | sed -E 's/.*name="([^"]*)" value="([^"]*)".*/\1=\2/' | sed -e 's/&lt;/</g' -e 's/&gt;/>/g' -e 's/&quot;/"/g' -e "s/&#39;/'/g" -e 's/&amp;/\&/g'; }
confirm() {
    local fields=() to hash
    while IFS= read -r f; do fields+=(--data-urlencode "$f"); done < <(hidden)
    to=$(page "${fields[@]}" -o /dev/null -w '%{redirect_url}' "$own/meme/$1")
    hash=$(grep -oE 'sent=0x[0-9a-f]{64}' <<<"$to" | cut -d= -f2) || { echo "$to"; fail "meme/$1 was not sent"; }
    wait_for "$hash" || fail "meme/$1 failed on the chain"
    page "$to" >"$dir/r"
}
review() { local to=$1; shift; page "$@" "$own/meme/$to" >"$dir/r"; grep -q 'name="sure" value="yes"' "$dir/r" || { page "$@" -o /dev/null -w '%{redirect_url}\n' "$own/meme/$to"; fail "no review of meme/$to"; }; }
problem() { local to=$1; shift; page "$@" -o /dev/null -w '%{redirect_url}' "$own/meme/$to"; }

page $url/meme >"$dir/r"
has "No meme yet" || fail "a chain without memes"

# Pictures: only the real ones, and not too large
printf '\x89PNG\r\n\x1a\nnot much of a picture\r\n--\r\nbut with odd lines' >"$dir/one.png"
printf 'GIF89a another one' >"$dir/two.gif"
printf '<svg xmlns="http://www.w3.org/2000/svg"><script>1</script></svg>' >"$dir/bad.svg"
{ cat "$dir/one.png"; head -c 262144 /dev/zero; } >"$dir/large.png"
form=(--form-string "from=$a" --form-string "name=First & <Best>" --form-string symbol=ONE --form-string "about=Says \"hello\"" --form-string link=https://example.org/one --form-string pay=5)
problem new "${form[@]}" -F "picture=@$dir/bad.svg" | grep -q "problem=The%20picture%20doesn%27t%20work" || fail "an SVG as a picture"
problem new "${form[@]}" -F "picture=@$dir/large.png" | grep -q "too%20large" || fail "a picture that is too large"
problem new -d "from=$a" -d name=X -d symbol=X -d pay=0.5 | grep -q "at%20least%201%20YIN" || fail "a meme with too little YIN"
problem new -d "from=$a" -d name=X -d symbol=no-no -d pay=1 | grep -q "letters%20or%20digits" || fail "a symbol with a dash"
problem new -d "from=$a" -d name=X -d symbol=X -d link=http://example.org -d pay=1 | grep -q "begin%20with%20https" || fail "a link without https"

# A meme with a picture, without any script
review new "${form[@]}" -F "picture=@$dir/one.png"
has "First &amp; &lt;Best&gt; ONE" || fail "the review lacks the name"
cid=$(grep -oE 'ipfs://bafkrei[a-z2-7]+' "$dir/r" | head -n 1 | cut -c8-)
[ "$(sha256sum "$dir/one.png" 2>/dev/null | cut -d' ' -f1 || shasum -a 256 "$dir/one.png" | cut -d' ' -f1)" = "$(rpc yin_addImage "[\"0x$(xxd -p "$dir/one.png" | tr -d '\n')\"]" | value file | cut -c3-)" ] || fail "the file's hash"
confirm new
has "Done. First &amp; &lt;Best&gt; is in the battle." || fail "no word of the new meme"
page $url/meme/1 >"$dir/r"
has "5 YIN from 1 person" && grep -q "ipfs://$cid" "$dir/r" || fail "the meme's page"
echo "creating: with a picture, and wrong ones are refused"

# Another one takes the lead
review new -d "from=$b" -d name=Second -d symbol=TWO -d pay=7
confirm new
page $url/meme | tr -d '\n' >"$dir/r"
has "Leads round 1 Second TWO 7 YIN from 1 person" || fail "the wrong leader"
problem 1 -d "from=$c" -d act=back -d pay=1 | grep -q "problem=YIN%20can%20only" || fail "taking back during the round"
review 1 -d "from=$c" -d pay=15
has "If it launched now you get 375 000 000 ONE|If it launched now you get 375.000.000 ONE" || fail "what 15 of 20 YIN get"
confirm 1
has "Done. You committed 15 YIN to First" || fail "no word of the YIN"
page $url/meme | tr -d '\n' >"$dir/r"
has "Leads round 1 First &amp; &lt;Best&gt; ONE 20 YIN from 2 people" || fail "15 more YIN don't lead"
echo "committing: the most YIN leads"

# The round ends, and the node launches it
for _ in $(seq 200); do rpc yin_meme '["0x1"]' >"$dir/m"; grep -q '"launched":"0x' "$dir/m" && break; sleep 0.25; done
grep -q '"launched":"0x' "$dir/m" || fail "nothing launched"
token=$(value token <"$dir/m")
rpc yin_pools "[\"$token\"]" >"$dir/p"
grep -q '"kind":"symmetrical"' "$dir/p" || fail "no pool after the launch"
rpc yin_quoteSwap "[\"$token\",\"YIN\",\"0xde0b6b3a7640000\"]" | grep -q '"got":"0x' || fail "the token can't be swapped"
page $url/meme/launched | tr -d '\n' >"$dir/r"
has "First &amp; &lt;Best&gt; ONE .*20 YIN" || fail "the list of launched memes"
page "$url/swap?give=YIN&get=$token&pay=1" >"$dir/r"
grep -q "/ipfs/$cid" "$dir/r" || fail "Swap doesn't show the picture"
block=$(grep -oE '"launched":"0x[0-9a-f]+"' "$dir/m" | cut -d'"' -f4)
number=$(rpc eth_blockNumber '[]' | value result)
for n in $(seq $((number)) -1 1); do
    [ "$(rpc eth_getBlockByNumber "[\"$(printf '0x%x' "$n")\",false]" | value timestamp)" = "$block" ] && break
done
page "$url/block/$n" >"$dir/r"
has "Launched First &amp; &lt;Best&gt; ?, which had the most YIN" || fail "the block doesn't tell of the launch"
echo "launch: by itself, with a pool on Swap and the picture there"

# The other one's YIN can come back
page "$own/meme/yours" >"$dir/r"
has "YIN can be taken back" && has "Take back" || fail "no way to take YIN back"
review 2 -d "from=$b" -d act=back -d pay=2
confirm 2
has "Done. You have 2 YIN back from Second" || fail "no word of the YIN that came back"
rpc yin_memes "[\"mine\",\"$b\"]" | grep -q '"committed":"0x4563918244f40000"' || fail "not 5 YIN left"
problem 2 -d "from=$b" -d act=back -d pay=6 | grep -q "problem=" || fail "taking back too much"
problem 1 -d "from=$c" -d pay=1 | grep -q "problem=" || fail "committing to a launched meme"
echo "taking back: from the meme that didn't launch"

# Pictures of other tokens
code=$(rpc eth_getCode '["0x0000000000000000000000000000000000000949","latest"]' | grep -oE '0x[0-9a-f]+' | tail -n 1)
size=$(printf '%04x' $(((${#code} - 2) / 2)))
wait_for "$(sent "{\"from\":\"$a\",\"data\":\"0x61${size}80600a5f395ff3${code:2}\"}")" || fail "making a token"
made=$(value contractAddress <"$dir/receipt")
two=$(rpc yin_addImage "[\"0x$(xxd -p "$dir/two.gif" | tr -d '\n')\"]" | grep -oE 'bafkrei[a-z2-7]+' | head -n 1)
review picture -d "from=$c" -d "token=$made" -d "image=$cid"
has "Price 1 YIN, which burns" || fail "a stranger's picture is free"
confirm picture
has "Done. The token has its picture." || fail "no word of the picture"
problem picture -d "from=$b" -d "token=$made" -d "image=$two" | grep -q "It%20has%20a%20picture%20already" || fail "a second stranger's picture"
review picture -d "from=$a" -d "token=$made" -d "image=$two"
has "This is final" || fail "no warning that it is final"
confirm picture
rpc yin_image "[\"$made\"]" >"$dir/r"
grep -q "ipfs://$two" "$dir/r" && grep -q '"isFinal":true' "$dir/r" || fail "the creator's picture"
problem picture -d "from=$a" -d "token=$made" -d "image=$cid" | grep -q "that%20is%20final" || fail "a creator changes it twice"
echo "pictures: anybody can be the first for 1 YIN, and the creator has the last word"

# The other node gets a picture once somebody looks at it and the chain names it
# for that token, and gives the files out as IPFS gateways do
[ "$(curl -s -m 5 -o /dev/null -w '%{http_code}' "$other/ipfs/$two")" = 404 ] || fail "the other node has a picture that nobody looked at"
for _ in $(seq 60); do curl -s -m 5 -o "$dir/got" "$other/ipfs/$two?or=$made"; cmp -s "$dir/got" "$dir/two.gif" && break; sleep 0.5; done
cmp "$dir/got" "$dir/two.gif" || fail "the other node lacks a picture"
curl -s -m 5 -D "$dir/r" -o "$dir/got" "$url/ipfs/$cid"
cmp "$dir/got" "$dir/one.png" && grep -qi "content-type: image/png" "$dir/r" && grep -qi "sandbox" "$dir/r" || fail "a picture at /ipfs/"
[ "$(curl -s -m 5 -o /dev/null -w '%{http_code}' "$other/ipfs/bafkreifzjut3te2nhyekklss27nh3k72ysco7y32koao5eei66wof36n5e")" = 404 ] || fail "a file that nobody has"
curl -s -m 5 "$other/ipfs/bafkreifzjut3te2nhyekklss27nh3k72ysco7y32koao5eei66wof36n5e?or=$made" | grep -q "<svg xmlns" || fail "no drawing in place of a missing picture"
for _ in $(seq 40); do
    h=$(rpc eth_getBlockByNumber "[\"latest\",false]" "$other" | value number)
    [ "$(rpc eth_getBlockByNumber "[\"$h\",false]" | value hash)" = "$(rpc eth_getBlockByNumber "[\"$h\",false]" "$other" | value hash)" ] && ok=1 && break
    sleep 0.3
done
[ "${ok:-}" = 1 ] || fail "the nodes don't agree"
rpc yin_meme '["0x1"]' "$other" | grep -q '"launched":"0x' || fail "the other node knows no launch"
echo "nodes: the other one has the same chain and the pictures"
echo ok
