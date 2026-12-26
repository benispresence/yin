# The exchange

Yin comes with its own exchange. It is part of the first block, so there is nothing to deploy. Anybody can swap tokens,
give liquidity and earn from it, and list any token. Nobody owns it: it has no operator, no switch, and no share for
developers. A part of every swap's fee burns YIN, and the node does the burning by itself, with every block.

Other exchanges can run on Yin as ordinary contracts, and can [burn YIN in the same way](#burning).

## How to use it

- **On your node's pages:** "Swap". Choose two tokens and type either amount: the other one, the price, and what burns
  appear while you type. Nothing is sent before you have seen it all and confirmed it. The round arrow turns the swap
  around, and the button with the sliders sets how much worse the price may get. "Liquidity" is for those who give, and
  "Pools" shows all pools.
- **On the pages that a node shows to everybody:** "Swap" too, for visitors with the Yin wallet in their browser. The node
  prepares the swap, and the wallet shows what it does and signs it.
- **In the wallet:** the button "Swap", in the extension and on Android. It knows YIN and the tokens that you have added.
  To give liquidity, use your node's pages.
- **On the command line,** see [below](#for-programs).

A swap can go through pools of both kinds at once. The node looks for the way that gives the most: through up to three
pools in a row, and split over several ways in steps of a tenth. If the price moves further than you allowed before a
block has it, or if that takes more than 30 minutes, the swap fails and nothing is swapped. The approval of the token
and the swap are one transaction with one signature, and the approval is for just this amount.

> **Anybody can make a token with any name.** Check the address. The pages mark a token that calls itself YIN and isn't,
> but they can't know which of two tokens called GOLD is the one that you mean.

## Two kinds of liquidity

| | Symmetrical | Asymmetrical |
|---|---|---|
| Works | At every price | Between two prices that you choose |
| You give | The same value of both tokens | Any mix, by where the price is in your range |
| Fee of a swap | 0.29% | 0.01%, 0.05%, 0.3% or 1%, by the pool |
| Of that, for the liquidity | 0.22% | Three quarters |
| Of that, burned | 0.07% | A quarter |
| Fees | Stay in the pool, so your part grows | Are kept apart, and you take them out |
| Your part is | A token like any other | An NFT |
| The design of | Uniswap v2, and PulseX | Uniswap v3 |

Asymmetrical liquidity earns more for the same coins as long as the price is in its range, and nothing outside of it.

> **Giving liquidity can lose.** When the price moves, a pool ends with more of the token that lost value. Taken out then,
> the two are worth less than if you had kept them, and the fees may not make up for that. A narrow range feels it more.

## Burning

**In pools with YIN,** the burned part leaves the pool as YIN in the swap itself. If the other token came in, the part is
turned into YIN inside the pool, at its price.

**In pools without YIN,** the burned part leaves in the token that came in. Then the node sells it for YIN in that token's
symmetrical pool with YIN. If there is none, it waits until there is.

**After the transactions of every block,** the node calls the [burner](../contracts/exchange/YinBurn.sol) and then takes
all YIN that the burner has out of the world. Nobody has to call anything or pay for it, as with the daily pay of the
stakes. The block explorer shows how much each block burned, and the count of all coins goes down by it.

**Anybody can burn YIN** by sending it to the burner at `0x…0948`, and so can any other exchange. It is gone with the
same block.

### Why the sales can't be milked

The node's sales are known in advance, and those who know of a sale could move the price first and buy cheaply. So:

- One sale takes at most a 5000th of the pool's tokens. A block sells at most four tokens, once each.
- There is no sale while the price is more than 5% below the token's own average of at least the last half hour, and up
  to a day. For a new token, the first sale waits for that half hour.
- A sale has to bring more than its gas would cost.

Moving the price by up to 5% and back costs more than such a sale could bring, even for somebody who owns all liquidity
of the pool and so gets most of the fees back. Test runs with random pushes of every size found none that pays. The
limit of a 5000th alone was not enough: those tests found a way to earn from it, which is why the average is there.

## Next to PulseX and Uniswap

The fee and its split are those of
[PulseX](https://scan.pulsechain.com/address/0x29eA7545DEf87022BAdc76323F373EA1e707C523)'s second version: 0.29%, of
which 0.22% stay and 0.07% buy and burn. The differences:

| | PulseX | Yin |
|---|---|---|
| Who starts the burning | An account that is allowed to | The node, with every block |
| What burns | PLSX, a token of its own | YIN itself |
| A part for developers | Yes, before the burning | None |

Asymmetrical pools compute as Uniswap's v3 does. Random runs of the two next to each other gave the same amounts, prices
and liquidity to the last digit, apart from the burned quarter. Two things are left out: flash loans in asymmetrical
pools, and `permit`, which needs signatures that Yin doesn't have.

## For programs

| Address | Contract |
|---|---|
| `0x…0948` | [YinBurn](../contracts/exchange/YinBurn.sol), what is sent here is burned |
| `0x…0949` | [WrappedYin](../contracts/exchange/WrappedYin.sol), YIN as a token, one for one |
| `0x…094a` | [SymmetricalFactory](../contracts/exchange/Symmetrical.sol), with the calls of Uniswap's v2 factory |
| `0x…094b` | [AsymmetricalFactory](../contracts/exchange/Asymmetrical.sol), with the calls of Uniswap's v3 factory |
| `0x…094c` | [YinRouter](../contracts/exchange/Router.sol), for swaps through both kinds and for symmetrical liquidity |
| `0x…094d` | [YinPositions](../contracts/exchange/Positions.sol), the NFTs of asymmetrical liquidity |
| `0x…094e` | [YinQuoter](../contracts/exchange/Quoter.sol), what a way through the pools gives |

The dots stand for zeros. The address 0 means YIN in calls to the router. A way through the pools is a token, a fee, a
token, and so on: the fee in three bytes, in millionths, and 0 for the symmetrical pool.

```sh
ROUTER=0x000000000000000000000000000000000000094c
YIN=0x0000000000000000000000000000000000000000
WYIN=0x0000000000000000000000000000000000000949

# A pool of 1000 YIN and 500 of a token with 18 decimal places. The last number is until when it may happen.
cast send --unlocked --from $YOU $TOKEN 'approve(address,uint256)' $ROUTER 500ether
cast send --unlocked --from $YOU $ROUTER --value 1000ether \
    'addLiquidity((address,address,uint256,uint256,uint256,uint256,address,uint256))' \
    "($YIN,$TOKEN,$(cast to-wei 1000),$(cast to-wei 500),0,0,$YOU,9999999999)"

# What 2 YIN would get, and by which way
cast rpc yin_quoteSwap YIN $TOKEN $(cast to-hex $(cast to-wei 2))

# Swapping them in the symmetrical pool, for at least 0.99 of the token
cast send --unlocked --from $YOU $ROUTER --value 2ether \
    'swapIn((address,address,(uint256,bytes)[],uint256,address,uint256))' \
    "($YIN,$TOKEN,[($(cast to-wei 2),$(cast concat-hex $WYIN 0x000000 $TOKEN))],$(cast to-wei 0.99),$YOU,9999999999)"

# Burning 1 YIN
cast send --unlocked --from $YOU 0x0000000000000000000000000000000000000948 --value 1ether
cast rpc yin_exchange
```

| Method | Gives |
|---|---|
| `yin_exchange` | What was burned, in all and in a day, and what the pools hold |
| `yin_pools` | All pools, or those of one token |
| `yin_quoteSwap` | The best way for a swap and what it gives. With your address, also the calls to sign |
| `yin_liquidity` | What an account has in pools, with its fees |

AI agents have the same methods [as tools](../README.md#for-ai-agents). A swap through one or two pools costs 370,000 to
410,000 gas. Most of that is for the signature: a plain transfer costs 345,000.

## What is checked

- **Proved:** burning never takes from those who gave symmetrical liquidity. After each swap, the product of the two
  amounts in the pool is at least what it was, although the burned part has left
  ([`the_pool_never_shrinks`](../verified/proofs/Pool.antt)). The theorem is about the contract's arithmetic, and tests
  compare the two.
- **Tested with random amounts, 1,000 times each:** quotes are what swaps then give, positions can always be paid out, and
  manipulating the sales loses money. `contracts/test.sh` runs these.
- **Tested in the node:** every balance and the count of all coins after blocks that burn, chains that replace each
  other, and restarts.

It has not been audited. The contracts can't be changed after the launch, so a mistake in them would stay.
