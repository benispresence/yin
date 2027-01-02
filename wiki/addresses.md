# Built-in contracts

These contracts are part of Yin's first block. They have no owner and no switch, and can never change.

| Address | What it is |
|---|---|
| `0x0000000000000000000000000000000000000946` | Validators and their bonds |
| `0x0000000000000000000000000000000000000947` | Stakes, as NFTs |
| `0x0000000000000000000000000000000000000948` | The burner: what is sent here is gone |
| `0x0000000000000000000000000000000000000949` | YIN as a token, one for one |
| `0x000000000000000000000000000000000000094a` | Symmetrical pools |
| `0x000000000000000000000000000000000000094b` | Asymmetrical pools |
| `0x000000000000000000000000000000000000094c` | Swap |
| `0x000000000000000000000000000000000000094d` | Asymmetrical liquidity, as NFTs |
| `0x000000000000000000000000000000000000094e` | What a swap would give |
| `0x000000000000000000000000000000000000094f` | Memes |
| `0x0000000000000000000000000000000000000950` | Pictures of tokens |
| `0x0000000000000000000000000000000000000951` | Names, as NFTs |
| `0x0000000000000000000000000000000000000952` | Collections |
| `0x0000000000000000000000000000000000000953` | The market for NFTs |
| `0x0000000000000000000000000000000000000954` | Profile pictures |
| `0x0000000000000000000000000000000000000955` | The code that all collections share |
| `0xfed470e68fb8ee9deb95ae7fb395417536707e87` | Pictures of memes that replaced others. It is there once somebody has used it |

Don't send YIN or tokens to them by hand. Only the burner is made for that.

Their sources are in Yin's folder `contracts`, and the documents in `docs` have examples for each of them.
