#!/usr/bin/env bash
# Runs a local chain for about half a minute and looks after the picture of a meme
# on the owner's pages: an upload that outlives a restart, another picture before the
# launch and none after it, a file that was lost and comes back, a second node that
# keeps what it looks at and gives it to others once the first one is gone, and the
# choices for the picture storage.
set -euo pipefail
yin=${YIN:-$(dirname "$0")/../target/release/yin}
dir=$(mktemp -d)
pids=()
trap 'kill "${pids[@]}" 2>/dev/null || true; rm -rf "$dir"' EXIT
fail() { echo "FAIL: $1"; text "$dir/r" 2>/dev/null | tail -c 900; exit 1; }
text() { sed -e 's/<[^>]*>/ /g' "$1" | tr -s ' \n' ' '; }
has() { text "$dir/r" | grep -qE "$1"; }
page() { curl -s -m 20 -H 'Accept: text/html' "$@"; }
rpc() { curl -s -m 20 -H 'Content-Type: application/json' -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":$2}" "$3"; }
code() { curl -s -m 5 -o /dev/null -w '%{http_code}' "$1"; }
# Starts a node: its number, and the options that only it has
start() {
    local n=$1; shift
    "$yin" run --dev --slot 1 --day 4 --data "$dir/$n" --rpc 127.0.0.1:1870"$n" --p2p 127.0.0.1:3170"$n" --quiet "$@" >"$dir/log$n" 2>&1 &
    pids[n]=$!
    for _ in $(seq 60); do grep -q "control this node" "$dir/log$n" && return; sleep 0.25; done
    cat "$dir/log$n"; fail "node $n doesn't start"
}
stop() { kill "${pids[$1]}"; wait "${pids[$1]}" 2>/dev/null || true; }
own() { sed -n 's/^control this node: //p' "$dir/log$1"; }
hidden() { grep -oE '<input type="hidden"[^>]*>' "$dir/r" | sed -E 's/.*name="([^"]*)" value="([^"]*)".*/\1=\2/' | sed -e 's/&lt;/</g' -e 's/&gt;/>/g' -e 's/&quot;/"/g' -e "s/&#39;/'/g" -e 's/&amp;/\&/g'; }
# Sends the form of a review on node 1, and waits until the chain has it.
confirm() {
    local fields=() to hash
    while IFS= read -r f; do fields+=(--data-urlencode "$f"); done < <(hidden)
    to=$(page "${fields[@]}" -o /dev/null -w '%{redirect_url}' "$(own 1)/meme/$1")
    hash=$(grep -oE 'sent=0x[0-9a-f]{64}' <<<"$to" | cut -d= -f2) || { echo "$to"; fail "meme/$1 was not sent"; }
    for _ in $(seq 60); do rpc eth_getTransactionReceipt "[\"$hash\"]" "$one" >"$dir/receipt"; grep -q '"status"' "$dir/receipt" && break; sleep 0.2; done
    grep -q '"status":"0x1"' "$dir/receipt" || fail "meme/$1 failed on the chain"
    page "$to" >"$dir/r"
}
review() { local to=$1; shift; page "$@" "$(own 1)/meme/$to" >"$dir/r"; grep -q 'name="sure" value="yes"' "$dir/r" || { page "$@" -o /dev/null -w '%{redirect_url}\n' "$(own 1)/meme/$to"; fail "no review of meme/$to"; }; }
problem() { local to=$1; shift; page "$@" -o /dev/null -w '%{redirect_url}' "$(own 1)/meme/$to"; }
upload() { rpc yin_addImage "[\"0x$(xxd -p "$1" | tr -d '\n')\"]" "$2" | grep -oE 'bafkrei[a-z2-7]+' | head -n 1; }
one=http://127.0.0.1:18701 two=http://127.0.0.1:18702 three=http://127.0.0.1:18703
for n in 1 2 3; do printf '\x89PNG\r\n\x1a\npicture number %s' "$n" >"$dir/$n.png"; done

# An upload is on the disk before the chain names it
start 1
a=$(rpc eth_accounts '[]' $one | grep -oE '0x[0-9a-f]{40}' | sed -n 2p)
first=$(upload "$dir/1.png" $one)
[ -f "$dir/1/images/waiting/$first" ] || fail "the upload isn't on the disk"
stop 1
start 1
[ "$(code "$one/ipfs/$first")" = 200 ] || fail "a restart lost the upload"
echo "uploading: a picture outlives a restart"

# It stays once a meme has it
review new -d "from=$a" -d "name=Keeper" -d "symbol=KEEP" -d "pay=5" -d "image=$first"
confirm new
token=$(rpc yin_meme '["0x1"]' $one | grep -oE '"token":"0x[0-9a-f]{40}"' | cut -d'"' -f4)
for _ in $(seq 20); do [ -f "$dir/1/images/$first" ] && break; sleep 0.25; done
[ -f "$dir/1/images/$first" ] && [ ! -f "$dir/1/images/waiting/$first" ] || fail "the node doesn't keep the picture"
page "$(own 1)/meme/1" >"$dir/r"
has "This node keeps it" && has "Change it" || fail "the page doesn't say who has the picture"

