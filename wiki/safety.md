# How safe Yin is

Yin is a prototype. Parts of it are proved with mathematics, much is tested, and nobody has audited it. Don't put money into it that you can't lose.

## What is proved

A program that checks proofs has accepted these for the formulas and rules that the node uses:

- **No memory errors:** whatever others send, the node and the wallet never read or write memory that they shouldn't.
- **Two different blocks can't both be final,** unless validators with a third of all bonds break the rules.
- **A year makes at most 3.69% new coins,** after the launch year.
- **One long stake never gets less** than the same coins staked short again and again.
- **Burning never takes from those who gave symmetrical liquidity.**
- **Whoever sells first after a meme's launch** gets back no more than they put in.
- **Fees neither make nor lose coins.**

The proofs cover the rules, not the contracts that are written after them. Tests compare the two.

## What is tested

- The node passes 18,167 of Ethereum's own tests. The 1,350 that fail are for features that it doesn't have.
- All pages, the browser extension and the Android app, the latter only on an emulator.
- The contracts, with thousands of random amounts and orders.

## What can go wrong

- **A mistake in a built-in contract stays.** The exchange, memes, names and the market can't be changed after the launch, by nobody.
- **In the beginning, few people mine and validate.** Whoever has more power than all of them could replace blocks that aren't final.
- **An attacker with many validators** risks only bonds, which are a quarter of what is staked.
- **Your own computer** is the weakest point: whoever has your 24 words, your key files or the address of your controls has your coins.

## Keep your coins safe

1. Write the 24 words on paper, and show them to nobody.
2. Use the [wallet](wallet.md) for coins that matter, and a node's account for small amounts.
3. Read what the wallet shows before you sign, above all the address and the amount.
4. Check the address of a token or a collection. Names can be copied, addresses can't.
5. Be careful with whoever offers help and asks for your words. Nobody needs them.
