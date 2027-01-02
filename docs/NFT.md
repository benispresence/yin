# Names, NFTs and profile pictures

Yin has three things built in from its first block that other chains leave to companies: names that stand for an address, a
place to create and trade NFTs, and a registry of profile pictures. A part of each fee burns YIN. Nobody owns these
contracts, and nobody can change them.

> **Nobody has audited the contracts, and they can't change after the first block.** Anybody can create a collection with any
> name and any picture. Check a collection's address before you buy.

| | Costs | Where it goes |
|---|---|---|
| A name with 5 letters or more | 1 YIN a year | all of it burns |
| With 4 letters | 25 YIN a year | all of it burns |
| With 3 letters | 100 YIN a year | all of it burns |
| A collection | 1 YIN | all of it burns |
| The first sale of a picture | the creator's price | 1% burns, 99% to the creator |
| Each later sale of an NFT | the price | 1% burns, up to 10% to the creator, the rest to the seller |
| A profile picture | 0.1 YIN | all of it burns |

## Names

`alice.yin` stands for an address. The page "Names" and the wallet register one, for 1 to 10 years at a time. Wherever
the pages and the wallet ask for an address, a name does it too, and the wallet always shows the address behind it.

- **What a name can be:** 3 to 31 characters, from a to z, 0 to 9, and single hyphens inside. There are no other letters, so
  no two names look the same because of a foreign alphabet. `l` and `1` still look alike.
- **It works both ways.** A name stands for one address, which its owner can change. An address goes by one of the names that
  stand for it, and the explorer shows that one.
- **It ends.** After the last paid year it stands for nothing. For a month it can still be renewed, and nobody else can
  register it. Then anybody can have it, at the usual price. Anybody can pay for more years of any name, up to 100 years
  ahead.
- **It is an NFT.** Who buys it or gets it as a gift is also what it stands for from then on.

> **Somebody who watches the network can be faster.** A transaction that registers a name shows it before it is in a
> block. If the name is worth something to others, they can try to get it first. You pay nothing then but the fee for
> the transaction.

## Collections

A collection is up to 10,000 pictures under one name, such as a club of apes. "Create" on the page "NFTs" makes one:

1. **Add the pictures.** The page turns them into JPEG files of up to 256 KB, without what a photo says about where it
   was taken.
2. **Say what they show.** Each picture has elements, such as `Fur: Gold` or `Hat: Crown`. Type them, or add a table
   (`.csv`) or the `_metadata.json` of other NFT programs. Or let the page **mix the pictures** from layers: a folder
   for each element, with a transparent PNG for each value. `Crown#5.png` comes up 5 times as often as one with `#1`,
   and a file without a number counts as 10.
3. **Set the price,** your part of later sales, up to 10%, and who can buy.

Then the pictures and what they show can never change. Only the price of the pictures that nobody has yet can.

**Nothing is on the chain for a picture until somebody takes it,** so 10,000 cost no more than one. The creator can give
pictures away, and get all of them at once if there are at most 100.

**Rarity** is counted by the node from the elements. What few pictures have counts more: each element adds the number of all
pictures over the number of those that share it, and the highest sum has place 1. It says how rare a picture is, and
nothing about what it is worth.

## The market

