//! What the client prints. In a terminal, it shows the logo, Yin's colors and short
//! lines. A program that reads it gets plain lines, which stay the same.

use crate::hex;
use std::io::IsTerminal;

enum Ink {
    Pink,
    Cyan,
    Blue,
    Dim,
    Good,
    Bad,
}

/// A color's number among the 256 that every terminal has. The bright ones are for a dark
/// background, which `Yin.command` makes. The others can be read on a light one too.
fn number(ink: &Ink, dark: bool) -> u8 {
    let (bright, any) = match ink {
        Ink::Pink => (198, 198),
        Ink::Cyan => (51, 32),
        Ink::Blue => (39, 32),
        Ink::Dim => (245, 243),
        Ink::Good => (154, 28),
        Ink::Bad => (209, 196),
    };
    if dark { bright } else { any }
}

fn dark() -> bool {
    std::env::var("COLORFGBG").is_ok_and(|v| v.ends_with(";0"))
}

fn set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| !v.is_empty() && v != "0")
}

fn colorful(terminal: bool) -> bool {
    let able = terminal && std::env::var_os("TERM").is_some_and(|t| t != "dumb");
    !set("NO_COLOR") && (able || set("CLICOLOR_FORCE"))
}

/// Whether somebody looks at it in a terminal.
pub fn fancy() -> bool {
    colorful(std::io::stdout().is_terminal())
}

fn paint(ink: Ink, text: &str) -> String {
    tint(number(&ink, dark()), text)
}

fn tint(color: u8, text: &str) -> String {
    format!("\x1b[38;5;{}m{}\x1b[0m", color, text)
}

/// A picture made of half blocks. Whatever touches the line above is drawn in reverse,
/// because that also fills the gap that some terminals leave between two lines.
fn pixels(row: &str) -> String {
    row.chars()
        .map(|c| match c {
            '█' => String::from("\x1b[7m \x1b[27m"),
            '▀' => String::from("\x1b[7m▄\x1b[27m"),
            _ => String::from(c),
        })
        .collect()
}

