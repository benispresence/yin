# Fees

Every transaction pays for the work that it causes. The work is counted in gas, and each unit of gas has a price in YIN.

## What a transaction costs

| | About |
|---|---|
| Sending YIN | 345,000 gas |
| A swap | 370,000 to 410,000 gas |

Most of that is for the signature that quantum computers can't forge. On Ethereum, where signatures are small, a transfer takes 21,000 gas.

At a price of 1 gwei, sending YIN costs 0.000345 YIN. A gwei is a billionth of a YIN. The wallet and the pages always show the fee before you confirm.

## Where it goes

- **The base fee** burns. Each block sets it anew: it rises when blocks are more than half full, and falls when they are emptier.
- **The tip** goes to whoever makes the block. A higher one can get you into a block sooner when many are waiting.

You see two numbers: what it will probably cost, and what it can cost at most. You never pay more than the second.

## If a transaction fails

What it wanted to do doesn't happen, but the network fee is gone, because the work was done. The pages try each transaction before you sign, so this is rare. It happens mostly when a price moves in the meantime.

## How much fits

A block has room for 30 million gas, or about 85 transfers. That is about 7 in a second.
