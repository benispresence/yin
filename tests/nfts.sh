#!/usr/bin/env bash
# Runs a local chain for about a minute and uses "Names" and "NFTs" on the
# owner's pages: registering names, sending to them, a collection with elements,
# its sale, the market with its offers, stakes that are sold, and profile
# pictures. YIN has to burn with every fee. A second node has to show the same
# pictures without keeping any of them on its disk.
set -euo pipefail
yin=${YIN:-$(dirname "$0")/../target/release/yin}
photo=$(cd "$(dirname "$0")" && pwd)/vectors/photo.jpg
dir=$(mktemp -d)
mkdir "$dir/a" "$dir/b"
"$yin" run --dev --slot 1 --day 20 --data "$dir/a" --rpc 127.0.0.1:18697 --p2p 127.0.0.1:31697 --quiet >"$dir/log" 2>&1 &
"$yin" run --dev --slot 1 --day 20 --data "$dir/b" --threads 0 --run-validators none --rpc 127.0.0.1:18698 --p2p 127.0.0.1:31698 --peer 127.0.0.1:31697 --quiet >"$dir/log2" 2>&1 &
trap 'kill %1 %2 2>/dev/null || true; rm -rf "$dir"' EXIT
url=http://127.0.0.1:18697
other=http://127.0.0.1:18698
fail() { echo "FAIL: $1"; sed -e 's/<[^>]*>/ /g' "$dir/r" 2>/dev/null | tr -s ' \n' ' ' | tail -c 900; exit 1; }
page() { curl -s -m 20 -H 'Accept: text/html' "$@"; }
rpc() { curl -s -m 20 -H 'Content-Type: application/json' -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":$2}" "${3:-$url}"; }
text() { sed -e 's/<[^>]*>/ /g' "$1" | tr -s ' \n' ' '; }
has() { text "$dir/r" | grep -E "$1" >/dev/null; }
see() { page "$1" >"$dir/r"; }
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
# Fills in a form, answers its question with yes, and waits for the transaction.
hidden() { grep -oE '<input type="hidden"[^>]*>' "$dir/r" | sed -E 's/.*name="([^"]*)" value="([^"]*)".*/\1=\2/' | sed -e 's/&lt;/</g' -e 's/&gt;/>/g' -e 's/&quot;/"/g' -e "s/&#39;/'/g" -e 's/&amp;/\&/g'; }
ask() {
    local to=$1; shift
    page "$@" "$own/$to" >"$dir/r"
    grep -q 'name="sure" value="yes"' "$dir/r" || { page "$@" -o /dev/null -w '%{redirect_url}\n' "$own/$to"; fail "no question about $to"; }
}
yes() {
    local fields=() to hash f
    while IFS= read -r f; do fields+=(--data-urlencode "$f"); done < <(hidden)
    to=$(page "${fields[@]}" -o /dev/null -w '%{redirect_url}' "$own/$1")
    hash=$(grep -oE 'sent=0x[0-9a-f]{64}' <<<"$to" | cut -d= -f2) || { echo "$to"; fail "$1 was not sent"; }
    wait_for "$hash" || fail "$1 failed on the chain"
    page "$to" >"$dir/r"
}
does() { ask "$@"; yes "$1"; }
problem() { local to=$1; shift; page "$@" -o /dev/null -w '%{redirect_url}' "$own/$to"; }
# All the YIN that fees have burned, in thousandths, once the next block has done it
burned() {
    local n; n=$(rpc eth_blockNumber '[]')
    for _ in $(seq 40); do [ "$(rpc eth_blockNumber '[]')" = "$n" ] || break; sleep 0.2; done
    python3 -c 'import sys; print(int(sys.argv[1], 16) // 10**15)' "$(rpc yin_exchange '[]' | grep -oE '"burned":"0x[0-9a-f]+"' | cut -d'"' -f4)"
}
burns() { local now; now=$(burned); [ $((now - before)) -eq "$1" ] || fail "$2 burned $((now - before)) instead of $1 thousandths"; before=$now; }

