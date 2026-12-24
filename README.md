# Yin

Yin is an Ethereum fork with a hybrid consensus. It starts with 100% proof of work and moves, block by block over one
year, to an even split: half of the blocks from miners and half from stakers. Validators sign with a post-quantum
scheme from the start, and any account can switch to one.

One program, `yin`, is the whole node: execution, consensus, miner, validator and JSON-RPC.

> **Status: a working prototype.** It has not been audited, and nobody should put real value on it yet. The
> [known limits](#known-limits) are below.

Yin is written in [Rattle](https://github.com/anthropics/rattle)'s Rust dialect. The same sources build with Rattle, on
x86-64 Linux, and with `rustc`, on any system. Nothing in it is proved yet: see [docs/RATTLE.md](docs/RATTLE.md).

## Try it

```sh
cargo build --release
./target/release/yin run --dev
```

This starts a local chain with a block every 2 seconds, four validators, a transition of 100 blocks, and the funded
accounts that Hardhat and Foundry use. Their keys are public.

```sh
export ETH_RPC_URL=http://127.0.0.1:8545
cast block latest
cast rpc yin_consensus          # the mix of work and stake, and what is final
yin schedule 1314000            # how a block will be made
```

## Wallets and tools

Yin speaks Ethereum's JSON-RPC, transaction formats and address format, so Ethereum's tools work with it. In MetaMask,
add a network by hand:

| | Main network | `--dev` |
|---|---|---|
| RPC URL | `http://127.0.0.1:8545` | `http://127.0.0.1:8545` |
| Chain ID | `946` | `94646` |
| Symbol | `YIN` | `YIN` |

Ledger and Trezor sign for any EVM chain ID through a wallet such as MetaMask, with their Ethereum apps. They may show
an unknown network. Deploying and calling Solidity contracts has been tested with Foundry. MetaMask itself, Ledger and
Trezor have not been tested yet.

Contracts run at Ethereum's Osaka rules. Multicall3 and the CREATE2 factory are at their usual addresses from genesis.

## Post-quantum accounts

Yin has EIP-8141 frame transactions and the leanSPHINCS signature scheme, both taken from Ethereum's own work. An
account keeps its address and balance when it moves to such a key:

```sh
yin key new me.key
YIN_ECDSA_KEY=0x... yin pq migrate --key me.key
yin pq send --key me.key --from 0x... --to 0x... --value 1000000000000000000
```

**This can't be undone with the old key.** Once an account has moved, its ECDSA key stops working. MetaMask, Ledger and
Trezor can only sign with ECDSA, so they can't use that account any more. Until it moves, an account is exactly as safe
from quantum computers as it is on Ethereum: it isn't. [docs/POST_QUANTUM.md](docs/POST_QUANTUM.md) has the details.

## Mine and stake

```sh
yin run --mine 0xYOU --threads 8 --dag       # mine with the CPU
yin run --mine 0xYOU --threads 0             # serve eth_getWork to an Ethash miner

yin key new validator.key --validator        # takes some minutes
cast send 0x0000000000000000000000000000000000000946 'stake(bytes32)' KEY_HASH --value 32ether ...
yin run --validator validator.key --fees 0xYOU
```

A validator starts 128 blocks after its deposit. `requestExit` and `withdraw` in
[YinStaking.sol](contracts/YinStaking.sol) return the stake after about a week. Signing two blocks for one turn, or two
conflicting votes, burns all of it, so never run one key on two machines.
[docs/CONSENSUS.md](docs/CONSENSUS.md) explains the rules.

## For AI agents

- `POST /mcp` serves the node's methods as tools over the Model Context Protocol, to programs on the same computer.
- `rpc.discover`, or `GET /openrpc.json`, describes every method in a form that machines can read.
- The node never holds an account's key, so an agent that can reach it can't spend anything by itself.

## Known limits

- **BLS12-381, KZG and blobs are missing.** Precompiles `0x0a` to `0x11` behave as empty accounts, and blob transactions
  are refused. Everything else passes Ethereum's Osaka state tests: 18,167 pass, and all 1,350 failures are in these.
- **The whole chain is in memory,** and a restart executes every block again. That is fine for a test network and not
  for years of blocks. There is no snapshot sync.
- **At most 128 validators are active,** those with the most stake, since post-quantum votes can't be aggregated yet.
- **Peers have to be named** with `--peer`. There are no bootstrap nodes.
- **No WebSocket,** so `eth_subscribe` is missing. Polling and filters work. So are the `debug_` and `trace_` methods.
- **The consensus is new.** It joins two well-known designs, but nobody has analysed the combination.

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
cargo test --release            # primitives, consensus, slashing, frames, staking
tests/network.sh                # three nodes that have to agree, in about a minute
contracts/check.sh              # genesis has the code of YinStaking.sol
yin statetest PATH              # ethereum/execution-spec-tests, fixtures_develop, state_tests
```

## License

LGPL-3.0-or-later. Parts are ported from go-ethereum (LGPL-3.0) and follow leanSpec (MIT), as each file says.