# Another picture, and the contract for it comes along
second=$(upload "$dir/2.png" $one)
page "$(own 1)/meme/picture?from=$a&token=$token&image=$second" >"$dir/r"
has "You can change it until the meme launches" || fail "no word that it can change"
review picture -d "from=$a" -d "token=$token" -d "image=$second"
has "Puts the contract for new pictures on the chain" || fail "no word of the contract"
confirm picture
has "Done. Keeper \(KEEP\) has its new picture" || fail "no word of the new picture"
for _ in $(seq 20); do rpc yin_image "[\"$token\"]" $one >"$dir/r"; grep -q '"isKept":true' "$dir/r" && break; sleep 0.25; done
grep -q "ipfs://$second" "$dir/r" && grep -q '"isFinal":false' "$dir/r" && grep -q '"isKept":true' "$dir/r" || fail "the new picture"
# Once more, and the contract is there already
third=$(upload "$dir/3.png" $one)
review picture -d "from=$a" -d "token=$token" -d "image=$third"
has "Puts the contract" && fail "the contract comes twice"
confirm picture
rpc yin_meme '["0x1"]' $one | grep -q "ipfs://$third" || fail "the third picture"
b=$(rpc eth_accounts '[]' $one | grep -oE '0x[0-9a-f]{40}' | sed -n 3p)
problem picture -d "from=$b" -d "token=$token" -d "image=$first" | grep -q "only%20its%20creator" || fail "somebody else changes the picture"
echo "changing: as often as the creator likes, and only they can"

# Its file gets lost, and whoever has it can add it again
stop 1
rm "$dir/1/images/$third"
start 1
[ "$(code "$one/ipfs/$third")" = 404 ] || fail "the file is still there"
page "$(own 1)/meme/1" >"$dir/r"
has "Nobody has given it to this node so far" && has "Add the file" || fail "the page doesn't say that the picture is missing"
for _ in $(seq 20); do [ "$(upload "$dir/3.png" $one)" = "$third" ] && [ -f "$dir/1/images/$third" ] && break; sleep 0.25; done
[ -f "$dir/1/images/$third" ] || fail "the file isn't back"
page "$(own 1)/meme/picture?from=$a&token=$token&image=$third" >"$dir/r"
has "This is its picture" && has "Nothing more to do" || fail "the page wants a transaction for the same file"
echo "missing: whoever has the file can add it again, for free"

# A second node that keeps what it looks at, and a third that only gets it from there
start 2 --threads 0 --run-validators none --peer 127.0.0.1:31701 --share-images 1
start 3 --threads 0 --run-validators none --peer 127.0.0.1:31702
for _ in $(seq 80); do curl -s -m 5 -o "$dir/got" "$two/ipfs/$third?or=$token"; cmp -s "$dir/got" "$dir/3.png" && break; sleep 0.25; done
cmp "$dir/got" "$dir/3.png" || fail "the second node doesn't get the picture"
[ -f "$dir/2/images/others/$third" ] || fail "the second node doesn't keep the picture"
for _ in $(seq 80); do rpc yin_image "[\"$token\"]" $three | grep -q "$third" && break; sleep 0.25; done
stop 1
[ "$(code "$three/ipfs/$third")" = 404 ] || fail "the third node has the picture already"
for _ in $(seq 60); do curl -s -m 5 -o "$dir/got" "$three/ipfs/$third?or=$token"; cmp -s "$dir/got" "$dir/3.png" && break; sleep 0.25; done
cmp "$dir/got" "$dir/3.png" || fail "the second node doesn't give the picture to the third"
[ ! -e "$dir/3/images/others" ] || fail "the third node keeps pictures without being asked to"
echo "sharing: it stays there when its creator's node is gone"

# The choices for the picture storage, which a restart keeps
choose() { page -o /dev/null -d "keep=$1" -d "room=${2:-}" "$(own 3)/network/pictures"; page "$(own 3)/network" >"$dir/r"; }
choose all 7
grep -q 'value="all" checked' "$dir/r" && grep -q 'name="room"[^>]*value="7"' "$dir/r" || fail "choosing to keep what one looks at"
curl -s -m 5 -o /dev/null "$three/ipfs/$third?or=$token"
[ -f "$dir/3/images/others/$third" ] || fail "the third node doesn't keep the picture"
choose off
grep -q 'value="off" checked' "$dir/r" || fail "turning the storage off"
[ -z "$(upload "$dir/1.png" $three)" ] || fail "an upload without the storage"
page "$(own 3)/meme/new" >"$dir/r"
has "Pictures need the picture storage of a node, and it is off here" && grep -q 'network#pictures' "$dir/r" || fail "no word that the storage is off"
stop 3
start 3 --threads 0 --run-validators none --peer 127.0.0.1:31702
page "$(own 3)/network" >"$dir/r"
grep -q 'value="off" checked' "$dir/r" || fail "a restart forgets the choice"
choose own
[ -n "$(upload "$dir/1.png" $three)" ] && [ "$(code "$three/ipfs/$third")" = 404 ] || fail "only the own pictures"
echo "choosing: off, the own ones, or also what one looks at"
echo ok
