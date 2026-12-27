# Keys that quantum computers can't break

Every account on Yin has a leanSPHINCS key. Its signatures rest only on a hash function, which quantum computers can't break in any way that is known.

Bitcoin and Ethereum use elliptic curves today. A large enough quantum computer could work out the secret key from what is on their chains. Nobody has such a computer yet.

## Your address

The address is made from the key, like Ethereum's: `0x` and 40 digits. That is why addresses of both look the same.

## Why MetaMask and Ledger don't work

They can only sign with elliptic curves, and Yin accepts no such signature. So an address that they made is of no use here.

> Never send YIN to an address from MetaMask, Ledger or Trezor. Nobody can ever spend from it, and no program can warn you for sure.

## A key can sign a limited number of times

| Key | Signatures |
|---|---|
| Of an account | 130,687 |
| Of a validator | 33,981,680 |

For an account, that is 35 a day for ten years. The wallet and the key file count them, and warn you in time. On your node, "Change key" then moves the account to a new key, and its address stays the same. In the wallet, move to another account.

## Keep your key files safe

- A key file from a node isn't encrypted. Whoever has it can spend from the account, and without it nobody can.
- Keep one copy offline. On the main network, the files are in the folder `data/keys`, and the page [Accounts](/accounts) names them.
- Use each key in one place only. Two copies that both sign lose count, and that makes the key unsafe.
- After you have restored a file from a copy, use "Change key".

## Change a key

1. Open [Accounts](/accounts) on your node, and press "Change key" next to the account.
2. The new key takes over with one of the next blocks. Keep both files until the page says that it has.

The address, the coins and everything else stay. The old key never works again.

## What stays open

Contracts can still use old cryptography inside, and an address has 160 bits, which is less than the signatures themselves offer. Both are far out of reach today. [How safe Yin is](safety.md) has more.
