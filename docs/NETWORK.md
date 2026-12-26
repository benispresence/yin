# How nodes find each other

A new node knows nobody. Yin has the addresses of a few nodes built in that are always there:

| Address | |
|---|---|
| `shard.work:30946` | a server of Yin's owner |
| `swaysavings.com:30946` | a server of Yin's owner |

They are nodes like any other. They only make introductions and have no say over the chain: your node checks every block
itself, and it follows the chain with the most work and stake, whoever sent it.

## What a node does

1. It looks up the built-in names and connects to them, and to the nodes that it knew the last time. The practice network
   has no built-in addresses.
2. Each node says which chain it is on. If the first block differs, they part.
3. Each node tells the other up to 64 addresses where it has seen a node answer.
4. The node connects to some of them, until it has 16 connections. Others can open more to it, up to 32 in all. With three
   connections it no longer needs the built-in ones.
5. Addresses that worked are kept in the file `peers`, in the node's folder. After a restart, it can do without the built-in
   ones.

A node that is full still answers, tells its addresses, and ends the connection. So the built-in nodes can introduce any
number of others. An address that fails is tried less and less often, and forgotten after nine times. An address inside
somebody's home network is only believed if it comes from the same network.

**If no other node is connected** for a minute, the node says so on the terminal and in its pages. Mining alone is only
right for the very first node. Otherwise the blocks are lost as soon as the node meets the others, if their chain is heavier.

## Be reachable

A node at home works without any changes: it connects to others. If others can reach it too, the network gets stronger.
For that, forward TCP port 30946 to your computer in your router, and allow it in the firewall. The node finds out by itself
that it can be reached, because others try and then pass its address on.

A node that others can reach also gives the [pictures of tokens](MEME.md#pictures) to IPFS, over the same port. `--ipfs off`
turns that off.

Never forward port 8545: that one is for your own programs and pages.

## Add a built-in address

In [src/config.rs](../src/config.rs), add it to `seeds` of the main network:

```rust
seeds: vec!["shard.work:30946", "swaysavings.com:30946", "your-new-domain.org:30946"],
```

This doesn't change the network. Nodes with the old program go on as before, and nodes with the new one know one address
more. The name has to lead to a computer that runs `yin`, directly and not through a service such as Cloudflare's proxy, which
only forwards websites.

## Run a small node on a server

`scripts/server.sh` does this for a server that you can reach with `ssh`. It needs the program for Linux, which
`scripts/build-server.sh` makes:

```sh
scripts/build-server.sh                       # build/server/yin-x86_64 and yin-aarch64
scripts/server.sh root@example.org 4G         # installs or updates it, with at most 4 GB of disk
```

The node there has its own user without rights, can write only to its own folder, and serves its pages and RPC only to the
server itself. It neither mines nor validates and holds no key. It can use at most half of one processor core and 700 MB of
memory.

| | |
|---|---|
| Is it running? | `systemctl status yin` |
| What does it say? | `journalctl -u yin -f` |
| How much disk does it use? | `du -sh /var/lib/private/yin` |
| See its pages from your computer | `ssh -L 8546:127.0.0.1:8545 root@example.org`, then open `http://127.0.0.1:8546/` |
| Remove it | `systemctl disable --now yin`, then delete `/etc/systemd/system/yin.service`, `/usr/local/bin/yin` and `/var/lib/private/yin` |

Up to 512 MB of the disk space is for the pictures of tokens, which the node also [gives to IPFS](MEME.md#pictures).

An empty block takes about 700 bytes of disk, so the chain grows by at least 2 GB a year. Votes and transactions come on top: if
every block were full of transfers, it would be about 4 GB a day. The limit keeps the rest of the server safe: a node that
reaches it stops and stays off, until you run `scripts/server.sh` with a higher one.
