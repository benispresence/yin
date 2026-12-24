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
- **Votes.** Every 32nd block is a checkpoint. Validators vote for a justified source and a later target. The rule is
  3SF-mini from Ethereum's leanSpec: two thirds of the stake justify a target, and its source is final if no checkpoint
  between them could be justified. With all validators online, a block is final after 2 to 3 checkpoints.
- **Fork choice.** The greatest total difficulty among the chains that hold the highest justified checkpoint. A node
  never leaves a finalized block.
- **Slashing.** Two blocks for one turn, two votes for different targets at one height, or a vote that surrounds
  another burn the whole stake. Any block can carry the evidence.

The header commits to the votes and the evidence through `requestsHash`. `extraData` starts with 1 for proof of work and
2 for proof of stake. In a proof-of-stake header, `nonce` is the round and `mixHash` the proposer's index.

## What to look at in an audit

- A miner can throw away a block to change the lottery's seed 64 blocks later. That costs the block's reward.
- The set of validators can change between a vote and its inclusion. The 128-block delays limit this but no proof covers
  it.
- With few validators, finality rests on few keys. In the first weeks, treat it as an addition to proof of work.
- Early on, the hash rate is small, and anyone who rents more can reorganize blocks that are not final.
- A node that was offline for a long time should compare a recent block hash with someone it trusts.
