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
every second block, for good. The schedule depends on the height alone, so nobody can influence it. If no validator is
active, miners make every block.

## Proof of work

Ethash, with Ethereum's cache, dataset and epochs. The seal hash is that of the header without `mixHash` and `nonce`.
The difficulty follows the time since the parent: it moves by 1/512 for each 12 seconds that the block is off, with no
difficulty bomb. Only proof-of-work blocks change it.

## Proof of stake

- **Turns.** Round r of a height starts 12(r + 1) seconds after the parent. Each round has one proposer, drawn with a
  chance in proportion to stake. The seed is the hash of the block 64 heights before.
- **Weight.** A proof-of-stake block counts as much total difficulty as the latest proof of work, halved for each round
  that was missed. After 64 missed rounds, miners may fill the height.
- **Votes.** Every 32nd block is a checkpoint. Validators vote from the latest justified checkpoint to the latest one.
  The rule is Casper FFG, as in Ethereum's proof of stake: two thirds of the stake justify the target, and a checkpoint is
  final once the very next one is justified directly from it. With all validators online, a block is final after 2 to 3
  checkpoints.
- **Fork choice.** The greatest total difficulty among the chains that hold the highest justified checkpoint. A node
  never leaves a finalized block.
- **Slashing.** Two blocks for one turn, two votes for different targets at one height, or a vote that surrounds
  another burn the whole stake. Any block can carry the evidence.

The header commits to the votes and the evidence through `requestsHash`. `extraData` starts with 1 for proof of work and
2 for proof of stake. In a proof-of-stake header, `nonce` is the round and `mixHash` the proposer's index.

## Time staking

Staking for time has no part in making blocks or in finality. It is part of consensus in another way: the first block of
each day ends the day before, which makes coins. [TIME_STAKING.md](TIME_STAKING.md) has the rules.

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
- The set of validators can change between a vote and its inclusion. The 128-block delays limit this, but the finality
  proof is about one fixed set.
- With few validators, finality rests on few keys. In the first weeks, treat it as an addition to proof of work.
- Early on, the hash rate is small, and anyone who rents more can reorganize blocks that are not final.
- A node that was offline for a long time should compare a recent block hash with someone it trusts.
