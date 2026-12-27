# Build with Solidity

Yin runs Ethereum's contracts and speaks its JSON-RPC, so Foundry, viem and ethers work. Only signing is different.

## Deploy a contract

1. Start the practice network: `./Yin.command --dev`.
2. Let Foundry talk to it, and let the node sign:

```
export ETH_RPC_URL=http://127.0.0.1:8545
YOU=$(cast rpc eth_accounts | jq -r '.[0]')
forge create src/Token.sol:Token --unlocked --from $YOU --broadcast
cast send --unlocked --from $YOU 0xTO --value 1ether
```

Or without tools: compile the contract, open [Accounts](/accounts), press "Deploy", and paste its bytecode or the JSON file that Foundry or Hardhat made.

On the main network, `yin run --account me.key` lets programs on your computer spend from that key. Only name keys that you would give them.

## What is different

| | On Yin |
|---|---|
| Transactions | only type 6, which EIP-8141 describes, with a leanSPHINCS signature |
| `ecrecover` | never finds a signer. So `permit`, "Sign in with Ethereum" and gasless orders fail |
| Gas of a transfer | about 345,000 instead of 21,000 |
| Rules | those of Ethereum's Osaka, without BLS12-381, KZG and blobs |
| WebSocket | missing, so ask again instead of `eth_subscribe` |

Contracts get the addresses that Ethereum's tools predict. Multicall3 and the CREATE2 factory are at their usual addresses.

## Connect a website to the wallet

The extension is an EIP-1193 provider and announces itself as EIP-6963 describes. It is also at `window.yin`.

```
const [account] = await window.yin.request({ method: "eth_requestAccounts" });
const hash = await window.yin.request({
  method: "eth_sendTransaction",
  params: [{ from: account, to: "0x…", value: "0xde0b6b3a7640000" }],
});
```

It signs transactions, but no free texts: `personal_sign` and `eth_signTypedData` are refused.

## Networks

| | Chain ID | RPC |
|---|---|---|
| Main | 946 | `http://127.0.0.1:8545` |
| Practice | 94646 | `http://127.0.0.1:8545` |

## Burn YIN in your contract

Send YIN to `0x0000000000000000000000000000000000000948`. The node takes it out of the world with the same block.
