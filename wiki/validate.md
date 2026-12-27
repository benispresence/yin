# Validate

Validators make the staked blocks and vote on what is final. It takes a stake, a bond on top, and a computer that is always on.

If you don't have such a computer, [lend your stake](lend.md) to somebody who does.

## What it takes

| | |
|---|---|
| A stake | of [364 days or more](stake.md) |
| A bond | a quarter of the staked amount or more, and at least 32 YIN |
| A validator key | which your node makes |
| A computer | that stays online. Only votes earn |

There is no limit on how many can validate.

## Begin

1. [Start a stake](stake.md#start-a-stake) of 364 days or more.
2. Open [Validating](/validating) on your node. Under "Make a validator key", choose a name and press "Make key". The large one takes some minutes and lasts for years.
3. Under "Run a validator", choose the stake, the key, your fee for others who lend you theirs, and the bond.
4. Press "Review", and confirm.
5. Under "Choose where tips go", choose an account.

It begins two days later. Leave the node running from then on.

> Never run one key in two places. Two blocks for one turn, or two votes that contradict each other, burn all bonds behind the validator.

## What you earn

Staked blocks pay into a pot, which is split between all validators who voted, by the shares of their stakes. So the same amount earns 2.5 times as much for 5,555 days as for 364. You also get the tips of the blocks that you make.

"Collect" on [Validating](/validating) pays out what has come together, whenever you like. Your stake earns its daily yield on top, as before.

## What you can lose

- **Missed votes** earn nothing. They cost you nothing else.
- **Breaking a rule** burns the bond, and those of everybody who lent to you. The stakes themselves are never burned, but your own can never validate again. A node that you run normally doesn't break a rule.

## Stop

1. Press "Leave" next to the stake on [Validating](/validating). The validator closes for everybody behind it.
2. It ends two days later. Keep the node running until then.
3. Seven days after that, take the bond back.

Your stake goes on. Once it has validated, it can't end early any more. You can still sell it or give it away when the bond is free.

## Votes and pay

Votes and turns count by the bonds, so nobody has more say than they can lose. The pay counts by the shares.
