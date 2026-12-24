# Rattle

[Rattle](https://github.com/anthropics/rattle) is Anthropic's language for programs whose correctness can be proved. It
accepts two kinds of source: its own `.rt` files, which can carry contracts, and `.rs` files in its Rust dialect.

Yin is written in that dialect, with the standard library and nothing else: no external crates, no `unsafe` code, no
build scripts.

## Building with Rattle

Rattle runs on x86-64 Linux only. On a Mac, use a container.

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

This proves the whole node and leaves the proved program in `build/prove/target/prove/bin/yin`. It needs Python 3.11 and
about 4 GB of memory, and takes about 10 minutes. It needs no network. [PROOFS.md](PROOFS.md) says what is proved.

The node's sources are `.rs` files, for which Rattle proves safety by itself. The functions in `verified/` are `.rt`
files, which can also carry contracts. For the proof, they take the place of their copies in `src/`.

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
