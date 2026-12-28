# What is proved

Rattle's checker has accepted three kinds of statement about Yin. `scripts/prove.sh` checks them all again.

## 1. The whole node has no undefined behaviour

For every input and every order of its threads, the program never reads or writes memory that it shouldn't, never uses
freed or unset memory, and has no data races. This covers all of `src/`, without its tests.

It does not say that the node never stops: a bug could still make it panic, which ends the process, or loop.

The same is proved for the wallet as a program: keys, signing, transactions, screens, and what websites may do. The
WebAssembly in the browser and on the phone comes from the same files, but `rustc` makes it, and nothing proves `rustc`.
The JavaScript and Java around it are tested, not proved.

The proof is about the program for Linux. The one for a Mac comes from the same files. The one for Windows has two
functions of its own, in `src/os.rs`, which are tested and not proved.

## 2. The rules compute what they should

The functions in [`verified/`](../verified) carry contracts, and the definitions that these name are in
[`specs/Lib.antt`](../verified/specs/Lib.antt). For every input, these functions also end and never panic.

| Function | Contract |
|---|---|
| `schedule::stake_blocks`, `is_stake` | The exact count of proof-of-stake blocks, and which ones they are |
| `rules::two_thirds` | At least two thirds, with no rounding and no overflow |
| `rules::finalizes`, `votes_clash`, `may_vote` | The rules for finality, for slashing, and for what a validator's key signs |
| `rules::may_propose` | A key only signs a later turn than its last |
| `rules::count_signature` | A key's count goes up by one, and stops at the limit |
| `rules::pick` | The validator whose stake covers the draw |
| `rules::charge` | The gas that a transaction pays for, never more than its limit |
| `rules::weight`, `day_part`, `launch` | What a day of a stake counts, a day's part for stakes, and what a block of the launch adds, with no overflow |
| `rules::epoch_blocks` | The blocks between two checkpoints, by the number of validators |
| `wide::add`, `sub`, `mul`, `less` | Exact 256-bit arithmetic, of which every balance is made: a carry or a borrow is never lost |

The node uses these functions. `rustc` can't read contracts, so `src/` has copies without them, and
`scripts/sync-verified.sh --check` compares the two.

## 3. What follows from the rules

| Theorem | In words |
|---|---|
| [`closed_form`, `one_or_none`, `taking_turns`](../verified/proofs/Schedule.antt) | After every block, the count of proof-of-stake blocks is the sum of all shares so far, rounded down. From the end of the transition on, the two kinds take turns for ever |
| [`accountable_safety`](../verified/proofs/Finality.antt) | Two conflicting checkpoints can't both be final, unless validators with at least a third of the bonds can be slashed |
| [`never_slashed`](../verified/proofs/Finality.antt) | A validator whose key only signs what `may_vote` allows is never slashed for its votes |
| [`can_go_on`](../verified/proofs/Finality.antt) | Such validators never lock themselves out: whatever they signed, they may still vote for two new checkpoints that finalize |
| [`room_for_every_vote`](../verified/proofs/Finality.antt) | However many validators there are, the blocks between two checkpoints have places for all of their votes twice |
| [`fair`, `someone`](../verified/proofs/Lottery.antt) | A validator gets the turn for exactly as many draws as it has bonds, and somebody always gets it |
| [`conserved`](../verified/proofs/Money.antt) | Settling a transaction's fee makes no coins and loses none: what the payer gave is exactly the burned part, the tip and what goes back |
| [`longer_pays_better`](../verified/proofs/Time.antt) | Whoever stakes coins once, for n days, ends with at least as much as somebody who stakes the same coins from the same day in any row of stakes of up to n days |
| [`short_ones_get_less`](../verified/proofs/Time.antt) | Stakes of up to m days gain at most the weight of m over the weight of n. For one day at a time, that is a third of what 3641 days or more give |
| [`longer_validates_better`](../verified/proofs/Time.antt) | If both validate all the time, the long stake also gets at least as much from blocks as the row of short ones |
| [`a_year_makes_at_most`](../verified/proofs/Coins.antt) | If no day makes more than three of its parts, 366 days add at most 3.69% to all coins |
| [`never_more_than_the_pot`](../verified/proofs/Coins.antt) | Those who share a pot never get more than the pot |
| [`the_pool_never_shrinks`, `nor_do_the_others`](../verified/proofs/Pool.antt) | Burning a part of a swap's fee never takes from those who gave symmetrical liquidity: the product of the pool's two amounts is at least what it was before the swap |
| [`nothing_is_lost`](../verified/proofs/Meme.antt) | The YIN of a [meme](MEME.md) that launches is exactly the burned part, the creator's and the pool's |
| [`the_half_is_enough`](../verified/proofs/Meme.antt) | However many people committed YIN to it, all of them together never get more than half of the tokens |
| [`the_first_gains_nothing`](../verified/proofs/Meme.antt) | Whoever sells all their tokens right after the launch, before anybody else does anything, gets no more YIN than they committed |
| [`size_changes_nothing`](../verified/proofs/Time.antt) | Two stakes get what one of both amounts gets, up to rounding |

