#!/usr/bin/env bash
# Runs a chain whose validators are all missing for a minute or two: miners make
# every block. Then a second node brings the validators back, and blocks become
# final. Needs curl and python3.
set -euo pipefail
yin=${YIN:-$(cd "$(dirname "$0")/.." && pwd)/target/release/yin}
dir=$(mktemp -d)
pids=()
trap 'kill "${pids[@]}" 2>/dev/null || true; rm -rf "$dir"' EXIT
fail() { echo "FAIL: $1"; ask; tail -n 5 "$dir"/*.log; exit 1; }
start() { # name, RPC port, peers port, options
    "$yin" run --dev --slot 1 --transition 1 --rpc 127.0.0.1:$2 --p2p 127.0.0.1:$3 "${@:4}" >"$dir/$1.log" 2>&1 &
    pids+=($!)
}
ask() { curl -s -m 20 -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"yin_consensus","params":[]}' http://127.0.0.1:18641; }
wait_for() { # what, seconds, a test in Python of the state n of the consensus
    for _ in $(seq $(($2 * 2))); do
        ask | python3 -c "
import json, sys
d = json.load(sys.stdin)['result']
n = lambda k: int(d[k], 16)
silent, final = d['validatorsSilent'], int(d['finalized']['number'], 16)
sys.exit(not ($3))" 2>/dev/null && return
        sleep 0.5
    done
    fail "$1"
}

start miner 18641 31641 --run-validators none
wait_for "miners did not take over" 90 "silent and n('minersWaitSeconds') == 0 and n('activeValidators') == 4"
at=$(ask | python3 -c "import json,sys; print(int(json.load(sys.stdin)['result']['block'], 16))")
wait_for "the miner alone is too slow" 60 "n('block') >= $at + 20 and final == 0"
[ "$(grep -c "^block .* stake" "$dir/miner.log" || true)" = 0 ] || fail "somebody staked a block"
curl -s -H 'Accept: text/html' http://127.0.0.1:18641/ | grep -q "miners make every block" || fail "the explorer says nothing about it"
echo "silence: miners make every block, $at and 20 more"

start staker 18642 31642 --threads 0 --peer 127.0.0.1:31641
wait_for "validators did not come back" 90 "not silent and n('minersWaitSeconds') == 5"
back=$(ask | python3 -c "import json,sys; print(int(json.load(sys.stdin)['result']['block'], 16))")
wait_for "nothing became final again" 200 "final >= 64"
echo "ok: validators are back since block $back, and blocks become final"