# Names
see "$url/names?q=Alice"; has "Free" || fail "a free name"; has "1 YIN, which burns" || fail "the price of a name"
see "$url/names?q=abc&years=2"; has "200 YIN, which burns" || fail "the price of a short name"
see "$url/names?q=-no-"; has "Free" && fail "a name with hyphens at its ends"
before=$(burned)
does names -d "from=$a" -d q=Alice.yin -d years=2
burns 2000 "a name"
has "alice.yin is yours" || fail "a new name"
problem names -d "from=$b" -d q=alice | grep -q "is%20taken" || fail "a name that is taken"
see "$url/address/$a"; has "alice.yin" || fail "the name of an address"
[ "$(page -o /dev/null -w '%{redirect_url}' "$url/search?q=alice.yin")" = "$url/address/$a" ] || fail "searching for a name"
[ "$(page -o /dev/null -w '%{redirect_url}' "$url/search?q=nobody")" = "$url/names?q=nobody" ] || fail "searching for a free name"
names=0x0000000000000000000000000000000000000951
ask send -d "from=$b" -d to=alice.yin -d amount=3
grep -qi "$a" "$dir/r" || fail "sending to a name"
page "$url/nfts/$names/1" >"$dir/r"; has "alice.yin" && has "Paid until" || fail "the page of a name"
does "nfts/$names/1" -d "from=$a" -d act=target -d "to=$c"
page "$own/send" >/dev/null
ask send -d "from=$b" -d to=alice -d amount=1; grep -qi "$c" "$dir/r" || fail "a name with another address"
does "nfts/$names/1" -d "from=$a" -d act=target -d "to=$a"
does "nfts/$names/1" -d "from=$a" -d act=renew -d years=5
answers() { rpc "$1" "$2" >"$dir/r"; grep -qE "$3" "$dir/r" || { cat "$dir/r"; fail "$1 $2"; }; }
answers yin_resolveName '["Alice.yin"]' "\"isFree\":false.*\"address\":\"$a\""
answers yin_resolveName '["abcd"]' '"isFree":true.*"pricePerYear":"0x15af1d78b58c40000"'
answers yin_resolveName '["no_name"]' '"error"'
answers yin_names "[\"$a\"]" '"goesBy":"alice.yin"'
echo "ok: names"

