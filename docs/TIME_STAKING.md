# Time staking

There are two ways to stake on Yin, and they have nothing to do with each other:

| | Validating | Time staking |
|---|---|---|
| What you do | Run a node that proposes blocks and votes | Lock coins, and nothing else |
| Least amount | 32 YIN | Any |
| How long | Until you exit | 1 to 5555 full days, chosen at the start |
| What you get | Rewards of the blocks that you make | New YIN every day, by your shares |
| What you can lose | All of it, for cheating | A penalty, for ending early or very late |

It follows the stakes and shares of [HEX](https://etherscan.io/token/0x2b591e99afE9f32eAA6214f7B7629768c40Eeb39#code), with
its bonus for longer stakes and without its bonus for bigger ones.

## How to use it

- **In the browser:** the page "Time staking" of your node shows what a stake would get before you sign.
- **In the wallet:** the tab "Stakes", in the extension and on Android.
- **On the command line,** with an account that the node signs for:

```sh
TIME=0x0000000000000000000000000000000000000947
cast send --unlocked --from 0xYOU $TIME 'stakeStart(uint256)' 5555 --value 100ether
cast rpc yin_timeStakes 0xYOU           # your stakes, and what ending each one pays now
cast send --unlocked --from 0xYOU $TIME 'stakeEnd(uint256)' ID
```

For programs there are also `yin_timeStaking` (the totals) and `yin_quoteTimeStake` (what a stake would get). On a
practice network a day takes a minute, or what `yin run --dev --day SECONDS` says.

## The rules

**Days** have 24 hours and count from genesis, so they change at 00:00 UTC. A stake starts to count on the day after you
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

**The reward** of a day is new YIN: 3.69% of all coins for each 364 days, HEX's rate, on top of the block rewards. All
shares get the same part of it. A number of shares that belongs to nobody always counts too: what a tenth of all coins
buys for one day. Their part is never made. So less is made when few stake, and a day pays at most 0.1% to the shortest
stakes and 0.3% to the longest.

**The price of a share** rises every day by what the longest stakes earned. It never falls.

**Penalties** are HEX's:

- **Ended early:** you lose what half of the stake's days earn, and at least 90 days. This can be more than the stake has
  earned, and then it takes some of the coins that you staked.
- **Ended late:** you have 14 days. After that the stake loses a 700th of its value for each day, until nothing is left.
  Anyone can stop this for you with `stakeGoodAccounting(ID)`. The coins then wait for you.
- Half of each penalty goes to the others who stake. The other half is burned.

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

**What the theorem doesn't say:**

- "No more" allows a tie. It takes a row with a single stake of the same length.
- It compares two people on one chain. What *one* person should do is another question, because their own stake changes
  what everybody earns. This isn't proved. `longer_is_also_the_better_choice` tries it in 528 pairs of simulated worlds,
  with somebody who has from 0.1% to 99.9% of all coins, and the long stake wins in each one. The closest is 99.3%, for
  somebody with nearly all coins and two stakes of half the time.
- It counts coins, not their price. A long stake locks you in, and YIN can lose value in that time.
- The theorem is about a model with the contract's arithmetic and rounding. Tests compare the contract with the node and
  with HEX's formulas. No proof connects the contract's bytecode with the model.

In `longer_always_pays_better`, many people race on one chain. Over 5555 days, 1-day stakes got 1% to 11% of the gain of the
one long stake, and stakes of 364 days 15% to 30%.

## Where it differs from HEX

| | HEX | Yin | Why |
|---|---|---|---|
| Bigger pays better | Up to 10% | No | As wanted |
| The share price rises | When somebody ends a stake that did better than all before | Every day, by the node | It then can't lag behind, which is what the theorem needs |
| Few stake | They share the whole reward | Some of the reward is not made | Otherwise a single small stake would get 3.69% of all coins a year |
| Half of the penalties | Go to its "origin address" | Are burned | Nobody should own them |
| Who ends the day | Whoever calls the contract first | The node, before the first transaction of a day | Nobody pays for it, and nobody can delay it |
| Free claims, referrals, the launch phase | Yes | No | Only stakes and shares were wanted |

## How it is part of Yin

The stakes are in a contract at `0x…0947`, [YinTimeStaking.sol](../contracts/YinTimeStaking.sol), which genesis puts
there, next to the validators' at `0x…0946`. This way every tool for Ethereum can read and use it.

The money comes from the node itself. In `src/timestake.rs`, the first block of a new day ends the old one before any
transaction runs: it makes the reward, spreads it, raises the price, burns, and lets shares begin and end. Every node does
this for every block, and one that did it differently would get another state root. The contract can't make coins, and it
has no owner, no upgrade and no switch.

The node also counts all coins there are, since the reward depends on them. After every block of the consensus tests, that
count is compared with the sum of all balances.

## What to look at in an audit

- **Inflation.** Time staking adds up to 3.69% a year for ever, on top of 2 YIN per block. Whoever doesn't stake pays for
  those who do.
- **The slots of the contract** are part of consensus. Another compiler or another order of the variables would break it.
  `contracts/check.sh` compares the code in genesis with the source.
- **The time of a block** decides its day. A miner can shift it a little, and with it which day a stake starts on.
