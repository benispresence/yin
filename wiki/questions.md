# Questions

Answers to what people ask most, and what to do when something doesn't work.

## My balance is 0 or missing

- **Is it the right network?** The practice network and the main network have different coins. In the wallet, the name of the network is at the top.
- **Does the node run?** The wallet needs one. If it says that the node doesn't answer, start it, or enter another address under "Network and node".
- **Did the practice node restart?** Without `--data` it forgets everything.

## I sent YIN to a MetaMask or Ledger address

It is lost. Such an address looks the same, but its key can't sign on Yin. If you own that wallet, it doesn't help either. Always use addresses from a Yin wallet or a Yin node.

## My transaction waits and waits

- With the next block it should be done, and blocks come every 12 seconds on average. A mined block can take a minute by chance.
- If blocks don't come at all, see [below](#there-are-no-new-blocks).
- If it still waits, others may pay more. The page of the transaction shows its state.

## A swap failed

The price moved further than you allowed. Try again, or allow more slippage, or swap a smaller amount. Only the network fee is gone.

## There are no new blocks

- **On the practice network:** is [Mining](/mining) on? Without a miner and without validators, nobody makes blocks.
- **On the main network:** "Peers" shows whether your node knows others. If there are none, see [Network](network.md#if-your-node-finds-nobody).
- **Before January 1, 2027,** the main network has no blocks yet.

## The port is in use

Yin already runs in another window. Stop that one, or give the second one [other ports](run.md#good-to-know).

## I lost my 24 words

As long as the wallet opens, show them again: "Settings", then "Recovery phrase and key file". Write them down. If the wallet is gone too, nobody can bring the coins back.

## Somebody may have seen my 24 words or my key file

Make a new wallet or account at once, and send everything there. For an account on your node, "Change key" moves it to a new key and keeps its address.

## I forgot the wallet's password

Nobody can reset it. Remove the wallet, install it again, and choose "I have a recovery phrase".

## A picture doesn't show up

Nobody who has it can be reached at the moment. It appears as soon as the creator's node, or anybody else with the file, is back. [More](pictures.md)

## Can I use Ethereum's apps?

Contracts and tools work. Apps that open a transaction in the Yin wallet work too. What needs a signature of another kind doesn't: "Sign in with Ethereum", `permit` and gasless orders. [More](contracts.md#what-is-different)

## Can I get YIN with my bank card?

Not in Yin itself. You can mine it, earn it, or get it from somebody who has some.
