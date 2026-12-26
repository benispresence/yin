#!/usr/bin/env bash
# Nodes that know only one common address find each other, also if that node is
# full, and after a restart without it. Needs curl and python3.
set -euo pipefail
yin=${YIN:-$(cd "$(dirname "$0")/.." && pwd)/target/release/yin}
dir=$(mktemp -d)
trap 'for p in "$dir"/*.pid; do kill "$(cat "$p")" 2>/dev/null || true; done; wait 2>/dev/null || true; rm -rf "$dir"' EXIT
fail() { echo "FAIL: $1"; tail -n 6 "$dir"/*.log; exit 1; }
start() { # name, number, options
    "$yin" run --dev --slot 2 --threads 0 --run-validators none --data "$dir/$1" --rpc 127.0.0.1:$((18650 + $2)) \
        --p2p 127.0.0.1:$((31650 + $2)) "${@:3}" >>"$dir/$1.log" 2>&1 &
    echo $! >"$dir/$1.pid"
}
stop() { kill "$(cat "$dir/$1.pid")"; wait "$(cat "$dir/$1.pid")" 2>/dev/null || true; }
peers() { # number
    curl -s -m 5 -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"net_peerCount","params":[]}' \
        "http://127.0.0.1:$((18650 + $1))" | python3 -c "import json,sys; print(int(json.load(sys.stdin)['result'], 16))" 2>/dev/null || echo 0
}
wait_for() { # number, at least so many peers, seconds, what
    for _ in $(seq $(($3 * 2))); do [ "$(peers "$1")" -ge "$2" ] && return; sleep 0.5; done
    fail "$4"
}

# The common node has room for one other.
start common 0 --max-peers 1
sleep 1
start first 1 --peer localhost:31650
wait_for 0 1 30 "the first node did not find the common one"
start lonely 4 --peer 127.0.0.1:31659
sleep 6
start second 2 --peer LOCALHOST:31650
wait_for 1 2 40 "the second node did not meet the first one through a node that is full"
[ "$(peers 0)" = 1 ] || fail "the common node has more connections than it may"
for _ in $(seq 20); do grep -qs "127.0.0.1:31651" "$dir/second/peers" && break; sleep 0.5; done
grep -qs "127.0.0.1:31651" "$dir/second/peers" || fail "the second node did not keep the address"
echo "peers: two nodes met through a third one that was full"

stop common
stop second
start second 2
wait_for 2 1 30 "the second node forgot the first one"
echo "peers: a node finds its old peers after a restart"

for _ in $(seq 140); do grep -q "No other node is connected" "$dir/lonely.log" && break; sleep 0.5; done
grep -q "No other node is connected" "$dir/lonely.log" || fail "a node that is alone says nothing"
grep -q "No other node is connected" "$dir/first.log" "$dir/second.log" && fail "a node with peers says that it is alone"
[ "$(grep -c "No other node is connected" "$dir/lonely.log")" = 1 ] || fail "it says so again and again"
if "$yin" run --dev --peer nonsense >"$dir/out" 2>&1; then fail "nonsense is no address"; fi
echo "ok: nodes find each other, remember each other, and say when they are alone"
