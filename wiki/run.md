# Run a node

A node is your own copy of Yin. It checks every block itself, so you don't have to trust anybody, and it has the pages for everything else.

It runs on a Mac or on Linux, and needs little: about 20 MB of memory at the beginning, and some GB of disk after a year. Mining needs more.

## Start the practice network

It is only on your computer. It has five accounts with a million play YIN each, and four validators.

1. Open a terminal in Yin's folder.
2. Run `./Yin.command --dev`. The first time, it builds the program, for which it needs Rust from [rustup.rs](https://rustup.rs).
3. Your browser opens your node's pages. Everything works there as on the main network.

It forgets everything when it stops. To keep the chain, add `--data practice`.

| Option | What it does |
|---|---|
| `--slot 2` | A block every 2 seconds instead of 12 |
| `--day 60` | How many seconds a day of staking takes. 60 is the default |
| `--transition 100` | How many blocks it takes until half of them are staked |
| `--data practice` | Keeps the chain in the folder `practice` |

## Start the main network

1. Double-click `Yin.command`, or run it in a terminal without options.
2. Your browser opens your node's pages. The node looks for others by itself. "Peers" shows how many it has found.
3. A Mac may ask whether Yin can accept connections. Say yes if you want other nodes to reach yours.

The first block can't come before January 1, 2027, 00:00 UTC.

## Stop it

Press Ctrl+C in the terminal, close its window, or use "Stop the node" on the page [Network](/network). On the main network, nothing is lost.

## Good to know

- **One at a time:** both networks use the same port. To run two nodes, give one of them other ports with `--rpc 127.0.0.1:8546 --p2p 127.0.0.1:30947`.
- **Your files** are in the folder `data`: the chain, your settings, and the keys that you made on the pages. Whoever has a key file can spend from it, so [keep a copy](keys.md#keep-your-key-files-safe).
- **A restart takes longer** the longer the chain is, because the node checks every block again.
- **All options:** `yin help` lists them.
