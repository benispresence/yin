#!/usr/bin/env bash
# Checks that Yin's images are on IPFS, with Kubo, IPFS's own program: a file that
# only Yin has must be found and read by a Kubo that has never heard of Yin, and
# Yin must get an image that only a Kubo has. Everything runs in Docker, in a
# network without a way out. It needs the images ipfs/kubo:release and
# python:3.12-slim-bookworm, and Yin for Linux:
#   YIN=FOLDER/yin tests/ipfs.sh
set -euo pipefail
yin=$(cd "$(dirname "$YIN")" && pwd)/$(basename "$YIN")
net=yin-ipfs-test
all="$net-k1 $net-k2 $net-y1 $net-y2"
clean() { docker rm -f $all >/dev/null 2>&1 || true; docker network rm $net >/dev/null 2>&1 || true; }
fail() { echo "FAIL: $1"; for c in $all; do echo "--- $c"; docker logs --tail 15 $c 2>&1 | cut -c1-300; done; exit 1; }
trap clean EXIT
clean
# Addresses that count as public ones, since IPFS ignores all others. Nothing leaves this network.
docker network create --internal --subnet 44.7.0.0/24 $net >/dev/null
kubo() { docker exec "$net-$1" ipfs "${@:2}"; }
start_kubo() {
    docker run -d --name "$net-$1" --network $net --ip "$2" --memory 512m --entrypoint sh ipfs/kubo:release -c '
        ipfs init >/dev/null
        ipfs bootstrap rm --all >/dev/null
        ipfs config --json AutoConf.Enabled false
        ipfs config --json Bootstrap "[]"
        ipfs config --json DNS.Resolvers "{}"
        ipfs config Routing.Type dhtserver
        ipfs config --json Routing.DelegatedRouters "[]"
        ipfs config --json Ipns.DelegatedPublishers "[]"
        ipfs config --json Provide.DHT.SweepEnabled false
        '"$3"'
        exec ipfs daemon' >/dev/null
}
start_kubo k1 44.7.0.2 ""
# Asking it anything before it is ready can keep it from starting.
ready() { for _ in $(seq 120); do [[ $(docker logs $net-$1 2>&1) == *"Daemon is ready"* ]] && break; sleep 0.5; done; }
ready k1
first=$(kubo k1 id -f '<id>') || fail "Kubo doesn't start"
start_kubo k2 44.7.0.3 "ipfs bootstrap add /ip4/44.7.0.2/tcp/4001/p2p/$first"
start_yin() {
    docker run -d --name "$net-$1" --network $net --ip "$2" --memory 768m -v "$yin":/yin:ro python:3.12-slim-bookworm \
        /yin run --dev --slot 1 --day 60 --p2p 0.0.0.0:30946 --quiet "${@:3}" >/dev/null
}
start_yin y1 44.7.0.4 --ipfs 44.7.0.2:4001 --threads 1
start_yin y2 44.7.0.5 --peer 44.7.0.4:30946 --threads 0 --run-validators none
# Calls Yin, and makes a meme whose image has a hash.
talk() { docker exec -i "$net-y1" python3 - "$@"; }
program=$(cat <<'P'
import hashlib, json, sys, time, urllib.request
def rpc(m, *p):
    q = json.dumps({"jsonrpc": "2.0", "id": 1, "method": m, "params": p}).encode()
    a = json.load(urllib.request.urlopen(urllib.request.Request("http://127.0.0.1:8545/", q, {"Content-Type": "application/json"}), timeout=20))
    if "error" in a: raise SystemExit(a["error"]["message"])
    return a["result"]
def until(f, seconds=40):
    for _ in range(seconds * 4):
        try:
            v = f()
            if v: return v
        except (OSError, SystemExit): pass
        time.sleep(0.25)
    raise SystemExit("timed out")
word = lambda v: v.to_bytes(32, "big")
def meme(name, image):
    texts = [name.encode(), name[:4].upper().encode(), b"", b""]
    parts = [word(len(t)) + (t.ljust(32, b"\0") if t else b"") for t in texts]
    heads = [word(160 + sum(map(len, parts[:i]))) for i in range(4)]
    data = bytes.fromhex("539448e6") + b"".join(heads) + image + b"".join(parts)
    who = until(lambda: rpc("eth_accounts"))[0]
    sent = rpc("eth_sendTransaction", {"from": who, "to": "0x" + "94f".rjust(40, "0"), "value": hex(10**18), "data": "0x" + data.hex()})
    assert until(lambda: rpc("eth_getTransactionReceipt", sent))["status"] == "0x1"
what = sys.argv[1]
if what == "upload":
    file = b"\x89PNG\r\n\x1a\n" + bytes(range(256)) * 900
    until(lambda: rpc("eth_blockNumber"))
    print(rpc("yin_addImage", "0x" + file.hex())["cid"], hashlib.sha256(file).hexdigest())
    meme("from yin", hashlib.sha256(file).digest())
elif what == "wish":
    meme("from ipfs", bytes.fromhex(sys.argv[2]))
else:
    get = lambda: urllib.request.urlopen("http://127.0.0.1:8545/ipfs/" + sys.argv[2], timeout=5).read()
    print(hashlib.sha256(until(get, 100)).hexdigest())
P
)
read -r cid hash < <(talk upload <<<"$program") || fail "Yin takes no image"
[ -n "${hash:-}" ] || fail "Yin takes no image"
echo "ok: a new meme has the image $cid"
ready k2
for _ in $(seq 60); do kubo k2 swarm peers 2>/dev/null | grep -q 44.7.0.2 && break; sleep 0.5; done
found=""
for _ in $(seq 40); do
    found=$(kubo k2 routing findprovs "$cid" 2>/dev/null | grep -m 1 12D3 || true)
    [ -n "$found" ] && break
    sleep 1
done
[ -n "$found" ] || fail "nobody in IPFS's directory has the image"
echo "ok: IPFS's directory names $found"
kubo k2 swarm peers | grep -q 44.7.0.4 && fail "the Kubo knew Yin before"
got=$(docker exec $net-k2 sh -c "timeout 40 ipfs cat $cid | sha256sum" | cut -d' ' -f1)
[ "$got" = "$hash" ] || fail "IPFS gave $got instead of $hash"
echo "ok: Kubo reads it from Yin, byte for byte"
got=$(docker exec $net-k1 sh -c "timeout 40 wget -q -O - http://127.0.0.1:8080/ipfs/$cid | sha256sum" | cut -d' ' -f1)
[ "$got" = "$hash" ] || fail "the gateway gave $got instead of $hash"
echo "ok: a gateway of IPFS shows it too"
# The other way round
other=$(docker exec $net-k2 sh -c '(printf "\211PNG\r\n\032\n"; head -c 200000 /dev/zero | tr "\0" "x") > /tmp/f && ipfs add -Q --cid-version 1 /tmp/f && sha256sum < /tmp/f' | tr '\n' ' ')
read -r cid hash _ <<<"$other"
kubo k2 routing provide "$cid" >/dev/null 2>&1 || true
talk wish "$hash" <<<"$program" || fail "a meme with an image that Yin doesn't have"
got=$(talk get "$cid" <<<"$program") || fail "Yin didn't get the image from IPFS"
[ "$got" = "$hash" ] || fail "Yin has $got instead of $hash"
echo "ok: Yin gets an image that only IPFS had"
