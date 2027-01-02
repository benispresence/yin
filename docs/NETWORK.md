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

A node that others can reach also gives the [pictures](MEME.md#pictures) that it keeps to IPFS, over the same port. `--ipfs off` turns that off.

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

It neither keeps nor passes on [pictures](NFT.md#where-the-pictures-are), and tells IPFS nothing.

The limit keeps the rest of the server safe: a node that reaches it stops and stays off, until you run
`scripts/server.sh` with a higher one. When that is depends on how many validate:

| Limit | 4 validators | 20 validators | 100 validators |
|---|---|---|---|
| 3 GB | 15 months | 12 months | 1 month |
| 8 GB | over 3 years | over 3 years | 22 months |

These numbers are for a chain without transactions. After about a year the 700 MB of memory get tight, whatever the disk
has. Then raise `MemoryMax` in the script.

## What a node stores

The signatures that quantum computers can't forge are about 100 times as long as Ethereum's, and nearly everything in a new
block. Once a block is final and two weeks old, nobody needs them any more. So **a node drops them after two weeks,** and
keeps 32 bytes in their place:

| On disk | New | After two weeks |
|---|---|---|
| A mined block without transactions | 0.6 KB | 0.6 KB |
| A staked one | 7.4 KB | 0.6 KB |
| Each vote in it: every validator votes once in 32 blocks | 6.9 KB | 0.1 KB |
| Each transfer | 7 KB | 0.24 KB |
| What the node worked out about a block, such as receipts | from 0.1 KB on | the same |

So without any transactions, the chain grows by about 2 GB a year, and by 9 MB more for each validator. The latest two
weeks take 0.4 GB on top, and 23 MB for each validator. With 100 validators, that is about 5.5 GB after a year and 8.5 GB
after two. Blocks full of transfers would add 0.15 GB a day, and some 60 GB for the latest two weeks.

**Pictures of others are not on the disk,** neither those of tokens nor those of NFTs. The chain has their hashes, and the
node gets a file when somebody looks at it. Only what its owner uploads stays, up to 2 GB or what `--images` says. If the
owner wants to [host the pictures of tokens](MEME.md#pictures) that they look at, those take up to 1 GB more, or what
`--share-images` says.

**In memory** are the accounts and contracts of today, the latest 1,400 blocks, at most 64 MB of pictures, and for each
older block and each transaction a line in an index: about 200 bytes, or 0.5 GB a year for the blocks. Mining with the
full dataset takes over 1 GB more.

| Option | |
|---|---|
| `--disk GB` | stops the node when the chain takes that much |
| `--images MB` | how much of its owner's pictures it keeps. 0 is for nothing to do with pictures |
| `--share-images MB` | how many pictures of tokens that others uploaded it keeps and gives to everybody. Usually none |
| `--archive` | keeps all signatures, and the state of every block |

**A new node gets the old blocks without signatures too.** It executes each of them, and checks everything but the
signatures that are gone. A block that is younger than two weeks is refused without them.

> **A new node believes the nodes that it meets first.** Somebody could make up a whole past of their own, with their
> own validators, and show it to nodes that have never seen the real one. Every chain with staking has this problem, and
> old blocks without signatures make it easier. So let a new node start from nodes that you trust, such as the built-in
> ones, and compare the hash of a recent block with that of somebody you know. A node that is running can't be fooled
> like that: it refuses any fork that begins more than about 1,000 blocks back, and never leaves a final block.
