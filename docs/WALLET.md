# The wallet

A wallet for people who don't want a command line. It holds accounts whose leanSPHINCS keys quantum computers can't
break, and it signs on your device. It comes as a browser extension and as an Android app, and both are the same code.

It is a prototype like the rest of Yin: not audited, and not for real value yet.

The wallet has the whole [wiki](../wiki/wallet.md) in it, behind the open book at the top. It needs no node for that.

## Install it

**In Chrome, Brave, Edge or another browser made from Chromium (version 123 or newer):**

1. Get `yin-wallet-extension.zip` from the [downloads](https://github.com/benispresence/yin/releases/latest) and unpack it. Or make it:
   `rustup target add wasm32-unknown-unknown`, then `wallet/build.sh`.
2. Open `chrome://extensions` and switch on developer mode.
3. Choose "Load unpacked" and take the unpacked folder, or `build/extension`. The wallet opens by itself.

It isn't in the Chrome Web Store. Firefox and Safari are not supported.

**On Android 11 or newer:**

1. Get `yin-wallet.apk` from the [downloads](https://github.com/benispresence/yin/releases/latest). Or make it: `ANDROID_HOME=/path/to/sdk android/build.sh`
   makes `build/yin-wallet.apk`.
2. Bring the file to the phone and open it, or use `adb install build/yin-wallet.apk`.

It isn't in Google Play. The script makes a key in `build/own.keystore` and signs the app with it. Keep that file:
Android only takes an update that is signed with the same key, so an app that you made yourself can't be updated with the
download, nor the other way round.

## Connect it to a node

There are no public nodes, so the wallet needs yours. On the same computer, start Yin and there is nothing to
set. For a practice network, start `Practice` instead and choose "Yin dev" in the wallet.

A phone has to reach the computer:

```sh
yin run --rpc 0.0.0.0:8545
```

Then enter the computer's address in the wallet, such as `http://192.168.1.20:8545`. Do this in a network that you trust.
Everyone in it can read the chain from your node, and the node switches off its control pages and its spending.

The wallet checks that the node is on the chain that you chose. A dishonest node can still show wrong balances and learn
which accounts are yours. It can't spend, and it can't change what you signed.

## Your keys

- **The 24 words are the wallet.** They are in BIP-39's form, but Yin makes other accounts from them than Ethereum
  wallets do. Account 3 of a phrase becomes a key file for a node with `yin key restore me.key --account 3`.
- **The password** only protects the wallet on this device. The words, and keys from files, are encrypted with
  AES-256-GCM under a key from PBKDF2-SHA256 with 600,000 rounds.
- **An open wallet** keeps the words in memory until it locks: after 15 minutes without use, or when you say so. The
  extension uses the browser's session storage for that, which is never written to disk. Android forgets them as soon as
  it stops the app.
- **A key can sign 130,687 times.** The wallet counts, and saves the count before a signature leaves. If the same phrase
  is on two devices, it takes the higher of its own count and the number of the account's transactions.
- **A key file** from `yin key new` can join the wallet. The words don't bring it back, so keep the file.

## Stakes

The tab "Stakes" shows what each stake has earned, and starts and ends them. "Open" shows one of them, with all that you
can do with it:

- **Lend it to a validator,** if it is for 364 days or more. You need the validator's number and a bond of a quarter of the
  stake. If the validator breaks a rule, that bond is burned.
- **Collect** what it has earned from blocks, **stop validating,** and **take the bond back** seven days later.
- **Give it away.** Whoever gets it owns the coins in it.

Running a validator of your own needs a node, so that is on the [node's page](CONSENSUS.md#validating) "Validating".

Before you sign, the wallet asks the node what the transaction does, and says until when coins are locked, what ending early
costs, and what can burn. Websites that ask for any of this get the same explanations. [STAKING.md](STAKING.md) has
the rules.

## Swaps

"Swap" exchanges YIN and the tokens that you have added, on Yin's own [exchange](EXCHANGE.md). The price appears while you
type. For that, the node learns the tokens and the amount, but not your account. It looks for the best way through the
pools, and the wallet makes the transaction itself. So whatever the node says, the wallet gives no
more than your amount, and the swap fails if you would get less than the least that you saw. If the token needs an
approval, it is for just this amount, and in the same transaction.

- **Check the token's address** before you sign. Anybody can make a token with any name. One that calls itself YIN shows
  up as "not-YIN".
- **A price that is 3% worse or more** than for a small swap comes with a warning.
- **A dishonest node** could still offer you a bad price. Compare it with another source before a large swap.

To give liquidity, use the [node's page](EXCHANGE.md#how-to-use-it).

## Memes

"Memes" shows the [battle](MEME.md): which memes have how much YIN, and when the round ends. Open one to commit YIN to
it, or to take yours back in the days when that is possible. Before you sign, the wallet shows how many tokens you would
get as things stand, and until when the YIN stays in. When a meme has launched, one button puts its token into your
list.

The pictures come from your node, and the wallet shows one only if its hash is the one on the chain.

To create a meme, use the page "Meme" of a node. In a browser with the extension, any node's public pages will do.

## Names and NFTs

"NFTs" shows what the account owns: [pictures](NFT.md), names and stakes that are for sale, and below them what is new
and what others sell. Open one to buy it, offer YIN for it, sell it, accept an offer, or use it as your profile picture.
"Get a name" looks up a name and registers it. For all of these you see before you sign what it costs, what burns, and
what you get.

**Sending to a name** works wherever the wallet asks for an address: type `alice.yin`. The node says which address that
is, so the wallet shows the full address too. Compare it if the amount is large.

The pictures of NFTs come from your node, which checks them against the chain. The wallet itself doesn't. To create a
collection, use the page "NFTs" of your own node.

## Websites

The extension is an EIP-1193 provider, announced as EIP-6963 has it, and also at `window.yin`. It is at
`window.ethereum` only if no other wallet is there. The libraries viem and ethers have been tested with it.

| A website asks for | What happens |
|---|---|
| The state of the chain | The node answers |
| `eth_requestAccounts` | You choose an account, or refuse |
| `eth_sendTransaction` | You see the website, the recipient, the amount, the fee and, for token transfers and approvals, what they mean. Swaps show what goes out, the least that comes back, and to whom. Memes, names and NFTs are explained too. Approvals come with a warning |
| `wallet_watchAsset` | You see the token's name as its contract gives it |
| `personal_sign`, `eth_signTypedData` and the like | Refused, with code 4200 |
| Another network | Refused. Only you change it |

**Signing in with Ethereum, `permit` and gasless orders don't work on Yin.** They need ECDSA signatures, which quantum
computers break. A website has to use a transaction instead.

The Android app has no browser for such websites.

## How it is built

`wallet/src` is a state machine in Rattle's dialect. It takes an event (a tap, an answer from the node, the time) as text
and gives back what to do (a screen, a request, something to save). It can do nothing by itself, so a test can play any
situation. `wallet/web` draws and carries, and decides nothing. It is the same page in the extension and on the phone.

[RATTLE.md](RATTLE.md) says which parts are Rattle, and [PROOFS.md](PROOFS.md) what is proved.

## What has been tested

- `tests/extension.mjs`, in Chrome for Testing 159: making, restoring and importing a wallet, receiving, sending, tokens,
  stakes, sending everything, websites that use the provider, viem and ethers, what websites must not do, and locking.
- `tests/memes.mjs`, in the same browser: a meme with a picture, made on a node's page and signed in the extension, more
  YIN for it, and taking it back.
- `tests/nfts.mjs`, in the same browser: a name and a picture bought on a node's public pages and signed in the
  extension, then in the wallet a profile picture, a sale, an offer that is accepted, sending to a name, and registering
  one.
- `tests/android.mjs`, on Google's emulator with Android 16: making a wallet, receiving, sending, a stake, a swap, a
  meme, the back button, dark mode, no pictures of the phrase, and coming back after Android stopped the app. **It has
  not run on a real phone.** On the emulator, making a key took 3 to 27 seconds, depending on what else the computer
  did. In Chrome it takes about one.
