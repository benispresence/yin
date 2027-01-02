# Yin

Yin is an Ethereum fork with a hybrid consensus. It starts with 100% proof of work and moves, block by block over one
year, to an even split: half of the blocks from miners and half from stakers. Every account and every validator uses a
post-quantum key. There is no other kind.

Coins can be [staked](docs/STAKING.md) for 1 to 5555 days, with no computer to run. Longer pays better. A
stake is an NFT, and with a bond on top it can also [validate](docs/CONSENSUS.md#validating) and earn from blocks.

It has its own [exchange](docs/EXCHANGE.md), with symmetrical and asymmetrical liquidity. A part of every swap's fee burns
YIN, and the node does that by itself with every block.

Every two weeks, the [meme](docs/MEME.md) with the most YIN behind it becomes a token. The node launches it by itself, with
liquidity that nobody can take out, and the tokens' pictures are on IPFS.

Names such as `alice.yin`, collections of pictures, a market for them, and profile pictures are [built in](docs/NFT.md)
too. The pictures are on IPFS, and what they cost burns YIN.

All new coins together, for mining, validating and stakes, are [at most 3.69% a year](docs/CONSENSUS.md#new-coins) once
the first year is over.

One program, `yin`, is the whole node: execution, consensus, miner, validator, JSON-RPC, a block explorer, and pages to
control it all in a browser. A [wallet](docs/WALLET.md) comes with it, as a browser extension and as an Android app.

**New here?** The [wiki](wiki/yin.md) explains everything in plain words, with steps for each task. It is also on the
node's pages and in the wallet, behind the open book at the top.

> **Status: a working prototype.** It has not been audited, and nobody should put real value on it yet. The
> [known limits](#known-limits) are below.

Yin is written in [Rattle](https://github.com/anthropics/rattle)'s Rust dialect. The same sources build with Rattle, on
x86-64 Linux, and with `rustc`, on any system. The rules that its safety rests on are proved, not only tested:
[docs/PROOFS.md](docs/PROOFS.md) says what that covers and what it doesn't.

## Get it

The [downloads](https://github.com/benispresence/yin/releases/latest) need nothing else on your computer:

| | |
|---|---|
| Windows | `yin-windows.zip` |
| Mac | `yin-mac.zip`, for Intel and Apple chips |
| Linux | `yin-linux-x86_64.tar.gz` or `yin-linux-aarch64.tar.gz` |
| Wallet for Chrome, Brave and Edge | `yin-wallet-extension.zip` |
| Wallet for Android | `yin-wallet.apk` |

Unpack it, then double-click `Yin` for the main network, or `Practice` for one with coins to play with. Your browser opens
the node's pages. Windows and Mac warn you the first time, because Yin isn't registered with Microsoft or Apple: the
[wiki](wiki/run.md) says what to do. [GitHub](.github/workflows/build.yml) builds and tests the programs from this source,
and anybody can read how that went. The Android app alone is built elsewhere, because of the key that signs it.

## Build it

With Rust from [rustup.rs](https://rustup.rs), `./Yin.command` on a Mac or on Linux builds Yin the first time, starts the
node, and opens its pages in your browser. For a practice network with coins to play with:

```sh
./Yin.command --dev
```

Or without a browser, also on Windows:

```sh
cargo build --release
./target/release/yin run --dev
```

This starts a local chain with a block every 12 seconds on average, as on the main network, four validators, a transition
of 100 blocks, and five funded accounts that the node signs for. Their keys are public. `--slot 2` makes blocks every 2
seconds, and `--data practice` keeps the chain for the next time.

```sh
export ETH_RPC_URL=http://127.0.0.1:8545
cast block latest
cast rpc yin_consensus          # the mix of work and stake, and what is final
yin schedule 1314000            # how a block will be made
```

## In the browser

The node prints two addresses when it starts:

- **The block explorer,** at `http://127.0.0.1:8545/`: blocks, a countdown to the next one, transactions, accounts,
  token transfers, validators, all stakes with their yields, the pools, the battle of the memes, names, NFTs, what was
  burned, and how far the network has moved from work to stake. Visitors with the Yin wallet can swap, back memes,
  register names and trade NFTs there too.
- **The controls,** at an address with a secret in it: accounts, sending, deploying a contract, mining, validating,
  stakes, swaps, liquidity, memes, names, collections, peers, and stopping the node. Before it signs, the node shows
  what a transaction does and costs.

> **Keep the address of the controls to yourself.** Whoever has it, and can reach your computer, can spend from the
> node's accounts. It only exists while the RPC is on your own computer (`127.0.0.1`), which is the default.

With `--data`, or without `--dev`, the node remembers what you set there.

The pages use few words: the small **i** next to something explains it. [docs/DESIGN.md](docs/DESIGN.md) is about the look,
the fonts and the terminal.

## The wallet

```sh
rustup target add wasm32-unknown-unknown
wallet/build.sh                 # then load build/extension at chrome://extensions, in developer mode
ANDROID_HOME=/path/to/sdk android/build.sh      # makes build/yin-wallet.apk
```

It works like MetaMask, with keys that quantum computers can't break: a recovery phrase, several accounts, tokens,
swaps, memes, names, NFTs, and websites that connect and ask for transactions. It needs a node to talk to, such as your
own. [docs/WALLET.md](docs/WALLET.md) says how to install and use it, and what it can't do.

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
> digits), so no program can tell for sure. Only use addresses from `yin key`, from the node's pages or from Yin's wallet.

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

## Mine and validate

```sh
yin run --mine 0xYOU --threads 8 --dag       # mine with the CPU; 0xYOU must be from `yin key`
yin run --mine 0xYOU --threads 0             # serve eth_getWork to an Ethash miner
```

A validator needs a stake of 364 days or more, and a bond of a quarter of its amount, at least 32 YIN. The easiest way is
the page "Validating" of your node. On the command line:

```sh
TIME=0x0000000000000000000000000000000000000947
STAKING=0x0000000000000000000000000000000000000946
yin key new validator.key --validator                   # takes some minutes
yin key show validator.key --operator 0xYOU             # prints the key hash for this account
cast send --unlocked --from 0xYOU $TIME 'stakeStart(uint256)' 5555 --value 1000ether
cast rpc yin_stakes 0xYOU                           # prints the stake's ID
cast send --unlocked --from 0xYOU $STAKING 'register(bytes32,uint256,uint256)' KEY_HASH FEE_BPS ID --value 250ether
yin run --validator validator.key --fees 0xYOU
```

It begins two days later. Without a computer that is always on, lend the stake to somebody else's validator with
`join(uint256,uint256)`: its number, and your stake's ID. `claim` pays out what the stake has earned from blocks,
`leave` stops, and `withdraw` returns the bond seven days after that.

> **Signing two blocks for one turn, or two conflicting votes, burns every bond behind the validator,** the lent ones too. So
> never run one key on two machines. The stakes themselves can't be burned.

[docs/CONSENSUS.md](docs/CONSENSUS.md) explains the rules.

## Stake

Lock coins for 1 to 5555 days and earn new YIN every day. A longer stake counts more for each of its days, up to three
times as much, and the amount makes no difference to that. It works in the node's pages, in the wallet, and with `cast`:

```sh
TIME=0x0000000000000000000000000000000000000947
cast send --unlocked --from 0xYOU $TIME 'stakeStart(uint256)' 5555 --value 100ether
cast rpc yin_stakes 0xYOU
cast send --unlocked --from 0xYOU $TIME 'stakeEnd(uint256)' ID
```

> **Ending a stake early costs a penalty that can take part of your coins.** One that has validated can't end early at
> all. And don't forget it: from 14 days after its end, it loses a 700th of its value each day.

The page "Stake" shows all stakes, active and ended, and what they earn. One long stake never gets less than the same
coins staked short again and again. That is proved, under the assumptions in [docs/STAKING.md](docs/STAKING.md), which
also has all the rules.

## Swap

"Swap", on the node's pages and in the wallet, swaps YIN and other tokens: choose two tokens, type an amount, and the price
appears. Anybody can make a token, list it by giving the first liquidity, and earn from the swaps:

- **Symmetrical liquidity** works at every price, as in Uniswap v2 and PulseX. A swap costs 0.29%: 0.22% for those who gave
  the liquidity, and 0.07% burns YIN.
- **Asymmetrical liquidity** works between two prices that its owner chooses, as in Uniswap v3. A swap costs 0.01%, 0.05%,
  0.3% or 1%, and a quarter of that burns YIN.

One swap can use both at once. Nobody owns the exchange or gets a part of its fees.
[docs/EXCHANGE.md](docs/EXCHANGE.md) has the rules, the contracts' addresses, and examples for `cast`.

## Meme

"Meme", on the node's pages and in the wallet: create a meme with a picture, or commit YIN to one. A round takes 14
days. Then the meme with the most YIN launches. Half of its billion tokens go to those who committed, in proportion, and
the other half goes into a pool with the YIN. 1% of the YIN burns, and 1% goes to the creator. From all other memes, YIN
can be taken back for 3 days, in full.

Pictures are on IPFS, and a registry on the chain has the path for each token. [docs/MEME.md](docs/MEME.md) has the
rules, the contracts' addresses, and examples for `cast`.

## Names and NFTs

- **Names:** `alice.yin` stands for an address, for 1 YIN a year, or 25 and 100 for the short ones. All of it burns.
- **Collections:** up to 10,000 pictures with elements and their rarity, uploaded or mixed from layers on the page
  "NFTs". One costs 1 YIN, which burns.
- **The market:** for these pictures, for names, and for stakes. 1% of each sale burns, and creators get up to 10%.
- **Profile pictures:** a picture that you own stands for your address in the explorer and the wallet, until you change
  it or sell it.

The pictures are on IPFS and the chain has only their hash. A node gets them when somebody looks, and stores none but
its owner's. [docs/NFT.md](docs/NFT.md) has the rules, the contracts' addresses, and examples for `cast`.

## For AI agents

- `POST /mcp` serves the node's methods as tools over the Model Context Protocol, to programs on the same computer.
- `rpc.discover`, or `GET /openrpc.json`, describes every method in a form that machines can read.
- An agent can read everything and send what is already signed, but these tools never sign: not even with `--account`.
  A program that can use the plain JSON-RPC of a node with `--account` can spend.

## Known limits

- **BLS12-381, KZG and blobs are missing.** Precompiles `0x0a` to `0x11` behave as empty accounts, and blob transactions
  are refused. Everything else passes Ethereum's Osaka state tests: 18,167 pass, and all 1,350 failures are in these.
- **A restart executes every block again,** and a new node executes all of them once. There is no snapshot sync, so both
  take longer the longer the chain is. The accounts and contracts of today are in memory. Of the blocks, only the latest
  1,400 are, if the node has a folder for its files: the main network's always has one.
- **Old blocks have no signatures.** Nodes drop them after two weeks, so that the chain stays small. A new node checks
  everything else in them, and has to start from nodes that it can trust. [More](docs/NETWORK.md#what-a-node-stores)
- **More validators make finality slower.** Post-quantum votes can't be merged into one yet, so blocks carry them all. Up to
  1,023 validators, a block is final in under 20 minutes, and with 100,000 it takes about a day.
- **Only bonds can be burned,** a quarter of what is staked. That is kinder to stakers, and makes an attack cheaper.
- **New nodes find the others through two addresses** that are built in: `shard.work` and `swaysavings.com`. If both were
  away, a node without other addresses would need one with `--peer`. [More](docs/NETWORK.md)
- **No WebSocket,** so `eth_subscribe` is missing. Polling and filters work. So are the `debug_` and `trace_` methods.
- **The consensus is new.** It joins two well-known designs. The proofs cover its schedule and its finality, but not how
  mining and staking act on each other, and not the economics.
- **Transactions are large:** about 7 KB and 345,000 gas for a transfer, so a block holds about 85.

## Settings to decide before a launch

These are the defaults, in [src/config.rs](src/config.rs). Each change but that of the last one makes another genesis, so
another network.

| | Default |
|---|---|
| Chain ID | 496, a perfect number. It was free on chainid.network in December 2026 |
| Genesis | 2027-01-01 00:00 UTC. No block can be mined before it |
| Block time | 12 seconds |
| New coins | At most 3.69% a year: a third each for miners, validators and stakes, once half of the blocks are staked. Base fees are burned |
| Launch | On top in the first year: 4 YIN for each block, falling evenly to 0. That is at most 5.26 million YIN |
| Exchange | Fees of 0.29%, of which 0.07% burn, and of 0.01% to 1%, of which a quarter burns. Its contracts can't change later |
| Memes | One launches every 14 days. 1% of its YIN burns, and 1% goes to its creator. YIN can come back for 3 days. The contracts can't change later |
| Names | 1 YIN a year, 25 with 4 letters and 100 with 3. All of it burns. The contracts can't change later |
| NFTs | 1 YIN for a collection and 0.1 for a profile picture burn, and 1% of each sale. Creators get up to 10%. The contracts can't change later |
| Bond | A quarter of the stake, and at least 32 YIN to run a validator |
| Premine | None |
| First difficulty | 2^20 hashes, which is about 87,000 a second at 12 seconds, or half of a laptop's processor. It never falls below 2^12 |
| Starting addresses | `shard.work:30946` and `swaysavings.com:30946` ([docs/NETWORK.md](docs/NETWORK.md)). They can change at any time |

## Tests

```sh
scripts/build-rattle.sh         # the Rattle build
scripts/package.sh              # the download for this system
tests/download.sh               # starts that download as a user does
tests/join.sh                   # the latest release starts, and joins the main network
cargo test --release            # primitives, consensus, slashing, accounts, stakes, validating, pages
scripts/prove.sh                # the proofs of the node, with a Rattle toolchain
scripts/prove.sh wallet         # the proof of the wallet
tests/network.sh                # three nodes that have to agree, in about a minute
tests/tools.sh                  # Foundry, stakes, key files, and what must be refused
tests/pages.sh                  # the explorer, every link of the wiki, and controls that only the owner can use
tests/validating.sh             # a validator from its key to the return of its bond, and a lent stake
tests/exchange.sh               # pools of both kinds, swaps, what they burn, and liquidity that comes back
tests/meme.sh                   # memes, a launch, YIN that comes back, and pictures on two nodes
tests/pictures.sh               # an upload, another picture before the launch, one that was lost, and who keeps them
tests/nfts.sh                   # names, collections, the market and profile pictures on two nodes
tests/ipfs.sh                   # pictures on IPFS, with IPFS's own program, in Docker
tests/router.sh                 # a home router opens the port, with miniupnpd, in Docker
tests/peers.sh                  # nodes that find each other through one that they all know
tests/silence.sh                # miners take over from missing validators, and validators come back
tests/wallet.mjs                # the wallet's WebAssembly does what the wallet as a program does
tests/extension.mjs             # the browser extension, in a real Chrome
tests/memes.mjs                 # a meme made with the browser extension on the node's page
tests/nfts.mjs                  # names and NFTs, with the browser extension
tests/android.mjs               # the Android app, on an emulator or a phone
contracts/check.sh              # genesis has the code of all contracts
contracts/test.sh               # the contracts of the exchange, the memes and the NFTs with random amounts, with Foundry
# Ethereum's tests need its ECDSA transactions, which only this build has:
cargo run --release --features ethereum -- statetest PATH   # execution-spec-tests, fixtures_develop, state_tests
```

## License

LGPL-3.0-or-later. Parts are ported from go-ethereum (LGPL-3.0) and follow leanSpec (MIT), as each file says.

The contracts in `contracts/exchange` and `contracts/meme` are under the GPL instead, version 2 or 3 or later as each
file says, because parts of them come from Uniswap v2 and v3.
