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

## What has been checked

In December 2026, the sources compiled with that toolchain without an error or a change. The program that it made, with
`-O3`, was compared with the one from `rustc`:

| | Result with Rattle |
|---|---|
| Genesis of the main network | The same hash |
| Ethereum's Osaka state tests | The same: 18,167 pass, and all 1,350 failures are in the missing BLS12-381, KZG and blobs |
| Two nodes with two of four validators each | They agree and finalize |
| A move to a leanSPHINCS key, and a transfer with it | They work, and use the same gas |

The unit tests, `tests/network.sh` and the tests with Foundry have only run with the `rustc` build.

The Rattle build is `--unproved`: the compiler checks types and borrows, as `rustc` does, and no theorem covers the
program. `Cargo.toml` sets what the dialect always does: overflow panics, and a panic aborts.

## Where proofs would help first

A module gets contracts by being renamed from `.rs` to `.rt`, with `#![dialect(Rust)]` at its top. Good first ones, as
each is small and pure:

1. `schedule.rs`: the count of proof-of-stake blocks is the sum of the shares, rounded down.
2. `rlp.rs`: decoding inverts encoding, and only one encoding of each item is accepted.
3. `stake.rs`: an honest validator's votes never conflict.
