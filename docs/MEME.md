# Meme

Every two weeks, one meme becomes a token on Yin: the one with the most YIN behind it. Until then, it is a battle. Yin
launches the winner by itself, with liquidity on its own [exchange](EXCHANGE.md) that nobody can ever take out. All of
this is part of the first block. It has no owner and no switch.

The idea comes from [pump.tires](https://pump.tires/how-it-works) on PulseChain. There, any token launches as soon as
enough coins went into it. Here, about 26 a year launch, and they have to win.

## How it goes

1. **Create a meme:** a name, a symbol, and if you like a picture, a description and a link. You commit the first YIN to
   it, at least 1. Nobody can change the texts later.
2. **Commit YIN** to any meme, as often and as much as you like. It stays in until the round ends.
3. **The round ends** after 14 days. Before the first transaction of the next block, the node launches the meme with the
   most YIN. If two have the same, the older one wins. If none has 1 YIN, nothing launches.
4. **Take YIN back** from every other meme, all of it and for free, for 3 days. What you leave in counts for the next
   round. After those days it stays in until that round ends, and then the 3 days come again.

On the main network, the first round ends on January 15, 2027, at 00:00 UTC. On a practice network, a day of staking
takes a minute, so a round takes 14 minutes. `--day` changes that.

> **Most memes lose their value.** If yours launches, your YIN is gone: you have its tokens instead, and they are worth
> what somebody pays for them. Anybody can create a meme with any name and any picture.

## What a launch does

There are a billion tokens of each meme, and nobody can make more.

| | |
|---|---|
| Half of the tokens | To everybody who committed YIN, in proportion. They are there at once, with nothing to claim |
| The other half, and 98% of the YIN | Into a symmetrical pool on Yin's exchange. Nobody owns this liquidity, so nobody can take it out |
| 1% of the YIN | Burned. This is the fee for making the token |
| 1% of the YIN | To the creator |

**Everybody pays the same price,** whether they came on the first day or the last. The pool then opens at that price,
less the 2%. So nobody can win by selling first: whoever sells all their tokens right after the launch gets back no more
than they put in. That is [proved](PROOFS.md).

This is where Yin differs most from pump.tires. There, the price climbs while people buy, about 800 million tokens go to
the buyers and 200 million to the pool, and the pool opens at what the last buyer paid. With one price for all, such a
split would open the pool at about four times what everybody paid. The first ones to sell would take that from the others.

| | pump.tires | Yin |
|---|---|---|
| A token launches when | It has collected 200 million PLS | It has the most YIN at the end of a round |
| How many | Any number | One every 14 days |
| Tokens | 1 billion | 1 billion |
| Price before the launch | Climbs with every buyer | The same for all |
| If it never launches | Sell back at the current price | Take all YIN back after a round |
| Liquidity | Locked for ever, on PulseX | Locked for ever, on Yin's exchange |
| Fee | 1% of each trade before the launch, burned | 1% of the YIN at the launch, burned |
| For the creator | 1% of the liquidity | 1% of the YIN |

## Pictures

Pictures are files on [IPFS](https://ipfs.tech). The official registry, a contract at `0x…0950`, keeps the path of each
token's picture, such as `ipfs://bafkrei…`. The path is made from the file's own hash, so nobody can swap the picture
for another. Any program can ask the registry with `imageOf(token)`, and the tokens of memes also answer `image()`.

**The picture storage of a node** is what hosts them. On the page "Network", its owner chooses one of three:

| | What the node keeps and gives to everybody |
|---|---|
| Off | nothing. Then it can't take a picture for a meme either |
| My own | what its owner uploaded. This is the usual choice |
| Also what I look at | the pictures of memes and other tokens that somebody looks at on this node too, up to 1 GB or what its owner says. If it gets full, the one that nobody has looked at for the longest time goes |

An upload is on the disk at once, so a restart doesn't lose it. If no token has it after a day, it goes. Without "Also what
I look at", pictures of others are only in memory for a while. The node gets them from other nodes of Yin or from IPFS,
checks them, and shows them on its pages and at `http://NODE/ipfs/PATH?or=TOKEN`.

**Nodes that can be reached from the internet are also nodes of IPFS:** they tell IPFS's directory which pictures they
keep, so every IPFS program and gateway can get them. A node at home [asks the
router](NETWORK.md#be-reachable) to let others in, so with most routers that needs no work.

**IPFS itself stores nothing.** It finds a file by its hash, as long as somebody's computer has it. So **after creating
a meme, keep your node running,** until others keep the picture too, or let another IPFS program do it: `ipfs pin add
PATH`. The servers of Yin's owner have nothing to do with pictures.

**If nobody gives a picture any more,** its meme's page says so. Whoever has the file can add it there again, for free and
without a transaction: the node sees from the hash that it is the right one.

**For memes,** the creator sets the picture, and can replace it as often as they like until the meme launches. "Change it" on
the meme's page does that.

**For any other token,** "Picture for a token" on the page "Meme" does it:

- Its creator can set it once, for free. That is final. The creator is the account that deployed the token, or its `owner()`.
- As long as there is none, anybody can be the first, for 1 YIN that is burned. The creator can still replace that one, once.

A picture can be a PNG, JPEG, GIF or WebP of up to 256 KB. The page makes larger ones smaller by itself. It always makes
a JPEG anew, because the file of a photo can say where it was taken.

> **A picture can't be taken back.** Once it is on IPFS, others can keep it for ever. Nobody checks what the pictures show.

[NFT.md](NFT.md#where-the-pictures-are) says more about pictures, and [what the node does on
IPFS](NFT.md#what-the-node-does-on-ipfs). It is the same for memes and for NFTs.

## For programs

| Address | Contract |
|---|---|
| `0x…094f` | [YinMeme](../contracts/meme/YinMeme.sol): the memes, the YIN in them, and the launch |
| `0x…0950` | [YinImages](../contracts/meme/YinImages.sol): the registry of the pictures |
| `0xfed4…7e87` | [YinNewImages](../contracts/meme/YinNewImages.sol): what the creators of memes chose instead, before the launch |

The registry keeps a creator's first choice for ever, and it is part of genesis, so it can't change. Replaced pictures are
therefore in a contract of their own, since version 0.1.1. It isn't part of genesis either: whoever replaces a picture first
also puts it on the chain, through the CREATE2 factory, and its address follows from its code. **Ask that contract for a
meme's picture:** it knows both. The registry, a token's own `image()` and nodes of version 0.1.0 only know the first one.

```sh
MEME=0x000000000000000000000000000000000000094f
IMAGES=0x0000000000000000000000000000000000000950

cast rpc yin_memes                      # the battle, from the most YIN on. Also: launched, newest
cast rpc yin_memes mine $YOU            # the memes with your YIN
cast send --unlocked --from $YOU $MEME --value 5ether \
    'propose(string,string,string,string,bytes32)' "Harbour Goose" HONK "Loud and proud" "" 0x$(printf '0%.0s' {1..64})
cast send --unlocked --from $YOU $MEME --value 2ether 'commit(uint256)' 1
cast send --unlocked --from $YOU $MEME 'takeBack(uint256,uint256)' 1 $(cast to-wei 2)

# A picture: hand the file to the node, and its hash to the registry. A meme's picture is the last argument of `propose`.
cast rpc yin_addImage 0x$(xxd -p picture.png | tr -d '\n')
cast send --unlocked --from $YOU $IMAGES 'setAsCreator(address,uint256,bytes32)' $TOKEN $NONCE 0x$(shasum -a 256 picture.png | cut -d' ' -f1)
cast call $IMAGES 'imageOf(address)(string)' $TOKEN

# Another picture for a meme in the battle. The contract is there once somebody has used it on the pages.
NEW_IMAGES=0xfed470e68fb8ee9deb95ae7fb395417536707e87
cast send --unlocked --from $YOU $NEW_IMAGES 'replace(uint256,bytes32)' $MEME_NUMBER 0x$(shasum -a 256 picture.png | cut -d' ' -f1)
cast call $NEW_IMAGES 'imageOf(address)(string)' $TOKEN
```

`ipfs add --cid-version 1 picture.png` gives a file of up to 256 KB the same path.

The token's address is known from the beginning, so a wallet can show it before the launch. The launch has a log like
any other, and its block shows it in the explorer. Transfers can't happen before that, because there is no token yet.

## What is checked

- **Proved:** a launch's YIN is exactly the burned part, the creator's and the pool's; all who committed never get more
  than their half together; and being the first to sell gains nothing. The [proofs](PROOFS.md) cover the formulas, not
  the contract itself.
- **Tested:** the contracts with random amounts and orders, the launch by the node, also on forks and with two nodes,
  and everything on the pages, in the browser extension and in the Android app.
- **Tested with IPFS's own program,** Kubo 0.43: it finds and reads a picture that only Yin has, a gateway shows it, and
  Yin gets one that only Kubo has. A second node of Yin that keeps what it looks at still gives a picture to Kubo when the
  creator's node is gone. In the public network, Yin has found and read a file that is there anyway. It has not
  announced one there yet.
- **Nobody has audited it,** and the contracts can't change after the first block.
