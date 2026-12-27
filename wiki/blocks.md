# How blocks are made

A block holds the latest transactions, and one comes about every 12 seconds. At first all of them are mined. Over one year, a growing part is staked, until it is every second one, for good.

## From work to stake

| When | Mined | Staked |
|---|---|---|
| At the launch | 100% | 0% |
| After 3 months | 87.5% | 12.5% |
| After 6 months | 75% | 25% |
| After 9 months | 62.5% | 37.5% |
| After 1 year, and from then on | 50% | 50% |

Which blocks are staked follows from their number alone, so nobody can influence it. Block 3,242 is the first one. A year has 2,628,000 blocks. [Consensus](/consensus) shows where Yin is now.

## Mined blocks

Miners look for a number that makes the block valid. That takes many tries, and whoever finds it first gets the block. The difficulty changes with every mined block, so that they take 12 seconds on average.

## Staked blocks

For each of these blocks, one validator has the turn. It is drawn by chance, and a larger bond has a larger chance. The block comes 12 seconds after the one before. If that validator is missing, the next one has its turn 12 seconds later.

## When a block is final

Validators vote on every 32nd block. Once two thirds of the bonds agree twice in a row, everything up to there is final: nobody can undo it any more, unless validators with a third of all bonds break the rules and lose them.

That takes 13 to 19 minutes, and longer with more than 1,023 validators. Without validators, nothing becomes final, and a block is safer the more blocks follow it, as in Bitcoin.

## When validators are missing

The chain goes on without them. If a staked block doesn't come, miners fill it in after a minute. Each missed one makes that wait shorter. After five, miners make every block at the usual pace, until the validators are back. They can come back at any time without asking.

## If two chains compete

Now and then two blocks appear at the same time. Nodes follow the chain that has more work and stake behind it, and never leave what is final. Transactions of the other block just go into one of the next.
