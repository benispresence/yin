# The network

Nodes find each other by themselves. Your node asks two addresses that are built in, learns about others from them, and then connects to some of those.

The built-in ones are `shard.work` and `swaysavings.com`. They only make introductions. Your node checks every block itself, whoever sends it.

## If your node finds nobody

1. Is your computer online? Nodes talk to each other over TCP port 30946. Some company networks and VPNs block that.
2. Wait a minute. The page [Network](/network) shows who is connected.
3. If you know somebody with a node, enter their address and port under "Add a node".

> Don't mine while your node is alone. The blocks are lost as soon as it meets the others.

## Let others reach you

A node at home works without any changes. If others can reach it too, the network gets stronger, and your [pictures](pictures.md) can be found.

- The node asks your router by itself to let others in. `--router off` turns that off.
- If the router refuses, forward TCP port 30946 to your computer by hand, and allow it in the computer's firewall.
- [Network](/network) shows whether others can reach you.

> Never forward port 8545. It is for your own programs and pages.

## Trust when you start anew

A node that starts from zero believes the first nodes that it meets about the past. So begin with ones that you trust, such as the built-in ones, and compare the hash of a recent block with somebody whom you know. A node that is already running can't be fooled that way.

## Run a node on a server

A script installs Yin on a Linux server, with a limit for the disk:

```
scripts/build-server.sh
scripts/server.sh root@example.org 4G
```

It gets a user of its own without rights, holds no key, and shows its pages only to the server itself.
