# Swap

Yin has its own exchange. Choose two tokens, type an amount, and see the price before you confirm.

Nobody owns it or gets a part of its fees. A part of every swap burns YIN.

## Swap two tokens

1. Open [Swap](/swap) on a node, or "Swap" in the wallet.
2. Choose what you pay and what you want to receive.
3. Type either amount. The other one, the price and what burns appear while you type.
4. Press the button at the bottom, check everything, and confirm.

The round arrow turns the swap around. "25%", "50%" and "Max" fill in a part of what you have.

## If the price moves

The price can change until a block has your swap. "Slippage", behind the button with the sliders, says how much worse it may get. If it gets worse than that, the swap fails, you keep your tokens, and only the network fee is gone. The same happens if no block has it after 30 minutes.

A page warns you if your swap itself moves the price by much. Then a smaller amount gets a better price.

## Find a token

Search for its name, or enter its address with `0x…`.

> Anybody can make a token with any name. Check its address before you buy. A token that calls itself YIN and isn't is marked, but nobody can say which of two tokens called GOLD you mean.

## What it costs

| Pool | Fee | Burns | To those who gave the liquidity |
|---|---|---|---|
| Symmetrical | 0.29% | 0.07% | 0.22% |
| Asymmetrical | 0.01%, 0.05%, 0.3% or 1% | a quarter of the fee | three quarters of the fee |

You don't have to choose a pool. The node looks for the way that gives you the most: through one or more pools, or split over several. On top comes the usual [network fee](fees.md).

## Swap without a node of your own

Open the public pages of any node in a browser with the Yin wallet, choose "Swap" and press "Connect wallet". The node prepares the swap, and your wallet shows what it does before it signs.
