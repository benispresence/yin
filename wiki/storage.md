# What a node stores

A node stays small. It keeps every block, but drops the large signatures once they are two weeks old and nobody needs them any more.

## On the disk

| | How much |
|---|---|
| The chain without any transactions | about 2 GB a year |
| For each validator | 9 MB a year more |
| The latest two weeks | 0.4 GB, and 23 MB for each validator |
| Each transfer | 7 KB at first, and 0.24 KB after two weeks |
| Pictures that you uploaded | up to 2 GB, and you can change that |
| Pictures of others | nothing |

With 100 validators and no transactions, that is about 5.5 GB after a year. Blocks full of transfers would add 0.15 GB a day.

## In memory

About 20 MB at the beginning, and about 0.5 GB more for each year. Pictures that somebody is looking at take up to 64 MB. Mining with the full dataset takes over 1 GB on top.

## Settings

| Option | What it does |
|---|---|
| `--disk 10` | Stops the node when the chain takes 10 GB |
| `--images 500` | Your own pictures may take 500 MB. 0 turns pictures off |
| `--share-images 500` | Also keeps the [pictures](pictures.md) of memes and tokens that you look at, up to 500 MB |
| `--archive` | Keeps all signatures and the state of every block. Then it isn't small any more |
| `--data FOLDER` | Where everything is kept |