/// Each row of the logo with its pink, which gets deeper.
fn logo() -> [(u8, &'static str); 12] {
    [
        (205, "      ▄▄▄█▄ ▀██▄▄▄      "),
        (205, "    ▄██████▄  █████▄    "),
        (205, "  ▄█████████   ██████▄  "),
        (199, " ██████████▀   ████████ "),
        (199, "▄████████▀      ███████▄"),
        (198, "██████▀   ▄██▄  ████████"),
        (198, "████▀     ▀██▀  ████████"),
        (198, "▀██   ▄▄▄▄       ▀▀████▀"),
        (162, " █  ▄███████▄▄          "),
        (162, "   ▄██████████████▄▄█▀  "),
        (126, "    ▀██████████████▀    "),
        (126, "      ▀▀▀█████▀▀▀       "),
    ]
}

/// The logo and which network this is.
pub fn banner(version: &str, network: &str, chain_id: u64, genesis: &[u8]) {
    if !fancy() {
        println!("{} on {} (chain ID {})", version, network, chain_id);
        println!("genesis {}", hex::encode0x(genesis));
        return;
    }
    let genesis = hex::encode0x(genesis);
    let words = [
        pixels("▀▄ ▄▀ ▀█▀ █▄  █"),
        pixels("  █    █  █ ▀▄█"),
        pixels("  ▀   ▀▀▀ ▀   ▀"),
        String::new(),
        format!("{}  {}", paint(Ink::Cyan, network), paint(Ink::Dim, &format!("chain {}", chain_id))),
        paint(Ink::Dim, version),
        paint(Ink::Dim, &format!("genesis {}…{}", &genesis[..10], &genesis[genesis.len() - 8..])),
    ];
    println!();
    for (i, (color, row)) in logo().iter().enumerate() {
        let beside = i.checked_sub(2).and_then(|k| words.get(k)).map_or("", |w| w.as_str());
        println!("  {}   {}", tint(*color, &pixels(row)), beside);
    }
    println!();
}

/// A fact about the node: `plain` for programs, a label and a value in a terminal.
pub fn fact(plain: &str, label: &str, value: &str) {
    if fancy() {
        println!("  {} {}", paint(Ink::Dim, &format!("{:<11}", label)), value);
    } else {
        println!("{}", plain);
    }
}

/// The address that only the owner should have, or another one that matters.
pub fn address(plain: &str, label: &str, url: &str) {
    fact(plain, label, &if fancy() { paint(Ink::Cyan, url) } else { String::new() });
}

/// A line of the answer to a command, such as `yin key show`.
pub fn row(label: &str, value: &str) {
    fact(&format!("{:<11} {}", label, value), label, value);
}

/// Something that happened, such as a new peer.
pub fn event(text: &str) {
    if fancy() {
        println!("  {} {}", paint(Ink::Blue, "›"), paint(Ink::Dim, text));
    } else {
        println!("{}", text);
    }
}

/// Something that the owner should know.
pub fn note(text: &str) {
    if fancy() {
        println!("  {} {}", paint(Ink::Pink, "›"), text);
    } else {
        println!("{}", text);
    }
}

pub struct Line {
    pub number: u64,
    pub stake: bool,
    pub hash: [u8; 32],
    pub txs: usize,
    pub side: bool,
    /// The newest final block, if this one made it final.
    pub last: Option<u64>,
}

/// A new block.
pub fn block(b: &Line) {
    if fancy() {
        println!("{}", drawn(b));
        return;
    }
    let (kind, side) = (if b.stake { "stake" } else { "work " }, if b.side { " (side)" } else { "" });
    println!("block {} {} {} {} txs{}", b.number, kind, hex::encode0x(&b.hash[..8]), b.txs, side);
    if let Some(n) = b.last {
        println!("final {}", n);
    }
}

fn drawn(b: &Line) -> String {
    let (stone, kind) = if b.stake { (paint(Ink::Pink, "■"), "staked") } else { (paint(Ink::Blue, "■"), "mined ") };
    let txs = format!("{:>4} tx{}", b.txs, if b.txs == 1 { " " } else { "s" });
    let txs = if b.txs == 0 { paint(Ink::Dim, &txs) } else { txs };
    let mut end = String::new();
    if b.side {
        end = paint(Ink::Dim, "  not on the main chain");
    }
    if let Some(n) = b.last {
        end = paint(Ink::Good, &format!("  final {}", n));
    }
    let hash = hex::encode0x(&b.hash[..5]);
    format!("  {} {:>9}  {}{}  {}{}", stone, b.number, paint(Ink::Dim, kind), txs, paint(Ink::Dim, &format!("{}…", hash)), end)
}

/// The help, with commands and options in color.
pub fn help(text: &str) {
    if !fancy() {
        print!("{}", text);
        return;
    }
    for line in text.lines() {
        println!("{}", marked(line));
    }
}

fn marked(line: &str) -> String {
    let words = line.trim_start();
    let ink = if words.starts_with("yin ") && line.starts_with("  ") {
        Ink::Pink
    } else if words.starts_with("--") {
        Ink::Cyan
    } else {
        return String::from(line);
    };
    let before = &line[..line.len() - words.len()];
    let (name, rest) = words.split_at(words.find("  ").unwrap_or(words.len()));
    format!("{}{}{}", before, paint(ink, name), rest)
}

/// Why a command failed.
pub fn failed(why: &str) {
    if colorful(std::io::stderr().is_terminal()) {
        let (first, rest) = why.split_at(why.find('\n').unwrap_or(why.len()));
        eprintln!("{}{}", paint(Ink::Bad, first), rest);
    } else {
        eprintln!("{}", why);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text without its colors.
    fn bare(s: &str) -> String {
        s.split('\x1b').enumerate().map(|(i, p)| if i == 0 { p } else { p.split_once('m').map_or("", |x| x.1) }).collect()
    }

    #[test]
    fn terminal_lines() {
        let mut b = Line { number: 1234, stake: true, hash: [0xab; 32], txs: 1, side: false, last: Some(1200) };
        assert_eq!(bare(&drawn(&b)), "  ■      1234  staked   1 tx   0xababababab…  final 1200");
        b = Line { stake: false, txs: 12, side: true, last: None, ..b };
        assert_eq!(bare(&drawn(&b)), "  ■      1234  mined   12 txs  0xababababab…  not on the main chain");
        for line in ["  yin run [options]                 run a node", "    --slot SECONDS                  time", "  words", ""] {
            assert_eq!(bare(&marked(line)), line);
        }
        assert!(marked("    --dag      x").starts_with("    \x1b[38;5;"));
        assert_eq!(bare(&pixels("▀█▄")), "▄ ▄");
        assert!(logo().iter().all(|(_, row)| row.chars().count() == 24));
    }
}
