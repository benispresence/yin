#!/usr/bin/env bash
# Runs a local chain with days of five seconds for a minute or two, and validates
# from the owner's pages: a validator of one's own from its key to the return of
# its bond, a stake lent to somebody else's, and pay from blocks. Needs curl and
# python3.
set -euo pipefail
yin=${YIN:-$(cd "$(dirname "$0")/.." && pwd)/target/release/yin}
dir=$(mktemp -d)
cd "$dir"
"$yin" run --dev --slot 1 --day 5 --transition 20 --data "$dir/data" --rpc 127.0.0.1:18631 --p2p 127.0.0.1:31631 --quiet >"$dir/log" 2>&1 &
pid=$!
trap 'kill $pid 2>/dev/null || true; rm -rf "$dir"' EXIT
url=http://127.0.0.1:18631
fail() { echo "FAIL: $1"; tail -n 5 "$dir/log"; exit 1; }
page() { curl -s -m 20 -H 'Accept: text/html' "$@"; }
rpc() { curl -s -m 20 -H 'Content-Type: application/json' -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":$2}" $url; }
field() { python3 -c "import json,sys; d=json.load(sys.stdin)['result']; print($1)"; }
# Where a form with a "yes" leads: to a page that says that it is sent, or why not.
yes() { page -o /dev/null -w '%{redirect_url}' -d sure=yes "$@"; }
form() { # path, what its review says, fields
    local path=$1 says=$2
    shift 2
    page "$@" "$own/$path" >"$dir/r"
    grep -q "$says" "$dir/r" || { page "$@" -o /dev/null -w '%{redirect_url}\n' "$own/$path"; fail "the review of $path lacks: $says"; }
    yes "$@" "$own/$path" >"$dir/r"
    grep -q "done=Sent" "$dir/r" || { cat "$dir/r"; fail "$path"; }
}
refused() { # what would be wrong, path, fields
    local what=$1 path=$2
    shift 2
    yes "$@" "$own/$path" | grep -q "problem=" || fail "$what"
}
wait_for() { # what, seconds, a method, its parameters, a test in Python
    for _ in $(seq $(($2 * 2))); do
        [ "$(rpc "$3" "$4" | field "$5" 2>/dev/null)" = True ] && return
        sleep 0.5
    done
    rpc "$3" "$4"
    fail "$1"
}
state() { echo "[b['state'] for b in d if b['id'] == '$1'] == ['$2']"; }

for _ in $(seq 60); do grep -q "control this node" "$dir/log" && break; sleep 0.5; done
own=$(sed -n 's/^control this node: //p' "$dir/log")
sleep 2
first=$(rpc eth_accounts '[]' | field "d[0]")
me=$(rpc eth_accounts '[]' | field "d[-1]")

# Two stakes, and a key
form stakes/start "Payout" -d "from=$me" -d amount=1000 -d days=400
wait_for "a stake" 10 yin_stakes "[\"$me\"]" "len(d) == 1"
form stakes/start "Payout" -d "from=$me" -d amount=600 -d days=5555
wait_for "two stakes" 10 yin_stakes "[\"$me\"]" "len(d) == 2"
page -d "name=test" -d size=small -o /dev/null "$own/validating/key"
key=
for _ in $(seq 40); do
    page "$own/validating" >"$dir/r"
    key=$(sed -n 's/.*<select id="key"[^>]*><option value="\(0x[0-9a-f]*\)".*/\1/p' "$dir/r" | head -n 1)
    [ -n "$key" ] && break
    sleep 0.5
done
[ -n "$key" ] || fail "no key to begin with"

