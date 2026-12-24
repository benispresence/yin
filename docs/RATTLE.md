# Rattle

[Rattle](https://github.com/anthropics/rattle) is Anthropic's language for programs whose correctness can be proved. It
accepts two kinds of source: its own `.rt` files, which can carry contracts, and `.rs` files in its Rust dialect.

Yin is written in that dialect, with the standard library and nothing else: no external crates, no `unsafe` code, no
build scripts.

## What has been checked

- The sources compile with `rustc`, and all test results in this repository come from that build. `Cargo.toml` sets what
  the dialect always does: overflow panics, and a panic aborts.
- Every library method and macro that the sources use has a namesake in Rattle's library, at commit 3237c149.
- **Yin has not been compiled with Rattle yet.** Expect some errors when it first is. Nothing in Yin is proved.

## Building with Rattle

Rattle runs on x86-64 Linux only, and Anthropic publishes no binary. Its bootstrap takes 4 to 6 hours on 12 cores with
32 GB of memory. With its repository available to Bazel as `@rattle`:

```sh
bazel build //:yin
```

Rattle is a research preview. Its README says that it is not maintained and has had no security audit.

## Where proofs would help first

A module gets contracts by being renamed from `.rs` to `.rt`, with `#![dialect(Rust)]` at its top. Good first ones, as
each is small and pure:

1. `schedule.rs`: the count of proof-of-stake blocks is the sum of the shares, rounded down.
2. `rlp.rs`: decoding inverts encoding, and only one encoding of each item is accepted.
3. `stake.rs`: an honest validator's votes never conflict.
