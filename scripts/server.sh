#!/usr/bin/env bash
# Installs or updates a small node on a Linux server with systemd:
#   scripts/server.sh root@HOST [DISK]
# DISK is what its files may take, such as 4G, which is the default. The node
# introduces other nodes to each other and gives them the blocks. It doesn't mine
# or validate, has no key, and has nothing to do with the pictures of tokens.
# docs/NETWORK.md says more, also how to remove it.
set -euo pipefail
cd "$(dirname "$0")/.."
host=${1:?which server? for example root@example.org}
disk=${2:-4G}
[[ $disk =~ ^[1-9][0-9]*G$ ]] || { echo "the disk space looks like 4G"; exit 1; }
arch=$(ssh "$host" uname -m)
program=build/server/yin-$arch
[ -f "$program" ] || { echo "$program is missing: run scripts/build-server.sh $arch"; exit 1; }
scp -q "$program" "$host:/usr/local/bin/yin.new"
# That is for two files, for blocks and for receipts, and each can have half.
ssh "$host" bash -s -- "$((${disk%G} * 512))M" <<'R'
set -euo pipefail
chmod 755 /usr/local/bin/yin.new
/usr/local/bin/yin.new version
mv /usr/local/bin/yin.new /usr/local/bin/yin
cat >/etc/systemd/system/yin.service <<U
[Unit]
Description=Yin node that introduces others to each other
Wants=network-online.target
After=network-online.target

[Service]
ExecStart=/usr/local/bin/yin run --quiet --data /var/lib/yin --rpc 127.0.0.1:8545 --p2p 0.0.0.0:30946 --max-peers 64 --images 0 --ipfs off --router off
Restart=on-failure
RestartSec=30
# What the rest of the server is safe from
MemoryMax=700M
MemorySwapMax=0
CPUQuota=50%
Nice=10
IOWeight=20
TasksMax=400
LimitFSIZE=$1
# At its limit for files it stops, and stays so
RestartPreventExitStatus=SIGXFSZ
LimitCORE=0
DynamicUser=yes
StateDirectory=yin
StateDirectoryMode=0700
UMask=0077
CapabilityBoundingSet=
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
ProtectProc=invisible
ProtectClock=yes
ProtectHostname=yes
ProtectKernelLogs=yes
ProtectKernelModules=yes
ProtectKernelTunables=yes
ProtectControlGroups=yes
PrivateDevices=yes
PrivateTmp=yes
RestrictNamespaces=yes
RestrictRealtime=yes
RestrictSUIDSGID=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
SystemCallArchitectures=native
SystemCallFilter=@system-service
RestrictAddressFamilies=AF_INET AF_INET6
IPAddressDeny=10.0.0.0/8 172.16.0.0/12 192.168.0.0/16 169.254.0.0/16

[Install]
WantedBy=multi-user.target
U
systemctl daemon-reload
systemctl enable -q yin
systemctl restart yin
if command -v ufw >/dev/null && ufw status | grep -q "^Status: active"; then
    ufw allow 30946/tcp comment "Yin nodes" >/dev/null
fi
sleep 3
systemctl is-active yin
R
echo "the node runs on $host"
