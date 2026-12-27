# Stake

Lock YIN for 1 to 5555 days and earn new YIN every day. Longer pays better, and no computer has to run.

The amount makes no difference to the yield: 10 YIN earn the same percentage as 10,000. A stake of 364 days or more can also [validate](validate.md), or be [lent to a validator](lend.md), and then earns from blocks on top.

## Start a stake

1. Open [Stake](/stakes) on your node, or "Stakes" in the wallet and then "Start a stake".
2. Enter the amount and the days.
3. Press "Review". It shows when the stake ends and what ending it early would cost.
4. Confirm.

It counts from the next day on. Until then you can take it back for free.

## End a stake

1. Open your stakes, and press "Collect" next to the one that is over.
2. The coins and all that they earned come to your account.

> Collect within 14 days after the end. After that, the stake loses a 700th of its value for each day.

**Ending early** costs what half of the stake's days earn, and at least 90 days. That can be more than the stake has earned, and then you lose some of your own coins. A stake that has validated can't end early at all.

## What it earns

Your yield depends on two things.

**How long you stake.** Each day of a longer stake counts more:

| Stake for | Each day counts |
|---|---|
| 1 day | 1 time |
| 364 days | 1.2 times |
| 1,820 days | 2 times |
| 3,641 days or more | 3 times |

**The ratio:** how many shares there are, compared with all that there could be if every YIN were staked for the longest time. The fewer who stake, the more it pays:

| Ratio | 364 days | 3,641 days or more |
|---|---|---|
| 100% | 0.5% a year | 1.2% a year |
| 25% | 1.0% a year | 2.4% a year |
| 10% | 1.5% a year | 3.8% a year |
| 1% or less | 4.8% a year | 12% a year |

The yield for the longest stakes is 1.2% divided by the square root of the ratio. So a quarter of the ratio doubles it. It changes every day as others start and end their stakes, and [Stake](/stakes) shows what it is now.

## Why longer always wins

One long stake never gets less than the same coins staked short again and again. That is [proved](safety.md#what-is-proved). Short stakes get a lower weight, and lose the day between two stakes. One day at a time gets at most a sixth of what a stake of 3,641 days gets.

It counts coins, not their price: YIN can lose value while yours are locked.

## A stake is an NFT

You can sell it on the [market](nfts.md) or give it away, with all that it has earned. That is the way out of a long stake without a penalty. While it validates, and until its bond is free, it can't change hands.

## Good to know

- **Shares:** your amount is divided by the price of a share, which only goes up. Your number of shares never changes.
- **Penalties:** half of what others lose goes to everybody who stakes. The other half burns.
- **On the practice network,** a day takes a minute.
- It follows the stakes of HEX, without its bonus for bigger amounts.
