# Send and receive

An address begins with `0x`, or is a name such as `alice.yin`. A transfer is usually in a block after some seconds, and final after about 20 minutes.

> Only send to addresses that a Yin wallet or a Yin node made. An address from MetaMask, Ledger or Trezor looks the same, but nobody can ever spend from it on Yin.

## Receive

- **In the wallet:** press "Receive", then "Copy address", and give it to whoever sends you something.
- **On your node:** the page [Accounts](/accounts) shows all of your addresses.

The board with stones next to an address is made from it, so two that differ stand for two addresses. If an address has a [profile picture](nfts.md#use-a-picture-as-your-profile-picture), you see that instead.

## Send with the wallet

1. Press "Send".
2. Enter the address or name, choose YIN or a token, and enter the amount. "Send everything" leaves nothing behind.
3. Press "Review". Compare the address with the one that you were given.
4. Press "Sign and send".

## Send from your node

1. Open [Accounts](/accounts) and press "Send" next to the account.
2. Enter the address or name and the amount.
3. Check the page that follows, and confirm.

## Make an account on your node

1. Open [Accounts](/accounts), type a name under "Make an account" and press "Make account".
2. On the main network, copy the key file that the page names to a safe place. Whoever has it can spend, and without it
   nobody can.

## Send tokens

In the wallet, open "Tokens" and press "Add a token" with the address of its contract. Then "Send" offers it. Anybody can make a token with any name, so take the address from a source that you trust.

## When is it done?

| State | What it means |
|---|---|
| Waiting | The network knows it, but no block has it yet |
| In a block | It happened. Very rarely, the latest blocks are replaced by others |
| Final | It can't be undone any more |

A transfer that is in a block can't be taken back. What it costs is in [fees](fees.md).
