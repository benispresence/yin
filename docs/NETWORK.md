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
The node asks your router for that by itself, over UPnP, as the programs of Ethereum and IPFS do: the router then
forwards TCP port 30946 to your computer, and stops within an hour after the node has. `--router off` turns that off.

Some routers don't allow it, or only after you have changed a setting. Then forward the port by hand, and allow it in your
computer's firewall. The node finds out by itself that it can be reached, because others try and then pass its address on.
The page "Network" shows it.

A node that others can reach also gives the [pictures of tokens](MEME.md#pictures) to IPFS, over the same port. `--ipfs off`
turns that off.

Never forward port 8545: that one is for your own programs and pages.

## Add a built-in address

In [src/config.rs](../src/config.rs), add it to `seeds` of the main network:

```rust
seeds: vec!["shard.work:30946", "swaysavings.com:30946", "your-new-domain.org:30946"],
```

This doesn't change the network. Nodes with the old program go on as before, and nodes with the new one know one address
more. The name has to lead to a computer that runs `yin`, directly and not through a service such as Cloudflare's proxy,
which only forwards websites.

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

It neither keeps nor passes on the [pictures of tokens](MEME.md#pictures), and tells IPFS nothing.

The limit keeps the rest of the server safe: a node that reaches it stops and stays off, until you run
`scripts/server.sh` with a higher one. The file of blocks can have half of the limit. When it is full depends on how
many validate:

| Limit | Nobody | 4 validators | 20 validators |
|---|---|---|---|
| 3 GB | 5 months | 4 months | 6 weeks |
| 8 GB | 10 months | 8 months | 4 months |

These numbers are for a chain without transactions.

## What a node stores

Nearly all of it is the chain itself, and most of that is signatures: the ones that quantum computers can't forge are about
100 times as long as Ethereum's.

| On disk | Size |
|---|---|
| A mined block without transactions | 0.6 KB |
| A staked one | 7.4 KB |
| Each vote in it: every validator votes once in 32 blocks | 6.9 KB |
| Each transfer | about 7 KB |
| What the node worked out about a block, such as receipts | from 0.1 KB on |
| Pictures of tokens, at most 256 KB each | up to 512 MB in all, or what `--images` says |

So without any transactions, the chain grows by about 6 GB in the first year and 11 GB in each later one, and by another
0.6 GB a year for each validator. With 100 validators that is about 67 GB a year. From about 1,000 on it stops rising,
at some 600 GB a year, because checkpoints then move apart. Blocks full of transfers would add about 4 GB a day.

**In memory** are the accounts and contracts of today, the latest 1,400 blocks, and for each older block and each
transaction a line in an index: about 200 bytes, or 0.5 GB a year for the blocks. Mining with the full dataset takes
over 1 GB more.

Nothing old is thrown away yet: a new node needs every block to check the chain.