# A validator of one's own, and a stake lent to somebody else's
refused "less than a quarter is enough" validating/begin -d stake=5 -d "key=$key" -d fee=5 -d bond=249
form validating/begin "Begin this validator" -d stake=5 -d "key=$key" -d fee=5 -d bond=
wait_for "the validator" 10 yin_bonds "[\"$me\"]" "[(b['id'], b['validator'], b['own'], int(b['bond'],16)) for b in d] == [('0x5', '0x4', True, 250 * 10**18)]"
form validating/lend "Lend this stake" -d stake=6 -d validator=1 -d bond=200
wait_for "the lent stake" 10 yin_bonds "[\"$me\"]" "len(d) == 2 and int(d[1]['bond'],16) == 200 * 10**18"
wait_for "both are active two days later" 25 yin_bonds "[\"$me\"]" "all(b['state'] == 'active' for b in d)"
wait_for "both count" 5 yin_consensus '[]' "int(d['activeBond'],16) == 4450 * 10**18 and d['activeValidators'] == '0x5'"
page "$own/validating" | grep -q "Active as validator 4" || fail "the page lacks the validator"
echo "beginning and lending: from the owner's pages, active two days later"

# Pay from blocks
wait_for "blocks pay both" 90 yin_bonds "[\"$me\"]" "all(int(b['earned'],16) > 0 for b in d)"
had=$(rpc eth_getBalance "[\"$first\",\"latest\"]" | field "int(d,16)")
form validating/claim "You get" -d id=1
wait_for "collecting" 10 eth_getBalance "[\"$first\",\"latest\"]" "int(d,16) > $had"
refused "a stake can end early while it validates" stakes/end -d id=5
echo "pay: blocks pay both, and it can be collected"

# Leaving, and the bond comes back seven days after the end
form validating/leave "closes the validator" -d id=5
wait_for "it is over" 25 yin_bonds "[\"$me\"]" "$(state 0x5 closing)"
refused "the bond is free at once" validating/withdraw -d id=5
wait_for "the bond is free" 60 yin_bonds "[\"$me\"]" "$(state 0x5 free)"
had=$(rpc eth_getBalance "[\"$me\",\"latest\"]" | field "int(d,16)")
form validating/withdraw "You get" -d id=5
wait_for "the bond is back" 10 eth_getBalance "[\"$me\",\"latest\"]" "int(d,16) > $had + 249 * 10**18"

# The stake itself can change hands now, but not end
refused "a stake can end early after validating" stakes/end -d id=5
form stakes/give "" -d id=5 -d "to=$first"
wait_for "the new owner has it" 10 yin_stakes "[\"$first\"]" "[s['id'] for s in d] == ['0x1', '0x5']"
wait_for "blocks are final" 5 yin_consensus '[]' "int(d['finalized']['number'],16) >= 32"

# Stopping a key asks first, and says how to run it again
runs() { page "$own/validating" | grep -c "<td>dev-validator-3</td>" || true; }
key=$(page "$own/validating" | python3 -c "
import re, sys
found = re.search(r'<td>dev-validator-3</td>.*?name=.key. value=.(0x[0-9a-f]+)', sys.stdin.read(), re.S)
print(found.group(1) if found else '')")
[ "$(runs)" = 1 ] && [ -n "$key" ] || fail "the fourth validator doesn't run"
page -d "key=$key" "$own/validating/remove" >"$dir/r"
grep -q "Stop dev-validator-3?" "$dir/r" && grep -q "dev-validator-3.key</code>" "$dir/r" || fail "no question before a validator stops"
[ "$(runs)" = 1 ] || fail "a validator stopped before the owner said yes"
yes -d "key=$key" "$own/validating/remove" | grep -q "done=" || fail "stopping a validator"
[ "$(runs)" = 0 ] || fail "the validator still runs"
page -o /dev/null --data-urlencode "file=$dir/data/dev-validator-3.key" "$own/validating/open"
[ "$(runs)" = 1 ] || fail "the validator doesn't run again"
echo "stopping: asks first, and the key file starts it again"
grep -q panicked "$dir/log" && fail "the node panicked"
echo "ok: a validator began, earned, left and got its bond back"