On the main network, block 3,242 is the first proof-of-stake block, and the first 2,628,000 blocks have 657,000 of them.

## What is not proved

- **That the cryptography is hard to break.** leanSPHINCS and Keccak are taken from Ethereum and match its test vectors.
  Their security is an assumption, as it is everywhere.
- **That the virtual machine is Ethereum's.** Ethereum's 18,167 tests for the features that Yin has say so. No proof does.
- **That the rest of the node uses the rules as the theorems assume.** The model in `Finality.antt` has one fixed set of
  validators, votes whose signatures are real, and hashes without collisions. `src/stake.rs` and `src/chain.rs` were
  written to fit it, and tests cover them.
- **That the staking contract does what its theorems assume.** They are about a model with the contract's arithmetic.
  Tests compare the contract, the node and HEX's formulas. [STAKING.md](STAKING.md#why-one-long-stake-always-wins)
  says what the theorems leave open.
- **That the exchange's contracts do what the theorem assumes,** and anything about asymmetrical liquidity, the ways
  that swaps take, or the sales for burning. [EXCHANGE.md](EXCHANGE.md#what-is-checked) says what the tests cover.
- **That the contract of the memes does what its theorems assume.** [MEME.md](MEME.md#what-is-checked) says what the
  tests cover.
- **Anything about the contracts for [names and NFTs](NFT.md#what-is-checked).** Their rules are tested with random
  orders of calls.
- **That dropping old signatures leaves a block as it was.** A test compares 150 blocks before and after, and lets
  another node build the same chain from the short ones.
- **That the node's part on IPFS follows IPFS's protocols.** That it has no memory errors is proved, whatever strangers
  send. The rest is tested, with IPFS's own program.
- **That home routers understand the node.** That it has no memory errors is proved here too. That a router opens the
  port, and that others then get through, is tested with miniupnpd.
- **That the node keeps each day to its budget.** The theorem on the cap assumes it. `src/timestake.rs` was written that way,
  and the tests compare all balances with the cap after every block. The launch in the first year comes on top.
- **That the network makes progress,** how fast, or what an attacker with much hash power can do before a block is final.
  That miners [take over from missing validators](CONSENSUS.md#when-validators-are-missing), and hand back, is tested.
- **That old blocks come back from the disk as they were,** and that nodes find each other. Tests cover both, also a
  fork that replaces blocks which are only on disk.
- **Economics,** and anything about time, memory or the size of the stack.
- **The proof system itself.** This rests on Rattle's checker, which is not verified, and on the community build of it that
  [RATTLE.md](RATTLE.md) describes, which nobody has audited.

## Did the prover really look?

Four bugs were planted, one at a time: the finality rule that Yin had before, a theorem weakened to allow it, a signer
that forgets its last source, and a lost carry in the 256-bit sum. The prover rejected each one.

Four more were planted in the rules for staking: a weight that is one too small, a daily reward that can overflow, a
share price that follows the shortest stakes instead of the longest, and one that is rounded down. It rejected these too.

Eight more were planted when stakes began to validate: a day that may make four parts, a cap of 3.68%, a pot divided by too
little, pay from blocks that goes back into the stake, a promise of more room for votes than there is, a day's part of 34
millionths, checkpoints that are too close, and a launch that never fades. It rejected each one, and accepted the unchanged
copy.

Three were planted in the theorem about the exchange: burning more than the fee, a check of the swap before the fee comes
off, and a wrong price for the burned part. It rejected each one.

Three were planted in the theorems about memes: a reward that nobody pays for, tokens rounded up, and a pool with fewer
tokens. It rejected each one, and accepted the unchanged copy.

The proofs found one real mistake. It is described in [CONSENSUS.md](CONSENSUS.md#why-not-3sf-mini).
