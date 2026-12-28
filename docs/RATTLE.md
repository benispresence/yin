# Rattle

[Rattle](https://github.com/anthropics/rattle) is Anthropic's language for programs whose correctness can be proved. It
accepts two kinds of source: its own `.rt` files, which can carry contracts, and `.rs` files in its Rust dialect.

Yin is written in that dialect, with the standard library and nothing else: no external crates, no build scripts, and no
`unsafe` code but one line that asks Windows for randomness, in `src/os.rs`.

## Building with Rattle

Rattle runs on x86-64 Linux only. On a Mac or on Windows, use a container. The [downloads](../README.md#get-it) for all
systems are made with `rustc`.

```sh
RATTLE=/path/to/rattle-x86_64-linux scripts/build-rattle.sh
```

Anthropic publishes no binary, and its bootstrap takes 4 to 6 hours on 12 cores with 32 GB of memory. The builds here
used the toolchain of the Rattle Foundation, version 0.1.0-preview.2, from
[rattle-foundation/rattle](https://github.com/rattle-foundation/rattle) at commit af85f4ed. Volunteers maintain that
modified copy. It is not affiliated with Anthropic, and nobody has audited it. Before anything of value depends on a
binary, build the compiler yourself.

`BUILD.bazel` is for those who have Rattle's repository in Bazel as `@rattle`. It has not been run yet.

## Proving with Rattle

```sh
RATTLE=/path/to/rattle-x86_64-linux scripts/prove.sh
```

This proves the whole node and leaves the proved program in `build/prove/node/target/prove/bin/yin`. It needs Python 3.11
and about 4 GB of memory, and takes about 10 minutes. `scripts/prove.sh wallet` does the same for the wallet, in a few
minutes. Neither needs a network. [PROOFS.md](PROOFS.md) says what is proved.

The node's sources are `.rs` files, for which Rattle proves safety by itself. The functions in `verified/` are `.rt`
files, which can also carry contracts. For the proof, they take the place of their copies in `src/`. The proof kit only
takes source files, so the script writes the style sheets, the fonts, the pages' scripts and the list of words into the copy
that it proves, where `include_str!` and `include_bytes!` have them. No single file can be larger than 64 KB, which is
why the fonts hold only the letters that Yin needs.

## What isn't Rattle

Rattle makes programs for x86-64 Linux. It can't make WebAssembly or anything for a phone, and a program that others call
into can't be proved. So:

| Part | Written in | Made by |
|---|---|---|
| The node with its explorer and controls | Rattle's dialect | Rattle on Linux, `rustc` elsewhere |
| The wallet: keys, signing, transactions, screens, what websites may do | Rattle's dialect | `rustc`, as WebAssembly |
| `wallet/src/lib.rs`: a few lines that hand text in and out of the WebAssembly | Rust with `unsafe` | `rustc` |
| The wallet's page and the extension's scripts: drawing, storage, the password's encryption, HTTP | JavaScript | The browser |
| The Android app's window, storage and HTTP | Java | The Android SDK |
| `live.js`, which refreshes the node's pages. They work without it | JavaScript | The browser |

Rattle proves the wallet as a program (`wallet/src/main.rs`), from the same files. `tests/wallet.mjs` plays a session to
the WebAssembly and to that program, and compares every byte of the answers.

## What has been checked

In December 2026, with the toolchain above:

| | Result |
|---|---|
| `scripts/prove.sh` | The whole node, all contracts and all theorems are proved |
| Genesis of the main network | The proved program has the same hash as the one from `rustc` |
| `tests/network.sh` | Three nodes of the proved program agree and finalize |
| Accounts | The proved program sends, deploys a contract and moves to a new key. The old key then fails |

Ethereum's state tests, the unit tests and `tests/tools.sh`, which uses Foundry, run with the `rustc` build. The state
tests gave the same results with a Rattle build of an earlier version. `scripts/build-rattle.sh` makes a faster program,
but proves nothing. `Cargo.toml` sets what the dialect always does: overflow panics, and a panic aborts.

## What could be proved next

1. `rlp.rs`: decoding inverts encoding, and only one encoding of each item is accepted.
2. `chain.rs`: the difficulty and the base fee stay within their bounds.
3. `stake.rs`: finality while validators join and leave.
