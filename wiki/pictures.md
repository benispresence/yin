# Pictures and IPFS

Pictures of memes, tokens and NFTs are on IPFS, a network that finds a file by its hash. Yin's chain keeps only that hash, so nobody can swap a picture for another.

## Who has the pictures

> IPFS itself stores nothing. A picture is there as long as somebody's computer has it.

- **Your node keeps what you uploaded,** and gives it to everybody who asks.
- **Pictures of others** come when somebody looks at them. The node checks them and keeps them in memory for a while.
- **The two built-in servers** have nothing to do with pictures.

So after you create a meme or a collection, keep your node on and [reachable](network.md#let-others-reach-you).

## Picture storage

Your node can be one of the computers that keep pictures for everybody. Choose it under "Picture storage" on the page [Network](/network):

- **Off:** it keeps none. Then you can't upload a picture for a meme either.
- **My own:** it keeps what you upload.
- **Also what I look at:** it also keeps the pictures of memes and other tokens that you look at, up to the room that you give it. So they stay there when their creator's computer is off.

## If a picture is missing

The page of a meme says if nobody has given its picture to your node. If you have the file, press "Add the file" and choose it. That costs nothing. It has to be the very same file, because the chain knows its hash.

If you created the meme, you can also choose another picture until it launches: press "Change it". That is a transaction, so it costs the network fee.

## Let somebody else keep them too

Any IPFS program can: `ipfs pin add PATH`, with the path that the page of the collection or token shows. There are also companies that keep files on IPFS for money.

## The registries

Four places on the chain say which picture belongs to what. Any program can ask them, for ever:

| | Address |
|---|---|
| Pictures of tokens | `0x0000000000000000000000000000000000000950` |
| Pictures that replaced others | `0xfed470e68fb8ee9deb95ae7fb395417536707e87` |
| Collections | `0x0000000000000000000000000000000000000952` |
| Profile pictures | `0x0000000000000000000000000000000000000954` |

## Good to know

- **A picture can't be taken back.** Once it is out, others can keep it for ever, and nobody checks what the pictures show.
- Your node also speaks IPFS's own language, so other IPFS programs can get your pictures. `--ipfs off` turns that off.
- IPFS sees which files your node asks for.
