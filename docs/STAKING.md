# Staking

Lock YIN for 1 to 5555 days, chosen at the start, and earn new YIN every day by your shares. That needs no computer. Any
amount will do.

A stake is also what validating takes. One of 364 days or more can go behind a validator, with a bond on top, and then
it also earns from blocks. Only the bond can be burned for breaking a rule. [CONSENSUS.md](CONSENSUS.md#validating) has
that part.

It follows the stakes and shares of [HEX](https://etherscan.io/token/0x2b591e99afE9f32eAA6214f7B7629768c40Eeb39#code), with
its bonus for longer stakes and without its bonus for bigger ones.

## How to use it

- **In the browser:** the page "Stake" of your node shows what a stake would get before you sign. It also has the overview,
  which anybody can see in the block explorer: how much is staked, today's yield, the yield for every ratio, and all stakes
  that there have been, active and ended, with what each one has earned and earns now.
- **In the wallet:** the tab "Stakes", in the extension and on Android.
- **On the command line,** with an account that the node signs for:

```sh
TIME=0x0000000000000000000000000000000000000947
cast send --unlocked --from 0xYOU $TIME 'stakeStart(uint256)' 5555 --value 100ether
cast rpc yin_stakes 0xYOU           # your stakes, and what ending each one pays now
cast send --unlocked --from 0xYOU $TIME 'stakeEnd(uint256)' ID
```

For programs there are also `yin_staking` (the totals and today's yield), `yin_stake` (any stake by its number, also if it
has ended), `yin_quoteStake` (what a stake would get) and `yin_bonds` (your stakes that validate). On a practice network a
day takes a minute, or what `yin run --dev --day SECONDS` says.

## The rules

**Days** have 24 hours. The first one begins with the first block, so they change at that time of the day. A stake starts to count on the day after you
start it. Until then you can take it back for free.

**Shares.** A stake gets `amount / price` shares, times a weight for its length:

| Stake for | Each day counts | 1-day stakes over and over get at most |
|---|---|---|
| 1 day | 1× | the same |
| 30 days | 1.0159× | 49.2% of that |
| 364 days | 1.1994× | 41.6% of that |
| 1820 days | 1.9994× | 25% of that |
| 3641 days | 3× | 16.6% of that |
| 5555 days | 3× | 16.6% of that |

The weight is `1820 + min(days - 1, 3640)`, so 20% more for each 364 days, and three times as much from 3641 days on. These
are HEX's numbers. The amount never changes the weight. The last column is for days that all pay the same.

**The pot** of a day is 33 millionths of all coins, which is 1.2% a year. It is a third of
[all new coins](CONSENSUS.md#new-coins), which are at most 3.69% a year with those for blocks.

**The yield** follows the ratio: how many shares there are, compared with all that there could be, with every coin staked for
the longest time. For 3641 days or more, it is 1.2% a year divided by the square root of the ratio. If there are fewer shares, less of the pot is paid, but each share gets more. With a quarter of the shares, half
of the pot is paid, so each share gets twice as much. This is the square root that Ethereum pays its validators by. What isn't
paid is never made.

| Ratio | Of the pot, paid | 1 day at a time, a year | 364 days | 3641 days or more |
|---|---|---|---|---|
| 100% | 100% | 0.40% | 0.48% | 1.20% |
| 50% | 71% | 0.57% | 0.68% | 1.70% |
| 25% | 50% | 0.80% | 0.96% | 2.41% |
| 10% | 32% | 1.27% | 1.52% | 3.81% |
| 4% | 20% | 2.01% | 2.41% | 6.02% |
| 1% or less | 10% or less | 4.01% | 4.82% | 12.04% |

The first length counts its days as if there were no pauses, but one day at a time only counts every second day. Below 1%, the
yield no longer rises. Otherwise a single small stake would get most of the pot.

**The price of a share** rises every day by what the longest stakes earned. It never falls.

**Penalties** are HEX's:

- **Ended early:** you lose what half of the stake's days earn, and at least 90 days. This can be more than the stake has
  earned, and then it takes some of the coins that you staked.
- **Ended late:** you have 14 days. After that the stake loses a 700th of its value for each day, until nothing is left.
  Anyone can stop this for you with `stakeGoodAccounting(ID)`. The coins then wait for you.
- Half of each penalty goes into the next day's pot, for the others who stake. The other half is burned.

**A stake is an NFT:** an ERC-721 token called "Yin Stake" (YINSTAKE). You can sell it or give it away with all that it
has earned, in Yin's wallet, on your node's page, or with any contract for such tokens. Two things are different for a stake
that validates:

- While it validates, and until its bond is free, it can't change hands.
- From then on it can never end early. Otherwise people would choose 5555 days for the most shares, take the blocks' pay, and
  leave. Once its bond is back, selling it is the only way out before its time is over.

## Why one long stake always wins

Staking short again and again could only win if what a short stake pays out bought more shares than the coins had before.
It can't, because the price of a share rises each day by at least as much as anyone's coins grew. So whoever stakes again
gets the same shares at best, a smaller weight, and nothing for the day between two stakes.

This is a theorem, [`longer_pays_better`](../verified/proofs/Time.antt), which Rattle's checker accepted:

> Two people start on the same day with the same coins. One stakes them once, for n days. The other stakes them in a row
> of stakes of any lengths up to n days, with any pauses, ending each one early, late or on time. When the n days are
> over, the second has no more than the first, whatever each day paid.

A second one, `short_ones_get_less`, gives the size of the gap: stakes of up to m days gain at most the weight of m over
the weight of n. For 1-day stakes, that is a third of what a stake of 3641 days or more gains, and pauses take more.

A third, `longer_validates_better`, is about validating: if both people do it all the time with the same validator, the long
stake also gets at least as much from blocks as the whole row of short ones.

**What the theorem doesn't say:**

- "No more" allows a tie. It takes a row with a single stake of the same length.
- It compares two people on one chain. What *one* person should do is another question, because their own stake changes
  what everybody earns. This isn't proved. `longer_is_also_the_better_choice` tries it in 528 pairs of simulated worlds,
  with somebody who has from 0.1% to 99.9% of all coins, and the long stake wins in each one. The closest is 97.5%, for
  somebody with nearly all coins and two stakes of half the time.
- It counts coins, not their price. A long stake locks you in, and YIN can lose value in that time.
- The theorem is about a model with the contract's arithmetic and rounding. Tests compare the contract with the node and
  with HEX's formulas. No proof connects the contract's bytecode with the model.

In `longer_always_pays_better`, many people race on one chain. Over 5555 days, 1-day stakes got 2% to 15% of the gain of the
one long stake, and stakes of 364 days 19% to 37%.

## Where it differs from HEX

| | HEX | Yin | Why |
|---|---|---|---|
| Bigger pays better | Up to 10% | No | As wanted |
| The share price rises | When somebody ends a stake that did better than all before | Every day, by the node | It then can't lag behind, which is what the theorem needs |
| New coins | 3.69% a year for stakers | A third of 3.69% a year, and the rest for blocks | All new coins together have one cap |
| Few stake | They share the whole reward | Only a part is made, by the square root of the shares | Otherwise a single small stake would get all of it |
| Stakes | Belong to one account | Are NFTs, and can validate | As wanted |
| Half of the penalties | Go to its "origin address" | Are burned | Nobody should own them |
| Who ends the day | Whoever calls the contract first | The node, before the first transaction of a day | Nobody pays for it, and nobody can delay it |
| Free claims, referrals, the launch phase | Yes | No | Only stakes and shares were wanted |

## How it is part of Yin

The stakes are in a contract at `0x…0947`, [YinStake.sol](../contracts/YinStake.sol), which genesis puts
there, next to the validators' at `0x…0946`. This way every tool for Ethereum can read and use it.

The money comes from the node itself. In `src/timestake.rs`, the first block of a new day ends the old one before any
transaction runs: it makes the reward, spreads it, raises the price, burns, and lets shares begin and end. Every node does
this for every block, and one that did it differently would get another state root. The contract can't make coins, and it
has no owner, no upgrade and no switch.

The node also counts all coins there are, since the reward depends on them. After every block of the consensus tests, that
count is compared with the sum of all balances, and with the cap.

## What to look at in an audit

- **The slots of the contract** are part of consensus. Another compiler or another order of the variables would break it.
  `contracts/check.sh` compares the code in genesis with the source.
- **The time of a block** decides its day. A miner can shift it a little, and with it which day a stake starts on.
