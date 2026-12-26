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

**Every node keeps the pictures** that are in the registry. It gets them from other nodes, checks them, and shows them
on its pages and at `http://NODE/ipfs/PATH`. What no node of Yin has, it looks for on IPFS.

**Nodes that can be reached from the internet are also nodes of IPFS:** they tell IPFS's directory which pictures they
have, so every IPFS program and gateway can get them. A node at home [asks the router](NETWORK.md#be-reachable) to let
others in, so with most routers that needs no work.

**IPFS itself stores nothing.** It finds a file by its hash, as long as somebody's computer has it. For Yin's pictures,
those are the computers of everybody who runs a node. The servers of Yin's owner have nothing to do with pictures. So after
creating a meme, keep your node running until others have its picture.

**For memes,** the creator sets the picture, when creating it or once later.

**For any other token,** "Picture for a token" on the page "Meme" does it:

- Its creator can set it once, for free. That is final. The creator is the account that deployed the token, or its `owner()`.
- As long as there is none, anybody can be the first, for 1 YIN that is burned. The creator can still replace that one, once.

A picture can be a PNG, JPEG, GIF or WebP of up to 256 KB. The page makes larger ones smaller by itself. It always makes
a JPEG anew, because the file of a photo can say where it was taken.

> **A picture can't be taken back.** Once it is on IPFS, others can keep it for ever. Nobody checks what the pictures show.

A node keeps up to 512 MB of pictures. Beyond that, those of the memes with the least YIN go first. `--images` changes
the limit. With `--images 0`, the node has nothing to do with pictures, and `--ipfs off` keeps it away from IPFS.

### What the node does on IPFS

It speaks IPFS's own protocols: libp2p over TCP, with Noise and Yamux, on Yin's port 30946; Bitswap for the files; and
the directory, which it only asks and never serves. It gives out nothing but pictures from the registry, at most 1 GB in
an hour. IPFS's encryption is not safe from quantum computers. Here it only carries public pictures, and no key of a Yin
account has anything to do with it.

The directory forgets an entry after 48 hours, so the node renews each after 22. It does one search in three minutes,
which is enough for about 900 pictures. With more than that, some would be missing in the directory at times.

A node that others can't reach only looks for pictures there. Its own ones get to IPFS through the nodes it is connected to.

## For programs

| Address | Contract |
|---|---|
| `0x…094f` | [YinMeme](../contracts/meme/YinMeme.sol): the memes, the YIN in them, and the launch |
| `0x…0950` | [YinImages](../contracts/meme/YinImages.sol): the registry of the pictures |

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
  Yin gets one that only Kubo has. In the public network, Yin has found and read a file that is there anyway. It has not
  announced one there yet.
- **Nobody has audited it,** and the contracts can't change after the first block.
