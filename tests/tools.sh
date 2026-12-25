#!/usr/bin/env bash
# Runs a local chain for about a minute and uses it as people do: with Foundry
# through the node's accounts, with key files, and in the ways that must fail.
# Needs Foundry (cast), curl and python3.
set -euo pipefail
yin=${YIN:-$(dirname "$0")/../target/release/yin}
dir=$(mktemp -d)
"$yin" run --dev --slot 1 --rpc 127.0.0.1:18611 --p2p 127.0.0.1:31611 >"$dir/log" 2>&1 &
pid=$!
trap 'kill $pid 2>/dev/null || true; rm -rf "$dir"' EXIT
url=http://127.0.0.1:18611
export ETH_RPC_URL=$url
fail() { echo "FAIL: $1"; tail -n 5 "$dir/log"; exit 1; }
field() { python3 -c "import json,sys; print(json.load(sys.stdin).get('$1'))"; }
post() { curl -s -m 20 "$@" -H 'Content-Type: application/json'; }
for _ in $(seq 60); do cast block-number >/dev/null 2>&1 && break; sleep 0.5; done

a=$(cast rpc eth_accounts | python3 -c 'import json,sys; print(json.load(sys.stdin)[0])')
b=0x00000000000000000000000000000000000000b1
echo "account $a"

# A transfer and a contract, through the node's own account. The contract
# stores its creator, and gives it back when called.
cast send --unlocked --from "$a" "$b" --value 1ether --json >"$dir/r" || fail "transfer"
[ "$(cast balance $b)" = 1000000000000000000 ] || fail "the transfer did not arrive"
echo "transfer: status $(field status <"$dir/r"), gas $(($(field gasUsed <"$dir/r")))"
# Some tools ask for as much gas as a block has.
post $url -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"eth_sendTransaction\",\"params\":[{\"from\":\"$a\",\"to\":\"$a\",\"gas\":\"0x1c9c380\"}]}" | grep -q result || fail "a high gas limit"
sleep 2
nonce=$(cast nonce "$a")
want=$(cast compute-address "$a" --nonce "$nonce" | grep -oE '0x[0-9a-fA-F]{40}' | tail -n 1)
cast send --unlocked --from "$a" --json --create 0x335f55685f545f5260205ff3005f5260096017f3 >"$dir/r" || fail "deployment"
c=$(field contractAddress <"$dir/r")
[ "$(echo "$c" | tr A-F a-f)" = "$(echo "$want" | tr A-F a-f)" ] || fail "the contract is at $c, not at $want"
[ "$(cast call "$c" 0x)" = "0x000000000000000000000000${a#0x}" ] || fail "msg.sender is wrong"
echo "contract: at the address that Foundry predicts, gas $(($(field gasUsed <"$dir/r")))"

# Time staking is a contract like any other for Ethereum's tools.
time=0x0000000000000000000000000000000000000947
before=$(cast balance $time)
cast send --unlocked --from "$a" $time 'stakeStart(uint256)' 30 --value 100ether --json >"$dir/r" || fail "stakeStart"
[ "$(field status <"$dir/r")" = 0x1 ] || fail "stakeStart failed"
echo "time stake: gas $(($(field gasUsed <"$dir/r")))"
id=$(cast call $time 'lastId()(uint256)')
[ "$(cast call $time 'stakeIds(address,uint256,uint256)(uint256[])' "$a" 0 10)" = "[1, $id]" ] || fail "the stake is not in the list"
cast call $time 'stakeValue(uint256)(uint256,uint256,uint256)' "$id" >/dev/null || fail "stakeValue"
cast call --from $b $time 'stakeEnd(uint256)' "$id" >/dev/null 2>&1 && fail "somebody else can end a stake"
cast send --unlocked --from "$a" $time 'stakeEnd(uint256)' "$id" --json >"$dir/r" || fail "stakeEnd"
[ "$(field status <"$dir/r")" = 0x1 ] || fail "stakeEnd failed"
[ "$(cast balance $time)" = "$before" ] || echo "note: the day changed in between, so the contract has rewards or a penalty too"

