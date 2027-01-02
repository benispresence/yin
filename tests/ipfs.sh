#!/usr/bin/env bash
# Checks that Yin's images are on IPFS, with Kubo, IPFS's own program: a file that
# only Yin has must be found and read by a Kubo that has never heard of Yin, and
# Yin must get an image that only a Kubo has. A second node of Yin that keeps what it
# looks at must give an image to a Kubo when the first one is gone. Everything runs in Docker, in a
# network without a way out. It needs the images ipfs/kubo:release and
# python:3.12-slim-bookworm, and Yin for Linux:
#   YIN=FOLDER/yin tests/ipfs.sh
set -euo pipefail
yin=$(cd "$(dirname "$YIN")" && pwd)/$(basename "$YIN")
net=yin-ipfs-test
all="$net-k1 $net-k2 $net-k3 $net-y1 $net-y2"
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
# Each calls the other, since a node only gives files to IPFS once somebody has reached it.
start_yin y1 44.7.0.4 --ipfs 44.7.0.2:4001 --peer 44.7.0.5:30946 --threads 1
start_yin y2 44.7.0.5 --ipfs 44.7.0.2:4001 --peer 44.7.0.4:30946 --threads 0 --run-validators none --share-images 5
# Calls Yin, and makes a meme whose image has a hash.
talk() { docker exec -i "$net-${from:-y1}" python3 - "$@"; }
program=$(cat <<'P'
import hashlib, html, json, re, sys, time, urllib.parse, urllib.request
def rpc(m, *p):
    q = json.dumps({"jsonrpc": "2.0", "id": 1, "method": m, "params": p}).encode()
    a = json.load(urllib.request.urlopen(urllib.request.Request("http://127.0.0.1:8545/", q, {"Content-Type": "application/json"}), timeout=20))
    if "error" in a: raise SystemExit(a["error"]["message"])
    return a["result"]
def until(f, seconds=40):
    end = time.time() + seconds
    while time.time() < end:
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
    file = b"\x89PNG\r\n\x1a\n" + bytes(range(256)) * 900 + "".join(sys.argv[2:]).encode()
    until(lambda: rpc("eth_blockNumber"))
    print(rpc("yin_addImage", "0x" + file.hex())["cid"], hashlib.sha256(file).hexdigest())
    meme("from yin " + "".join(sys.argv[2:]), hashlib.sha256(file).digest())
elif what == "wish":
    meme("from ipfs", bytes.fromhex(sys.argv[2]))
elif what == "get":
    # For the token that has it, the node asks others. Until then there is a drawing.
    token = next(m["token"] for m in rpc("yin_memes", "newest")["memes"] if sys.argv[2] in (m["image"] or ""))
    def get():
        file = urllib.request.urlopen("http://127.0.0.1:8545/ipfs/" + sys.argv[2] + "?or=" + token, timeout=5).read()
        return None if file.startswith(b"<svg") else file
    print(hashlib.sha256(until(get, 100)).hexdigest())
elif what == "folder":
    # Three pictures with elements, as the owner's page makes them
    own = sys.argv[2]
    post = lambda to, body: urllib.request.urlopen(urllib.request.Request(own + "/nfts/" + to, body), timeout=20).read().decode()
    files = [b"\xff\xd8\xff\xe0" + bytes([i]) * 150000 for i in range(3)]
    about = [[["Fur", "Gold"]], [["Fur", "Grey"]], [["Fur", "Grey"], ["Hat", "Crown"]]]
    print(post("pack", json.dumps({"pictures": [post("upload", f) for f in files], "about": about}).encode()))
elif what == "collection":
    # Creates one with a folder that this node may not have
    own, folder = sys.argv[2:]
    form = {"from": rpc("eth_accounts")[0], "folder": folder, "name": "Far", "symbol": "FAR", "pay": "1", "royalty": "0", "open": "yes"}
    class Stay(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *a): return None
    def post(fields):
        r = urllib.request.Request(own + "/nfts/new", urllib.parse.urlencode(fields).encode(), {"Accept": "text/html"})
        try: return urllib.request.build_opener(Stay).open(r, timeout=20).read().decode()
        except urllib.error.HTTPError as e: return e.headers.get("Location") or ""
    page = until(lambda: (lambda p: p if 'name="sure"' in p else None)(post(form)), 100)
    hidden = [(html.unescape(n), html.unescape(v)) for n, v in re.findall(r'<input type="hidden" name="([^"]*)" value="([^"]*)"', page)]
    sent = re.search("sent=(0x[0-9a-f]{64})", post(hidden))[1]
    assert until(lambda: rpc("eth_getTransactionReceipt", sent))["status"] == "0x1"
    print(rpc("yin_collections")[0]["address"])
else:
    get = lambda: urllib.request.urlopen("http://127.0.0.1:8545/picture/" + sys.argv[2], timeout=5).read()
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
# A folder of pictures: Kubo reads all of it from Yin, and makes the same folder
own=$(docker logs $net-y1 2>&1 | grep -oE 'http://[^ ]*/ui/[^ ]*' | head -n 1)
folder=$(talk folder "$own" <<<"$program") || fail "Yin makes no folder"
at=$(talk collection "$own" "$folder" <<<"$program") || fail "Yin creates no collection"
docker exec $net-k2 sh -c "timeout 60 ipfs pin add $folder" >/dev/null 2>&1 || fail "Kubo can't pin the folder $folder"
[ "$(kubo k2 ls "$folder" | awk '{ print $NF }' | tr '\n' ' ')" = "1.jpg 2.jpg 3.jpg collection.json " ] || fail "the folder has other files"
again=$(docker exec $net-k2 sh -c "ipfs get -o /tmp/folder $folder >/dev/null 2>&1 && ipfs add -r -Q --cid-version 1 /tmp/folder")
[ "$again" = "$folder" ] || fail "Kubo makes $again of the same files"
echo "ok: Kubo pins a collection's folder $folder, and makes the same one"
# A folder that only a Kubo has: the second Yin shows its pictures without keeping them
other=$(docker exec $net-k2 sh -c 'mkdir -p /tmp/far; for i in 1 2; do (printf "\377\330\377\340"; head -c 90000 /dev/zero | tr "\0" "$i") > /tmp/far/$i.jpg; done
    ipfs add -r -Q --cid-version 1 /tmp/far; sha256sum < /tmp/far/2.jpg' | tr '\n' ' ')
read -r folder hash _ <<<"$other"
kubo k2 routing provide "$folder" >/dev/null 2>&1 || true
at=$(talk collection "$own" "$folder" <<<"$program") || fail "Yin doesn't find a folder that a Kubo has"
got=$(from=y2 talk show "$at/2" <<<"$program") || fail "the second Yin doesn't get a picture"
[ "$got" = "$hash" ] || fail "the second Yin has $got instead of $hash"
echo "ok: a Yin node shows a collection that only IPFS had"
# Somebody looks at an image on the second Yin, which keeps it. No Kubo has ever had it.
read -r cid hash < <(talk upload again <<<"$program") || fail "Yin takes no second image"
got=$(from=y2 talk get "$cid" <<<"$program") || fail "the second Yin doesn't get the image"
[ "$got" = "$hash" ] || fail "the second Yin has $got instead of $hash"
docker rm -f "$net-y1" >/dev/null
start_kubo k3 44.7.0.6 "ipfs bootstrap add /ip4/44.7.0.2/tcp/4001/p2p/$first"
ready k3
got=""
for _ in $(seq 6); do
    got=$(docker exec $net-k3 sh -c "timeout 15 ipfs cat $cid | sha256sum" | cut -d' ' -f1)
    [ "$got" = "$hash" ] && break
done
[ "$got" = "$hash" ] || fail "IPFS gave $got instead of $hash once the first Yin was gone"
echo "ok: a Yin node that only looked at an image gives it to IPFS once its creator's is gone"
