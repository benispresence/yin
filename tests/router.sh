#!/usr/bin/env bash
# Checks that a node at home gets its port opened by the router, with miniupnpd,
# which many home routers run. The router is a container without a network. A
# "home" and an "internet" hang on it by virtual cables, with a node in each.
# Making its image needs the internet once. Needs Yin for Linux:
#   YIN=FOLDER/yin tests/router.sh
set -euo pipefail
yin=$(cd "$(dirname "$YIN")" && pwd)/$(basename "$YIN")
t=yin-router-test
docker image inspect $t >/dev/null 2>&1 ||
    printf 'FROM alpine:3.20\nRUN apk add --no-cache miniupnpd iptables iptables-legacy iproute2 curl\n' | docker build -q -t $t - >/dev/null
docker run --rm -i --name $t --network none --privileged --memory 1500m --sysctl net.ipv4.ip_forward=1 -v "$yin":/yin:ro $t sh -s <<'R'
fail() { echo "FAIL: $1"; tail -n 12 /*.log | cut -c1-300; exit 1; }
cable() { # name of the network, the router's end, its address, the other's address
    ip netns add $1
    ip link add $2 type veth peer name eth0 netns $1
    ip addr add $3/24 dev $2 && ip link set $2 up
    ip -n $1 addr add $4/24 dev eth0 && ip -n $1 link set eth0 up && ip -n $1 link set lo up
    ip -n $1 route add default via $3
}
cable home in 192.168.77.1 192.168.77.3
cable far out 44.8.0.2 44.8.0.3
for c in "nat -N MINIUPNPD" "nat -N MINIUPNPD-POSTROUTING" "filter -N MINIUPNPD" "nat -A PREROUTING -i out -j MINIUPNPD" \
    "nat -A POSTROUTING -o out -j MASQUERADE" "filter -A FORWARD -i in -j ACCEPT" "filter -A FORWARD -i out -j MINIUPNPD" \
    "filter -A FORWARD -m conntrack --ctstate ESTABLISHED -j ACCEPT" "filter -P FORWARD DROP"; do
    iptables-legacy -t $c || fail "the router has no firewall"
done
cat >/m.conf <<C
ext_ifname=out
listening_ip=in
enable_upnp=yes
enable_natpmp=no
secure_mode=yes
uuid=00000000-0000-0000-0000-000000000001
allow 1024-65535 192.168.77.0/24 1024-65535
C
miniupnpd -d -f /m.conf >/router.log 2>&1 &
node() {
    name=$1 && shift
    ip netns exec $name /yin run --dev --p2p 0.0.0.0:30946 --quiet "$@" >/$name.log 2>&1 &
}
knock() { ip netns exec far nc -z -w 2 44.8.0.2 30946; }
page() { ip netns exec home curl -s "$(sed -n 's/^control this node: //p' /home.log)/network"; }
peers() { ip netns exec far curl -s -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"net_peerCount","params":[]}' http://127.0.0.1:8545/; }

# A node that doesn't ask stays closed.
node home --router off --ipfs on
sleep 4
knock && fail "the port is open though nobody asked"
kill $!
sleep 1
node home --router on --ipfs on
for _ in $(seq 20); do grep -q "lets other nodes in" /home.log && break; sleep 0.5; done
grep -q "lets other nodes in" /home.log || fail "the router did not open the port"
page | grep -q "Your router lets them in" || fail "the page doesn't say that the port is open"
echo "router: miniupnpd opened the port when the node asked, and not before"

# Somebody on the internet calls the router, and gets to the node at home.
node far --peer 44.8.0.2:30946 --threads 0 --run-validators none
for _ in $(seq 40); do peers | grep -q '"0x1"' && break; sleep 0.5; done
peers | grep -q '"0x1"' || fail "nobody can come through the open port"
page | grep -q "Announced 0 of them" || fail "the node did not notice that somebody came over the internet"
echo "router: a node on the internet reached the one at home, which is now a part of IPFS too"
R
