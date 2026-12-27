# New coins and burning

All new YIN together, for miners, validators and stakes, is at most 3.69% a year. What burns comes off that.

## Where new coins come from

Each day, at most 99 millionths of all coins are made:

| For | Of all coins, a day | A year |
|---|---|---|
| Blocks: miners and validators | 66 millionths | 2.4% |
| Stakes | 33 millionths | 1.2% |
| Together | 99 millionths | 3.69% at most |

- **Miners** get the pay of their blocks in full.
- **Validators and stakes** share theirs by the square root of how many shares there are. If only a quarter of all possible shares is there, half of the pot is paid out.
- **What isn't paid out is never made.** So the real number is usually below 3.69%.

That a year never makes more is [proved](safety.md#what-is-proved).

## The first year

Yin starts without any coins, and nobody got some in advance. 3.69% of nothing is nothing, so each block of the first year makes extra coins: 4 YIN at first, and evenly less with every block down to 0. That is at most 5.26 million YIN in all. After it, the cap holds without exception.

## What burns YIN

Burned coins are gone for good, and the number of all coins goes down.

| | How much burns |
|---|---|
| [Transactions](fees.md) | the base fee of each one |
| [Swaps](swap.md) | 0.07% in symmetrical pools, and a quarter of the fee in asymmetrical ones |
| [A meme's launch](meme.md) | 1% of its YIN |
| [Names](names.md) | all that they cost |
| [Collections](create.md) | the 1 YIN for creating one |
| [Sales of NFTs](nfts.md) | 1% of the price |
| [Profile pictures](nfts.md#use-a-picture-as-your-profile-picture) | the 0.1 YIN for choosing one |
| [Penalties of stakes](stake.md#end-a-stake) | half |
| [Bonds](validate.md#what-you-can-lose) of validators that break a rule | all |
| The pay of validators who didn't vote | all |

If more burns than is made, there are fewer YIN than before.

The node burns by itself with every block. Anybody can burn YIN by sending it to the burner, `0x0000000000000000000000000000000000000948`. The page of each block shows what it burned.