"NFTs" trades the pictures of these collections, [names](#names), and [stakes](STAKING.md), whoever they belong to: a
stake is an NFT, and its coins and yield go with it. It trades nothing else, so an NFT is what its page says. Contracts
of others can be used with other markets.

- **Selling:** the NFT stays with you until it is sold. If you give it away or move it, the offer to sell ends for good.
- **Offers:** the owner can accept an offer until the day that you choose. Its YIN waits in the contract. You can take
  it back at any time, and after that day you have to: it doesn't come back by itself.
- **The creator's part** is what the collection says. It isn't due when creators sell what they own themselves.
- **A stake that validates can't be sold,** and its page says until when its coins are locked.

## Profile pictures

Any picture of a collection that you own can stand for your address: "Use as profile picture", on its page or in the wallet.
The registry on the chain keeps which one it is. The explorer, the other pages and the wallet show it next to the
address, and change it as soon as you choose another. Once you sell the picture, it is gone from your address.

## Where the pictures are

On [IPFS](https://ipfs.tech). The chain keeps 32 bytes for a collection: the hash of its folder, in which `1.jpg`,
`2.jpg` and so on lie next to `collection.json`. So the pictures can't be swapped, wherever they come from.

**A node keeps only what its owner uploaded to it,** and gives that to everybody who asks, on IPFS too. Everything else
it gets when somebody looks at it, from other nodes of Yin or from IPFS. It checks the hash, holds the picture in memory
for a while, at most 64 MB in all, and never writes it to the disk. So a node doesn't grow with other people's pictures. An
owner can choose to [keep the pictures of memes and other tokens too](MEME.md#pictures), but not those of collections.

> **IPFS itself stores nothing.** A picture is there as long as somebody's computer has it: **the creator's node has to
> stay on and reachable,** or somebody else has to keep the folder. Any IPFS program can: `ipfs pin add FOLDER`, with
> the path that the collection's page shows. So can the companies that keep files on IPFS for money.

A picture can't be taken back. Once it is out, others can keep it for ever, and nobody checks what the pictures show.

Uploads can take 2 GB of the creator's disk, or as many megabytes as `--images` says. [NETWORK.md](NETWORK.md#be-reachable)
says how a node at home can be reached.

### What the node does on IPFS

It speaks IPFS's own protocols: libp2p over TCP, with Noise and Yamux, on Yin's port 30946; Bitswap for the files; and
the directory, which it only asks and never serves. It gives out nothing but the uploads of its owner that the chain
names, and at most 1 GB in an hour. For a collection it announces the folder, not each file. IPFS's encryption is not
safe from quantum computers. Here it only carries public pictures, and no key of a Yin account has anything to do with
it.

The directory forgets an entry after 48 hours, so the node renews each after 22. It announces one in three minutes,
which is enough for about 900 of them. With `--ipfs off` the node stays away from IPFS, and with `--images 0` it has
nothing to do with pictures at all.

## For programs

| Address | Contract |
|---|---|
| `0x…0951` | [YinNames](../contracts/nft/YinNames.sol): the names, as NFTs |
| `0x…0952` | [YinCollections](../contracts/nft/YinCollections.sol): makes collections. Each is an ERC-721 contract of its own |
| `0x…0953` | [YinMarket](../contracts/nft/YinMarket.sol): sales and offers |
| `0x…0954` | [YinProfiles](../contracts/nft/YinProfiles.sol): the registry of profile pictures |

```sh
NAMES=0x0000000000000000000000000000000000000951
MARKET=0x0000000000000000000000000000000000000953
PROFILES=0x0000000000000000000000000000000000000954

cast rpc yin_resolveName alice                          # its address, or its price if it is free
cast rpc yin_names $YOU
cast send --unlocked --from $YOU $NAMES --value 2ether 'register(string,uint256)' alice 2
cast call $NAMES 'addressOf(string)(address)' alice
cast call $NAMES 'nameOf(address)(string)' $YOU

cast rpc yin_collections                                # the latest ones
cast rpc yin_nft $COLLECTION 0x7                        # owner, price, offers, elements and rarity
cast rpc yin_market                                     # what is for sale. With an address: only from there
cast send --unlocked --from $YOU $COLLECTION --value 10ether 'buy(uint256)' 7
cast send --unlocked --from $YOU $COLLECTION 'approve(address,uint256)' $MARKET 7
cast send --unlocked --from $YOU $MARKET 'list(address,uint256,uint256)' $COLLECTION 7 $(cast to-wei 100)
cast send --unlocked --from $BUYER $MARKET --value 100ether 'buy(address,uint256)' $COLLECTION 7

cast send --unlocked --from $YOU $PROFILES --value 0.1ether 'set(address,uint256)' $COLLECTION 7
cast call $PROFILES 'pictureOf(address)(address,uint256,string)' $YOU
curl http://127.0.0.1:8545/picture/$COLLECTION/7        # the file. Or by its path: /ipfs/bafybei…/7.jpg
```

The market takes an approval for one NFT only, not one for all of them. That is on purpose: the first ends when the NFT
moves, so an old price can't come back together with an NFT that returns to its owner.

### The format of `collection.json`

```json
{
  "format": "yin collection 1",
  "elements": [
    { "name": "Fur", "values": ["Gold", "Grey"] },
    { "name": "Hat", "values": ["Crown"] }
  ],
  "items": [[1, 0], [2, 1], [2, 0]]
}
```

`items` has one list for each picture, in order, and in it a number for each element: which of its values the picture
has, from 1, or 0 for none. Here the second picture has `Fur: Grey` and `Hat: Crown`. There can be 32 elements, 4,000
values in all, and 60 characters in a name or value. The file can have 1 MB.

If you make the folder yourself, `ipfs add -r --cid-version 1 FOLDER` prints its path, and "The pictures are on IPFS
already" on the page "Create" takes it. Each `N.jpg` can have 256 KB.

`tokenURI` answers with the name, the description and the picture's path, all in the link itself. The elements are only in
`collection.json`, where `contractURI` points.

## What is checked

- **Tested:** the contracts with random orders of registering, renewing, listing, buying, offering and moving, and that
  no YIN appears or gets lost in them. The node reads the same from the chain as the contracts say. Everything on the
  pages, in the browser extension and in the Android app, too.
- **Tested with IPFS's own program,** Kubo 0.43: it keeps a collection's folder from Yin and makes the same one from the
  same files, and Yin shows a collection that only Kubo has. In the public network, this has not been tried yet.
- **Not proved, and not audited.** [PROOFS.md](PROOFS.md) says what is proved: that the node, which handles pictures and
  files from strangers, has no memory errors.