# A key file of its own: receive, send, deploy, and move to a new key.
"$yin" key new "$dir/one.key" >"$dir/r"
me=$(awk '/^address/ { print $2 }' "$dir/r")
cast send --unlocked --from "$a" "$me" --value 5ether >/dev/null
"$yin" send --rpc $url --key "$dir/one.key" --to $b --value 7 >/dev/null || fail "yin send"
[ "$(cast balance $b)" = 1000000000000000007 ] || fail "yin send did not arrive"
"$yin" send --rpc $url --key "$dir/one.key" --create 0x335f55685f545f5260205ff3005f5260096017f3 >"$dir/r" || fail "yin send --create"
grep -q "^contract    0x" "$dir/r" || fail "no contract"
"$yin" key new "$dir/two.key" >/dev/null
"$yin" rotate --rpc $url --key "$dir/one.key" --new "$dir/two.key" >/dev/null || fail "yin rotate"
"$yin" send --rpc $url --key "$dir/one.key" --to $b --value 7 >/dev/null 2>&1 && fail "the old key still works"
"$yin" send --rpc $url --key "$dir/two.key" --to $b --value 7 >/dev/null || fail "the new key does not work"
[ "$(cast balance $b)" = 1000000000000000014 ] || fail "the new key's coins did not arrive"
echo "key files: sending, deploying and moving to a new key work"

# A time stake is an ERC-721 token, and validates with a bond and a key.
staking=0x0000000000000000000000000000000000000946
cast send --unlocked --from "$a" $time 'stakeStart(uint256)' 364 --value 100ether >/dev/null || fail "stakeStart"
id=$(cast call $time 'lastId()(uint256)')
[ "$(cast call $time 'ownerOf(uint256)(address)' "$id" | tr A-F a-f)" = "$a" ] || fail "ownerOf"
cast call $time 'tokenURI(uint256)(string)' "$id" | grep -q "Yin Time Stake" || fail "tokenURI"
"$yin" key new "$dir/v.key" >/dev/null
hash=$("$yin" key show "$dir/v.key" --operator "$a" | grep -oE '0x[0-9a-f]{64}' | tail -n 1)
register=(--unlocked --from "$a" $staking 'register(bytes32,uint256,uint256)' "$hash" 500 "$id")
cast send "${register[@]}" --value 31ether >/dev/null 2>&1 && fail "a bond of 31 YIN is enough"
cast send "${register[@]}" --value 32ether --json >"$dir/r" || fail "register"
echo "validator: gas $(($(field gasUsed <"$dir/r")))"
[ "$(cast call $staking 'count()(uint256)')" = 5 ] || fail "there is no fifth validator"
cast rpc yin_validators 0x4 | grep -q "$hash" || fail "the node doesn't know the validator"
cast send --unlocked --from "$a" $time 'transferFrom(address,address,uint256)' "$a" $b "$id" >/dev/null 2>&1 && fail "a stake can be sold while it validates"
cast send --unlocked --from "$a" $time 'stakeEnd(uint256)' "$id" >/dev/null 2>&1 && fail "a stake can end early while it validates"
echo "validating: a time stake begins a validator, and is locked then"

# What must fail: MetaMask's kind of signature, a web page that spends, and an
# agent that does.
key=0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80
cast send --private-key $key $b --value 1 --gas-limit 21000 >"$dir/r" 2>&1 && fail "an ECDSA transaction went through"
raw=$(cast mktx --private-key $key $b --value 1 --gas-limit 21000 --nonce 0)
post $url -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"eth_sendRawTransaction\",\"params\":[\"$raw\"]}" | grep -q post-quantum || fail "no clear refusal"
spend="{\"from\":\"$a\",\"to\":\"$b\",\"value\":\"0x1\"}"
post $url -H 'Origin: https://example.com' -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"eth_sendTransaction\",\"params\":[$spend]}" | grep -q "web pages can't spend" || fail "a web page can spend"
post $url -H 'Origin: https://example.com' -d '{"jsonrpc":"2.0","id":1,"method":"eth_accounts","params":[]}' | grep -q '"result":\[\]' || fail "a web page sees the accounts"
post $url/mcp -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"eth_sendTransaction\",\"arguments\":{\"transaction\":$spend}}}" | grep -q "unknown tool" || fail "an agent can spend"
sleep 2
[ "$(cast balance $b)" = 1000000000000000014 ] || fail "something that should not have spent did"
"$yin" run --account "$dir/two.key" --rpc 0.0.0.0:18612 --data "$dir/d" >"$dir/r" 2>&1 && fail "a key is open to the network"
grep -q 'panicked' "$dir/log" && fail "the node panicked"
echo "ok: ECDSA, web pages and agents can't spend"
