# Consensus

## Which blocks are proof of stake

For a transition of T blocks (2,628,000, one year at 12 seconds), the share of proof of stake at block n is
`min(n, T) / 2T`. Block n is proof of stake if the sum of all shares up to n reaches a new whole number there. In whole
numbers:

```
C(n) = n(n + 1)                      for n <= T
C(n) = T(T + 1) + 2T(n - T)          for n > T
block n is proof of stake  if  floor(C(n) / 4T) > floor(C(n - 1) / 4T)
```

The first such block is number 3,242. Half a year in, a quarter of the blocks are proof of stake. After a year it is
every second block, for good. The schedule depends on the height alone, so nobody can influence it. If there are no
validators, or [none is at work](#when-validators-are-missing), miners make every block.

## Proof of work

Ethash, with Ethereum's cache, dataset and epochs. The seal hash is that of the header without `mixHash` and `nonce`.
The difficulty follows the time since the parent: it moves by 1/512 for each 12 seconds that the block is off, with no
difficulty bomb. Only proof-of-work blocks change it, and the time that miners left to validators doesn't count.

## Proof of stake

- **Turns.** Round r of a height starts 12(r + 1) seconds after the parent. Each round has one proposer, drawn with a
  chance in proportion to the bonds. The seed is the hash of the block 64 heights before.
- **Weight.** A proof-of-stake block counts as much total difficulty as the latest proof of work, halved for each round
  that was missed. A height has 64 rounds.
- **Votes.** Every 32nd block is a checkpoint, or fewer with [many validators](#no-limit-on-validators). Validators vote from
  the latest justified checkpoint to the latest one. The rule is Casper FFG, as in Ethereum's proof of stake: two thirds of
  the bonds justify the target, and a checkpoint is final once the very next one is justified directly from it. With all
  validators online, a block is final after 2 to 3 checkpoints. Votes count checkpoints by their epochs.
- **Fork choice.** The greatest total difficulty among the chains that hold the highest justified checkpoint. A node
  never leaves a finalized block.
- **Slashing.** Two blocks for one turn, two votes for different targets of one epoch, or a vote that surrounds another
  burn all bonds behind the validator. Any block can carry the evidence.

The header commits to the votes and the evidence through `requestsHash`. It commits to each signature, of a transaction, a
vote or a block, only by its hash. So a node can [drop signatures](NETWORK.md#what-a-node-stores) that are older than two
weeks, and the block stays the same. `extraData` starts with 1 for proof of work and
2 for proof of stake. In a proof-of-stake header, `nonce` is the round and `mixHash` the proposer's index.

## When validators are missing

A chain must not stop because nobody stakes. So miners may fill a height that is meant to be staked, but validators go
first: miners wait 5 slots, which is a minute. Each staked height that miners fill takes a slot off that wait, down to
none. So once all validators are gone, the chain loses three minutes over the next five staked heights, and from then on
miners make every block at the usual pace.

Validators don't have to ask to come back. They can stake their heights at any time, and each block of theirs puts a slot
back.

- **Weight.** What miners make in the validators' place adds 1 to the total difficulty, however hard it was. So a staked
  block always beats it, and a private fork that leaves the validators out gains nothing from half of its blocks.
- **New coins.** The budget of a day stays the same. Miners get what the staked blocks would have made.
- **Finality needs validators.** With more than a third of the bonds missing, nothing new becomes final. Until they are
  back, only the work on top protects a block, as in Bitcoin.

## Validating

It takes a [stake](STAKING.md) of 364 days or more, and a bond on top.

| | |
|---|---|
| The bond | At least a quarter of the staked amount, and at least 32 YIN for whoever runs the validator |
| What it decides | Votes and turns. So nobody has more say than they can lose |
| What the stake decides | The pay, by its shares. The same amount for 5555 days gets 2.5 times as much as for 364 |
| Lending | Anyone can put their stake and bond behind somebody else's validator, for a fee that its operator sets once and can never change |
| If the validator breaks a rule | All bonds behind it are burned, the lent ones too. The stakes stay whole, but the operator's own can never validate again |
| Beginning and leaving | Two days each |
| The bond comes back | Seven days after leaving, so a late proof can still burn it |

When the operator leaves, the validator closes for everybody behind it.

**The pay** of the staked blocks is collected from one checkpoint to the next, and then goes to the validators whose
votes for that checkpoint get into blocks, by their shares. An eighth of each vote's pay is for whoever makes the block
that carries it, so that votes aren't left out. A vote has four checkpoints of time. What nobody voted for is burned:
missing work lowers one's own pay and raises nobody else's. Proposers also get the tips of their blocks.

The rules are in [YinValidating.sol](../contracts/YinValidating.sol), at `0x…0946`.

## No limit on validators

There can be any number of validators. Ethereum merges the votes of many into one signature, but no such method for
post-quantum signatures is ready. So each vote stays by itself, about 7 KB, and a block has places for 64, or 440 KB.
With more than 1,023 validators, checkpoints move apart: 32 blocks for every 1,024 validators or part of that. That way
each vote always has room twice, which is proved.

The price is time and space. A block is final after 2 to 3 checkpoints, so the wait grows with the validators:

| Validators | Blocks between checkpoints | Final after about |
|---|---|---|
| up to 1,023 | 32 | 13 to 19 minutes |
| 5,000 | 160 | 1 to 1.6 hours |
| 100,000 | 3,136 | 21 to 31 hours |

A test runs 1,100 validators until a checkpoint is final. More than that is not tried out.

## New coins

A day makes at most 99 millionths of all coins that there were at its beginning. In 366 days, that is at most 3.69%, for
everything together:

| | Of all coins, a day | A year | Once half of the blocks are staked, that is for |
|---|---|---|---|
| Blocks | 66 millionths | 2.4% | Miners and validators, half each |
| Stakes | 33 millionths | 1.2% | Everybody with a stake, validating or not |

- **Miners** get the pay of their blocks in full. The pot of a day is spread over its blocks, so faster blocks pay less each.
- **Validators and stakes** get less than their part, by the square root of how many shares they have of all that there
  could be. [STAKING.md](STAKING.md#the-rules) has the table. The rest is never made.
- **Burning** lowers the sum further: base fees, a part of every swap's fee on the [exchange](EXCHANGE.md#burning), 1% of the
  YIN in every [meme](MEME.md) that launches, half of all penalties, bonds, and pay for missing votes.

**The launch is the exception.** Yin starts without any coins, and 3.69% of nothing is nothing. So in the first year,
each mined or staked block makes some more: 4 YIN at first, and evenly less with every block, down to 0 at block
2,628,000. That is at most 5.26 million YIN in all, and after it, the cap holds without exception.

[`a_year_makes_at_most`](../verified/proofs/Coins.antt) proves the 3.69% for any chain of days that keep to the two limits.
`a_year_stays_below_the_cap` runs a year with nearly all coins staked, and the node's tests compare the count of all coins
with all balances after every block.

## Why not 3SF-mini

Yin first took its finality from 3SF-mini in Ethereum's leanSpec, as Ethereum's newest design. Trying to prove it safe
showed that Yin's use of it was not. Which checkpoints 3SF-mini may justify depends on the last final one. Two forks can
disagree on that, and then the same votes mean different things. In epochs, with all votes signed by all validators:

| Fork | Votes | Result |
|---|---|---|
| Shared | 0 → 1 | |
| 1 | 1 → 2, 1 → 7, 7 → 10 | 7 is final |
| 2 | 1 → 9, 9 → 12 | 9 is final, on another chain |

None of these votes breaks a slashing rule, and an honest validator that switched forks would have signed all of them.
With Casper FFG's rule, conflicting finality needs a third of the stake to be slashable. That is proved, and
`forks_do_not_both_finalize` in `src/chain_tests.rs` plays these votes. This says nothing about 3SF-mini in Ethereum's own
design, which has other rules around it.

## What to look at in an audit

- A miner can throw away a block to change the lottery's seed 64 blocks later. That costs the block's reward.
- The set of validators changes from day to day. Each checkpoint keeps the set that it began with, but the finality proof is
  about one fixed set.
- An attacker risks only bonds, a quarter of what is staked. If whole stakes could burn, breaking finality would cost four
  times as much.
- Lending can gather many bonds behind few keys.
- A new node can't tell a made-up past from the real one, and has to [start from nodes that it can
  trust](NETWORK.md#what-a-node-stores). The highest justified checkpoint counts before work, so a private chain with
  validators of its own can look better than the real one. Nodes that run are safe from it, because it takes two days to
  become a validator, and they refuse forks from more than about 1,000 blocks back.
- With few validators, finality rests on few keys. In the first weeks, treat it as an addition to proof of work.
- Early on, the hash rate is small, and anyone who rents more can reorganize blocks that are not final.
- A node that was offline for a long time should compare a recent block hash with someone it trusts.
