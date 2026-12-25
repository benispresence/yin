#!/usr/bin/env bash
# Runs three nodes for about a minute. A and B mine and hold two of the four
# validators each, so nothing is final unless their votes travel. C joins late
# and has to catch up. Meanwhile coins are staked for time, and days of ten seconds
# go by. Then all of them must agree. Needs curl and python3.
set -euo pipefail
yin=${YIN:-$(dirname "$0")/../target/release/yin}
dir=$(mktemp -d)
pids=()
trap 'kill "${pids[@]}" 2>/dev/null || true; rm -rf "$dir"' EXIT

node() { # name, rpc port, p2p port, options
    local name=$1 rpc=$2 p2p=$3
    shift 3
    "$yin" run --dev --transition 30 --slot 1 --day 10 --rpc "127.0.0.1:$rpc" --p2p "127.0.0.1:$p2p" "$@" >"$dir/$name.log" 2>&1 &
    pids+=($!)
}
call() { curl -sf -m 5 "http://127.0.0.1:$1" -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$2\",\"params\":$3}"; }
field() { python3 -c "import json,sys; d=json.load(sys.stdin)['result']; print($1)"; }

node a 18601 31601 --run-validators 0,1
node b 18602 31602 --run-validators 2,3 --peer 127.0.0.1:31601 --mine 0x00000000000000000000000000000000000000b2
sleep 5
rich=$(call 18601 eth_accounts '[]' | field "d[4]")  # the other four have stakes that validate
stake=0x675592ba$(printf '%064x' 5555)  # stakeStart(5555)
call 18601 eth_sendTransaction "[{\"from\":\"$rich\",\"to\":\"0x0000000000000000000000000000000000000947\",\"value\":\"0x3635c9adc5dea00000\",\"data\":\"$stake\"}]" | grep -q '"result"' || { echo "FAIL: no time stake"; exit 1; }
sleep 30
node c 18603 31603 --run-validators none --threads 0 --peer 127.0.0.1:31602

for _ in $(seq 60); do
    sleep 1
    final=$(call 18603 yin_consensus '[]' 2>/dev/null | field "int(d['finalized']['number'],16)" 2>/dev/null || echo 0)
    [ "$final" -ge 32 ] && break
done
[ "$final" -ge 32 ] || { echo "FAIL: nothing is final"; tail -n 20 "$dir"/*.log; exit 1; }

# The hash covers the state, and with it every day that was ended so far.
at=$(printf '"0x%x"' "$final")
want=$(call 18601 eth_getBlockByNumber "[$at,false]" | field "d['hash']")
for port in 18601 18602 18603; do
    got=$(call $port eth_getBlockByNumber "[$at,false]" | field "d['hash']")
    [ "$got" = "$want" ] || { echo "FAIL: node $port has another block $final"; exit 1; }
    paid=$(call $port yin_timeStakes "[\"$rich\"]" | field "int(d[0]['payout'],16) > 0")
    [ "$paid" = True ] || { echo "FAIL: the time stake earned nothing on node $port"; exit 1; }
    call $port yin_consensus '[]' | field "'node $port: block %d, final %d, peers ok' % (int(d['block'],16), int(d['finalized']['number'],16))"
done
miners=$(for n in $(seq 1 60); do call 18603 eth_getBlockByNumber "[\"$(printf '0x%x' "$n")\",false]" | field "d['miner'] if d else ''"; done | sort -u | grep -c 0x)
[ "$miners" -ge 2 ] || { echo "FAIL: only one node made blocks"; exit 1; }
if grep -hE 'panicked|refused|broke the protocol' "$dir"/*.log; then
    echo "FAIL: see the lines above"
    exit 1
fi
echo "ok: three nodes agree on a finalized chain that two of them made, and on what a time stake earned"
