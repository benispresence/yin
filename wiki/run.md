# Run a node

A node is your own copy of Yin. It checks every block itself, so you don't have to trust anybody, and it has the pages for everything else.

It runs on Windows, Mac and Linux, and needs little: about 20 MB of memory at the beginning, and some GB of disk after a year. Mining needs more.

## Get it

1. Open the [downloads](https://github.com/benispresence/yin/releases/latest).
2. Take `yin-windows.zip`, `yin-mac.zip`, or the file for Linux. If your Linux computer has an ARM processor, take the one with `aarch64`.
3. Unpack it. On Windows, unpack the whole file before you open anything in it.

**Your computer warns you the first time,** because Yin isn't registered with Microsoft or Apple:

- **Windows:** choose "More info", then "Run anyway". Some virus scanners dislike every program that can mine.
- **Mac:** open System Settings, then "Privacy & Security", and choose "Open Anyway". It can ask twice.

Only do this with a file from that page. `SHA256SUMS` there lists what each file must hash to.

You can also build it yourself: get the source, install Rust from [rustup.rs](https://rustup.rs), and run `./Yin.command`, or `cargo build --release` on Windows.

## Start the practice network

It is only on your computer. It has five accounts with a million play YIN each, and four validators.

1. Double-click `Practice.cmd` on Windows, or `Practice.command` on a Mac. On Linux, run `./Practice.command` in a terminal.
2. Your browser opens your node's pages. Everything works there as on the main network.

It forgets everything when it stops. In a terminal, you can add options, such as `--data practice` to keep the chain:

| Option | What it does |
|---|---|
| `--slot 2` | A block every 2 seconds instead of 12 |
| `--day 60` | How many seconds a day of staking takes. 60 is the default |
| `--transition 100` | How many blocks it takes until half of them are staked |
| `--data practice` | Keeps the chain in the folder `practice` |

## Start the main network

1. Double-click `Yin.cmd` on Windows, or `Yin.command` on a Mac. On Linux, run `./Yin.command` in a terminal.
2. Your browser opens your node's pages. The node looks for others by itself. "Peers" shows how many it has found.
3. Your computer may ask whether Yin can accept connections. Say yes if you want other nodes to reach yours.

The first block can't come before January 1, 2027, 00:00 UTC.

## Stop it

Press Ctrl+C in the terminal, close its window, or use "Stop the node" on the page [Network](/network). On the main network, nothing is lost.

## Good to know

- **One at a time:** both networks use the same port. To run two nodes, give one of them other ports with `--rpc 127.0.0.1:8546 --p2p 127.0.0.1:30947`.
- **Your files** are in the folder `Yin` in your home folder: the chain, your settings, and the keys that you made on the pages. Whoever has a key file can spend from it, so [keep a copy](keys.md#keep-your-key-files-safe). If you built Yin yourself, they are in the folder `data` next to it.
- **A new version:** stop Yin, download the new one, and start that. It goes on with the same files.
- **A restart takes longer** the longer the chain is, because the node checks every block again.
- **All options:** `yin help` lists them.
