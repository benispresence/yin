# The wallet

The Yin wallet keeps your keys on your own device and signs there. It comes as an extension for Chrome, Brave and Edge, and as an app for Android.

It works like MetaMask, but MetaMask itself can't sign for Yin, and neither can Ledger or Trezor. [Why](keys.md#why-metamask-and-ledger-dont-work)

## Install it in your browser

1. Run `wallet/build.sh` in Yin's folder, or take the folder `build/extension` from somebody who did.
2. Open `chrome://extensions` and switch on developer mode.
3. Choose "Load unpacked" and take the folder `build/extension`.

It needs Chrome, Brave or Edge from version 123 on. It is in no store yet.

## Install it on Android

1. Run `android/build.sh` in Yin's folder. It makes the file `build/yin-wallet.apk`.
2. Bring the file to your phone and open it.

It needs Android 11 or newer.

## Make a wallet

1. Choose "Make a new wallet" and a password.
2. Write down the 24 words, on paper and in order.
3. Type the words that it asks for, to prove that you have them.

> The 24 words are the wallet. Whoever has them has your coins, and nobody can bring them back if you lose them. No website and no helper ever needs them.

To bring a wallet back, choose "I have a recovery phrase". A key file from a node works too: "I have a key file".

## Connect it to a node

The wallet reads the chain from a node. Your own one is the best.

- **On the same computer** there is nothing to set. For the practice network, press the name of the network at the top and choose "Yin dev".
- **From a phone,** start the node with `yin run --rpc 0.0.0.0:8545`. Then open "Network and node" in the wallet and enter your computer's address, such as `http://192.168.1.20:8545`. Do this only in a network that you trust.

A dishonest node could show you a wrong balance. It can't spend your coins and can't change what you sign.

## What it can do

- **Send and Receive** YIN and tokens. [How](send.md)
- **Swap** the tokens that you have added. [How](swap.md)
- **Stakes:** start, end, lend and give away. [How](stake.md)
- **Memes:** commit YIN and take it back. [How](meme.md)
- **NFTs:** buy, sell, make offers, get a name, and choose a profile picture. [How](nfts.md)
- **Websites:** they can ask for an account and for transactions. You see what each one does before you sign.

To give liquidity, create a meme or create a collection, use the pages of a node.

## Good to know

- **It locks itself** after 15 minutes without use. "Settings" changes that.
- **More accounts:** press your account, then "Make another account". The 24 words bring all of them back, but not the accounts from key files.
- **Signing takes a moment.** A signature that quantum computers can't forge is more work. On a phone, making a new account can take half a minute.
- **The password** only protects this device. Without it, the 24 words still work.
