# How Yin looks

The node's pages, the wallet and the terminal share one look: near-black and sky blue, with hot pink for what can be
pressed and cyan for what is live. It works in light and in dark mode, and follows the setting of the computer or phone.

| | Light | Dark | For |
|---|---|---|---|
| Pink | `#fa298f` | `#fa298f` | buttons, the current page, the newest block. The text on it is near-black |
| Blue | `#0171b2` | `#0171b2` | the board of blocks and other large areas |
| Cyan | `#0171b2` | `#01f0f7` | live data: curves, bars, the name of the network |
| Page | `#f4fafd` | `#050b14` | the background |

The colors are in `src/ui/base.css`. Blocks are stones on a board: black if mined, white if staked.

## The logo and the icons

The logo is a pinwheel of three black blades on neon pink, which gets deeper from `#fd3cae` through `#fa298f` to
`#a01a7e`. Images made with FLUX by Black Forest Labs were the model for the icons. All of them are drawn as shapes that
stay sharp at every size, and are in `src/look.rs`.

**The logo is alive.** It turns once when somebody presses it, and keeps turning while something loads: slow, fast, and
slow again, in 2.6 seconds. Meanwhile its blades get thin, then thick, and then what they were. It only shows for what
takes longer than a quarter of a second, ends with a whole turn, and goes on over a change of the page. For those who have
asked their computer for less motion, only the blades move. `src/ui/alive.js` says when, and `src/ui/base.css` how.

## The fonts

They stand in for the ones of the game [Marathon](https://www.gamefontlibrary.com/games/marathon). Those are commercial,
so Yin could only carry them with a license for each. These are free under the SIL Open Font License, and come with the
node and the wallet, so no page asks another server for a font.

| In Yin | Made from | In place of | For |
|---|---|---|---|
| Yin Wide | Archivo, stretched | Shapiro | headings, buttons, text |
| Yin Mono | Fragment Mono | PP Fraktion Mono | addresses, hashes, columns of numbers |
| Yin Tech | Kode Mono | KH Interference | small labels, clocks |
| Yin Serif | DM Serif Display | Ivy Presto Display | what a meme says about itself |
| Departure Mono | unchanged | | the terminal |

The first four hold only the letters that Yin needs, so they have names of their own.
`src/ui/fonts/LICENSE` has the terms and the names of their makers.

## Few words

A page says what is, and what can be done. What it means is behind a small **i** next to it, which opens with a click, a
tap or the keyboard, and in most browsers when the mouse is over it. It works without JavaScript.

Before something that can't be undone or can cost coins, one short sentence stays in sight, such as "Whoever has them has
your coins." The details are behind the **i** there too.

**Longer texts are in the wiki,** in the folder `wiki/`, one file for each topic. The node's pages and the wallet show the
same files, and "Wiki" at the top opens the topic that belongs to the page. `src/wiki.rs` reads them: the first line is the
title, the first paragraph says what the topic is about, and the rest is a small part of Markdown. A new topic needs its
file and two lines there. Tests check that every link leads somewhere, and that the most important numbers are those of the
code.

## The terminal

In a terminal, `yin` shows the logo and one line for each block, with a blue square if it was mined and a pink one if it
was staked. A program that reads its output gets plain lines, as before. `NO_COLOR=1` turns the colors off, and
`CLICOLOR_FORCE=1` turns them on everywhere.

On a Mac, `Yin.command` also gives its Terminal window a dark background and Departure Mono. It doesn't install the font:
macOS forgets it at the next login. When Yin stops, the window is as it was. `YIN_LOOK=plain ./Yin.command` leaves the
window alone. For another terminal, install `src/ui/fonts/DepartureMono-Regular.otf` and choose it there; it is sharpest at
11 and 22 points.
