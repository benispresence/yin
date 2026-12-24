# Yin

Yin is an Ethereum fork with a hybrid consensus. It starts with 100% proof of work and moves, block by block over one
year, to an even split: half of the blocks from miners and half from stakers. Every account and every validator uses a
post-quantum key. There is no other kind.

One program, `yin`, is the whole node: execution, consensus, miner, validator and JSON-RPC.

> **Status: a working prototype.** It has not been audited, and nobody should put real value on it yet. The
> [known limits](#known-limits) are below.

Yin is written in [Rattle](https://github.com/anthropics/rattle)'s Rust dialect. The same sources build with Rattle, on
x86-64 Linux, and with `rustc`, on any system. The rules that its safety rests on are proved, not only tested:
[docs/PROOFS.md](docs/PROOFS.md) says what that covers and what it doesn't.

## Try it

```sh
cargo build --release
./target/release/yin run --dev
```

This starts a local chain with a block every 2 seconds, four validators, a transition of 100 blocks, and five funded
accounts that the node signs for. Their keys are public.

```sh
export ETH_RPC_URL=http://127.0.0.1:8545
cast block latest
cast rpc yin_consensus          # the mix of work and stake, and what is final
yin schedule 1314000            # how a block will be made
```

## Accounts

An address is the hash of a leanSPHINCS key, so there is nothing for a quantum computer to break. A key file holds the
key, and `yin` signs with it:

```sh
yin key new me.key                                      # prints the address
yin send --key me.key --to 0x... --value 1000000000000000000
yin send --key me.key --create 0x6080...                # deploys a contract
yin key new next.key
yin rotate --key me.key --new next.key                  # the account moves to a new key
```

> **MetaMask, Ledger and Trezor can't sign for Yin.** They only know ECDSA, which a quantum computer breaks. **Never send
> YIN to an address that such a wallet made: nobody can spend from it.** Yin's addresses look the same (`0x` and 40
> digits), so no program can warn you. Only use addresses that `yin key` printed.

[docs/POST_QUANTUM.md](docs/POST_QUANTUM.md) has the details.

## Solidity and tools

Yin runs Solidity contracts at Ethereum's Osaka rules and speaks Ethereum's JSON-RPC. Tools that sign with ECDSA
themselves can't send, but they can let the node sign, as with an unlocked account of go-ethereum:

```sh
yin run --account me.key                                # or --dev, which has accounts
export ETH_RPC_URL=http://127.0.0.1:8545
cast send --unlocked --from 0xYOU 0xTO --value 1ether
forge create src/Token.sol:Token --unlocked --from 0xYOU --broadcast
forge script script/Deploy.s.sol --rpc-url $ETH_RPC_URL --unlocked --sender 0xYOU --broadcast
```

All of these have been tested. Programs on your computer can then spend from that account, so only name keys that you
would give them. The node refuses this to web pages, to AI agents, and when its RPC is open to the network.

Contracts get the addresses that Ethereum's tools predict. Multicall3 and the CREATE2 factory are at their usual
addresses from genesis. **`ecrecover` finds no signer on Yin**, so `permit` and other ECDSA signatures in contracts
always fail.

## Mine and stake

```sh
yin run --mine 0xYOU --threads 8 --dag       # mine with the CPU; 0xYOU must be from `yin key`
yin run --mine 0xYOU --threads 0             # serve eth_getWork to an Ethash miner

yin key new validator.key --validator        # takes some minutes
cast send --unlocked --from 0xYOU 0x0000000000000000000000000000000000000946 'stake(bytes32)' KEY_HASH --value 32ether
yin run --validator validator.key --fees 0xYOU
```

A validator starts 128 blocks after its deposit. `requestExit` and `withdraw` in
[YinStaking.sol](contracts/YinStaking.sol) return the stake after about a week. Signing two blocks for one turn, or two
conflicting votes, burns all of it, so never run one key on two machines.
[docs/CONSENSUS.md](docs/CONSENSUS.md) explains the rules.

## For AI agents

- `POST /mcp` serves the node's methods as tools over the Model Context Protocol, to programs on the same computer.
- `rpc.discover`, or `GET /openrpc.json`, describes every method in a form that machines can read.
- An agent can read everything and send what is already signed, but these tools never sign: not even with `--account`.
  A program that can use the plain JSON-RPC of a node with `--account` can spend.

## Known limits

- **BLS12-381, KZG and blobs are missing.** Precompiles `0x0a` to `0x11` behave as empty accounts, and blob transactions
  are refused. Everything else passes Ethereum's Osaka state tests: 18,167 pass, and all 1,350 failures are in these.
- **The whole chain is in memory,** and a restart executes every block again. That is fine for a test network and not
  for years of blocks. There is no snapshot sync.
- **At most 128 validators are active,** those with the most stake, since post-quantum votes can't be aggregated yet.
- **Peers have to be named** with `--peer`. There are no bootstrap nodes.
- **No WebSocket,** so `eth_subscribe` is missing. Polling and filters work. So are the `debug_` and `trace_` methods.
- **The consensus is new.** It joins two well-known designs. The proofs cover its schedule and its finality, but not how
  mining and staking act on each other, and not the economics.
- **Transactions are large:** about 7 KB and 345,000 gas for a transfer, so a block holds about 85.

## Settings to decide before a launch

These are my defaults, in [src/config.rs](src/config.rs). Each change makes another genesis, so another network.

| | Default |
|---|---|
| Chain ID | 946, which was free on chainid.network in December 2026 |
| Genesis | 2027-01-01 00:00 UTC. No block can be mined before it |
| Block time | 12 seconds |
| Reward | 2 YIN for each block, mined or staked, without an end; base fees are burned |
| Premine | None |
| First difficulty | 2^24 hashes, about 1.4 MH/s at 12 seconds |

## Tests

```sh
scripts/build-rattle.sh         # the Rattle build
cargo test --release            # primitives, consensus, slashing, accounts, staking
scripts/prove.sh                # the proofs, with a Rattle toolchain
tests/network.sh                # three nodes that have to agree, in about a minute
tests/tools.sh                  # Foundry, key files, and what must be refused
contracts/check.sh              # genesis has the code of YinStaking.sol
# Ethereum's tests need its ECDSA transactions, which only this build has:
cargo run --release --features ethereum -- statetest PATH   # execution-spec-tests, fixtures_develop, state_tests
```

## License

LGPL-3.0-or-later. Parts are ported from go-ethereum (LGPL-3.0) and follow leanSpec (MIT), as each file says.
