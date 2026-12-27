# Programs and AI agents

A node describes itself to programs, so an AI agent can find out what it can do without reading a manual.

## For AI agents

- **Tools:** `http://127.0.0.1:8545/mcp` offers the node's methods over the Model Context Protocol, to programs on the same computer.
- **A description of every method** is at `/openrpc.json`, and `rpc.discover` returns it too.

An agent can read everything and send what is already signed. These tools never sign, so an agent can't spend your coins through them.

> A program that uses the plain JSON-RPC of a node that was started with `--account` can spend from that account.

## Yin's own methods

Everything from Ethereum's `eth_` methods works as usual, except subscriptions. On top there are, among others:

| Method | What it tells |
|---|---|
| `yin_consensus` | The mix of work and stake, and what is final |
| `yin_staking`, `yin_stakes` | Today's yield, and the stakes of an account |
| `yin_quoteStake` | What a stake would get |
| `yin_quoteSwap` | The best way for a swap |
| `yin_exchange`, `yin_pools` | What was burned, and all pools |
| `yin_memes`, `yin_meme` | The battle, and one meme |
| `yin_resolveName` | What a name stands for, or what it costs |
| `yin_collections`, `yin_nft`, `yin_market` | Collections, one NFT, and what is for sale |
| `yin_getTransactions` | What an account did |

## An example

```
curl -s http://127.0.0.1:8545 -H 'content-type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"yin_resolveName","params":["alice"]}'
```
