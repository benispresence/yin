# Your node's pages

A node shows two sets of pages in the browser: a block explorer that everybody may see, and controls that are only for you.

## The two addresses

The node prints both when it starts:

- **The explorer** is at `http://127.0.0.1:8545/`. Visitors with the Yin wallet can swap, back memes, register names and trade NFTs there too.
- **The controls** are at a longer address with a secret in it. There you spend from the accounts that the node has.

> Keep the address of the controls to yourself. Whoever has it, and can reach your computer, can spend your coins.

The secret is a new one after each start, unless the node keeps its settings in a folder. The controls exist only while the node answers nobody but your own computer, which is the default.

## What is where

| Page | What it is for |
|---|---|
| My node | The latest blocks, a countdown to the next one, and what your node does |
| Accounts | Your accounts, sending, deploying a contract, changing a key |
| Mining | Turn mining on or off |
| Validating | Run a validator, or lend a stake to one |
| Network | Other nodes, storage, and stopping the node |
| Explorer | Every block, transaction and account |
| Swap | Swap tokens, give liquidity, see all pools |
| Meme | The battle for the next launch |
| NFTs | Collections, the market, and what you own |
| Names | Register a name |
| Stake | Start and end stakes, and see today's yield |
| Consensus | How far Yin has moved from work to stake, and what is final |

Without the secret you see the explorer, and also the pages for blocks and validators.

## How they work

- **The small i** next to a word explains it. Click it, or point at it.
- **"Review" comes first.** Before the node signs anything, it shows what the transaction does and what it costs. Nothing is sent until you confirm.
- **The logo turns** while something is loading. It leads to the explorer.
- **The search** finds blocks, transactions, addresses and names.
- **Colors:** a black stone is a mined block, a white one is staked, and the pink one is the latest.

## See the pages from another device

Start the node with `--rpc 0.0.0.0:8545`, and open `http://` with your computer's address and `:8545` on the other device. Only do this in a network that you trust. The controls are off then, so nobody can spend.