# Three pictures with elements, as the script on the page sends them
[ "$(curl -s -o "$dir/r" -w '%{http_code}' --data-binary "@$0" "$own/nfts/upload")" = 400 ] || fail "a file that is no picture"
one=$(curl -s --data-binary "@$photo" "$own/nfts/upload")
for i in 2 3; do { cat "$photo"; printf 'more %s' $i; } >"$dir/$i.jpg"; done
two=$(curl -s --data-binary "@$dir/2.jpg" "$own/nfts/upload"); three=$(curl -s --data-binary "@$dir/3.jpg" "$own/nfts/upload")
folder=$(curl -s --data-binary "{\"pictures\":[\"$one\",\"$two\",\"$three\"],\"about\":[[[\"Fur\",\"Gold\"]],[[\"Fur\",\"Grey\"],[\"Hat\",\"Crown\"]],[[\"Fur\",\"Grey\"]]]}" "$own/nfts/pack")
[[ $folder == bafybei* ]] || fail "a folder of pictures: $folder"
new=(-d "from=$a" -d "folder=$folder" --data-urlencode "name=Idle <Cats>" -d symbol=IDLE -d about=Nothing -d pay=10 -d royalty=5 -d open=yes)
problem nfts/new -d "from=$a" -d "folder=$folder" -d name=X -d symbol=X -d royalty=11 | grep -q "0%20to%2010%25" || fail "a part of more than 10%"
before=$(burned)
does nfts/new "${new[@]}"
has "is there" || fail "a new collection"
burns 1000 "a collection"
at=$(grep -oE '/nfts/0x[0-9a-f]{40}' "$dir/r" | head -n 1 | cut -d/ -f3)
see "$url/nfts"; grep -q "$at" "$dir/r" && has "Idle &lt;Cats&gt;" && has "From 10 YIN" || fail "the list of collections"
see "$url/nfts/$at"; has "Grey \(67%\)" && has "Gold \(33%\)" || fail "how rare elements are"
see "$url/nfts/$at?e1=1&sort=rare"; [ "$(grep -o 'class="tile"' "$dir/r" | wc -l)" -eq 1 ] || fail "only pictures with one element"
see "$url/nfts/$at/2"; has "Rarity 1 of 3" && has "Crown" || fail "the rarest picture"
curl -s "$url/picture/$at/2" | cmp -s - "$dir/2.jpg" || fail "the picture of an NFT"
curl -s "$url/ipfs/$folder/3.jpg" | cmp -s - "$dir/3.jpg" || fail "a picture in its folder"
answers yin_collections '[]' "\"address\":\"$at\""
answers yin_collection "[\"$at\"]" '"supply":"0x3"'
answers yin_nft "[\"$at\",\"0x2\"]" '"Crown"'
[ "$(rpc yin_getPicture "[\"$at\",\"0x2\"]" | grep -oE '0x[0-9a-f]{100,}' | cut -c3- | xxd -r -p | shasum)" = "$(shasum <"$dir/2.jpg")" ] || fail "a picture over RPC"
echo "ok: a collection"

# Its sale, and the market
does "nfts/$at/1" -d "from=$b" -d act=first
has "#1 is yours" || fail "the first sale"
burns 100 "the first sale"
problem "nfts/$at/1" -d "from=$c" -d act=first | grep -q "possible" || fail "buying what is sold"
ask "nfts/$at/1" -d "from=$b" -d act=sell -d pay=100
has "Burns 1% of it" && has "The creator gets 5%" && has "You get 94 YIN" || fail "what a seller gets"
yes "nfts/$at/1"
see "$url/nfts/$at?show=sale&sort=price"; has "100 YIN" || fail "what is for sale"
does "nfts/$at/1" -d "from=$c" -d act=buy
burns 1000 "a sale"
see "$url/nfts/$at"; has "1 times, for 100 YIN" || fail "the sales of a collection"
does "nfts/$at/1" -d "from=$b" -d act=offer -d pay=50 -d days=3
number=$(grep -oE 'offer=[0-9]+' "$dir/r" | head -n 1 | cut -d= -f2)
answers yin_offer "[\"$(printf '0x%x' "$number")\"]" '"royaltyBps":"0x1f4"'
page "$own/nfts/$at/1?from=$c" >"$dir/r"; has "50 YIN" && has "Accept" || fail "an offer"
does "nfts/$at/1" -d "from=$c" -d act=accept -d "offer=$number"
does "nfts/$at/1" -d "from=$c" -d act=offer -d pay=7 -d days=1
number=$(grep -oE 'offer=[0-9]+' "$dir/r" | head -n 1 | cut -d= -f2)
does "nfts/$at/1" -d "from=$c" -d act=back -d "offer=$number"
does "nfts/$at/1" -d "from=$b" -d act=give -d to=alice.yin
see "$url/nfts/$at/1"; has "Owner +alice.yin|Owner +Dev|Owner .*alice" || fail "giving to a name"
does "nfts/$at/manage" -d "from=$a" -d act=give -d "to=$b" -d ids=2-3
see "$url/nfts/$at"; has "Have an owner 3" || fail "giving away the first ones"
echo "ok: the market"

# A name and a stake for sale
does "nfts/$names/1" -d "from=$a" -d act=sell -d pay=40
see "$url/nfts/names"; has "40 YIN" || fail "names for sale"
answers yin_market '[]' "\"contract\":\"$names\""
does "nfts/$names/1" -d "from=$c" -d act=buy
see "$url/address/$a"; has "alice.yin" && fail "a sold name still stands for the seller"
see "$url/address/$c"; has "alice.yin" || fail "a sold name stands for the buyer"
stakes=0x0000000000000000000000000000000000000947
own_stake() { rpc yin_stakes "[\"$1\"]" | grep -oE '"id":"0x[0-9a-f]+"' | tail -n 1 | cut -d'"' -f4; }
first=$(own_stake "$a")
page -d "from=$a" -d amount=100 -d days=30 -d sure=yes -o /dev/null -w '%{redirect_url}' "$own/stakes/start" | grep -q "done=Sent" || fail "starting a stake"
for _ in $(seq 60); do [ "$(own_stake "$a")" != "$first" ] && break; sleep 0.3; done
id=$(own_stake "$a"); [ "$id" != "$first" ] || fail "the new stake"; id=$((id))
does "nfts/$stakes/$id" -d "from=$a" -d act=sell -d pay=90
see "$url/nfts/stakes"; has "90 YIN" || fail "stakes for sale"
does "nfts/$stakes/$id" -d "from=$b" -d act=buy
rpc yin_stakes "[\"$b\"]" | grep -q "\"id\":\"$(printf '0x%x' "$id")\"" || fail "a stake that was bought"
echo "ok: names and stakes are sold"

# Profile pictures, also on the other node, which gets the files on demand
does "nfts/$at/2" -d "from=$b" -d act=show
see "$url/address/$b"; grep -q "face\" data-art src=\"/picture/$at/2\"" "$dir/r" || fail "a profile picture"
answers yin_profile "[\"$b\"]" "\"contract\":\"$at\".*\"id\":\"0x2\""
answers yin_nfts "[\"$b\"]" "\"contract\":\"$at\""
does "nfts/$at/3" -d "from=$b" -d act=show
see "$url/address/$b"; grep -q "face\" data-art src=\"/picture/$at/3\"" "$dir/r" || fail "another profile picture"
does "nfts/$at/3" -d "from=$b" -d act=give -d "to=$c"
see "$url/address/$b"; grep -q "face\"" "$dir/r" && fail "a profile picture of somebody else's"
for _ in $(seq 60); do
    curl -s "$other/picture/$at/3" -o "$dir/got"
    cmp -s "$dir/got" "$dir/3.jpg" && break
    sleep 0.5
done
cmp -s "$dir/got" "$dir/3.jpg" || fail "a picture from another node"
see "$other/nfts/$at/2"; has "Crown" || { sleep 2; see "$other/nfts/$at/2"; has "Crown" || fail "elements from another node"; }
[ -z "$(find "$dir/b" -path '*images*' -type f)" ] || { find "$dir/b" -type f; fail "a node keeps pictures of others"; }
echo "ok: profile pictures, and a node that only looks keeps nothing"
