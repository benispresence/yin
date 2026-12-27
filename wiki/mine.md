# Mine

Mining turns your computer's work into new blocks, and each one pays you new YIN and the tips in it. In the beginning, all blocks are mined. After a year, every second one is.

## Turn it on

1. Open [Mining](/mining) on your node. If you have no account yet, [make one](send.md#make-an-account-on-your-node) first.
2. Choose where the rewards go.
3. Choose the threads: how many parts of your processor work on it. Half of them leaves the computer usable.
4. Tick "Faster, with over 1 GB of memory", if you have that much to spare.
5. Press "Start mining".

The page then shows your speed, and how long one block would take you alone.

Without the pages: `yin run --mine 0xYOU --threads 8 --dag`.

## What you earn

- **In the first year,** each block makes extra coins: 4 YIN at first, and evenly less down to 0 at the end of the year.
- **From the pot of the day:** blocks get 66 millionths of all coins each day. It is spread over the blocks of the day.
- **Tips** of the transactions in your block.

A miner's pay comes in full, however few others mine. [New coins](coins.md) has the whole picture.

## How hard it is

The difficulty follows the miners. If blocks come too fast, it rises, and if they come too slowly, it falls, so that they take 12 seconds on average. If your computer has a tenth of all the power, you get about a tenth of the mined blocks.

At the launch, one laptop is enough for a block every 12 seconds. The more people join, the more it takes.

## With a graphics card

Yin uses Ethash, as Ethereum did when it was mined. Start the node with `--threads 0`, and point a miner for Ethash at `http://127.0.0.1:8545`. It gets its work with `eth_getWork`.

## Good to know

- Mining makes a laptop warm and uses power. Whether it pays off depends on what YIN is worth to you.
- **Never mine alone by mistake.** If your node knows no others, it says so. Blocks that you mine alone are lost as soon as it meets a heavier chain.
- If validators are missing, miners also make their blocks. [How](blocks.md#when-validators-are-missing)
