//! Pages for the node and the wallet. Text from outside can only go in through
//! `fill` and `text`, which escape it: templates have to be part of the program.

use crate::account::Address;
use crate::u256::U256;
use crate::{hex, look};

#[derive(Clone, Default)]
pub struct Html(String);

/// Escapes text, for an element or for an attribute in double quotes.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            // Characters that change the direction of the text around them.
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => out.push('\u{fffd}'),
            _ => out.push(c),
        }
    }
    out
}

impl Html {
    pub fn new() -> Html {
        Html(String::new())
    }

    pub fn raw(&mut self, template: &'static str) -> &mut Html {
        self.0.push_str(template);
        self
    }

    pub fn text(&mut self, text: &str) -> &mut Html {
        self.0.push_str(&escape(text));
        self
    }

    /// Adds a template, with a text in the place of each `{}`.
    pub fn fill(&mut self, template: &'static str, texts: &[&str]) -> &mut Html {
        for (i, part) in template.split("{}").enumerate() {
            if i > 0 {
                self.text(texts.get(i - 1).unwrap_or(&""));
            }
            self.0.push_str(part);
        }
        self
    }

    pub fn add(&mut self, other: &Html) -> &mut Html {
        self.0.push_str(&other.0);
        self
    }

    /// A small button that explains something, when it is pressed or under the
    /// pointer. It needs no script. The words are a part of the program.
    pub fn info(&mut self, words: &'static str) -> &mut Html {
        let mut inside = Html::new();
        inside.raw(words);
        self.info_with(&inside)
    }

    /// The same with words that depend on something.
    pub fn info_with(&mut self, words: &Html) -> &mut Html {
        self.raw("<details class=\"info\"><summary aria-label=\"What is this?\">i</summary><div class=\"tip\">");
        self.add(words).raw("</div></details>")
    }

    /// A heading with its explanation beside it.
    pub fn titled(&mut self, tag: &'static str, title: &str, words: &'static str) -> &mut Html {
        self.raw("<div class=\"titled\"><").raw(tag).raw(">").text(title).raw("</").raw(tag).raw(">");
        self.info(words).raw("</div>")
    }

    /// The label of a field, with its explanation beside it.
    pub fn label(&mut self, field: &str, label: &str, words: &'static str) -> &mut Html {
        self.fill("<div class=\"titled\"><label for=\"{}\">{}</label>", &[field, label]).info(words).raw("</div>")
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn show(self) -> String {
        self.0
    }
}

/// An amount with `decimals` places, exact, without zeros at its end and with a
/// space between thousands.
pub fn units(v: U256, decimals: usize) -> String {
    let digits = v.to_dec();
    let digits = format!("{}{}", "0".repeat((decimals + 1).saturating_sub(digits.len())), digits);
    let (whole, part) = digits.split_at(digits.len() - decimals);
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push('\u{202f}');
        }
        out.push(c);
    }
    let part = part.trim_end_matches('0');
    if !part.is_empty() {
        out.push('.');
        out.push_str(part);
    }
    out
}

/// Like `units`, but cut after `places` places. A `~` in front says that
/// something was cut.
pub fn about(v: U256, decimals: usize, places: usize) -> String {
    let cut = U256::from_u64(10).wpow(U256::from_u64(decimals.saturating_sub(places) as u64));
    let rest = v.rem(cut);
    if rest.is_zero() {
        return units(v, decimals);
    }
    let kept = v.wsub(rest);
    if kept.is_zero() {
        return format!("<0.{}1", "0".repeat(places.saturating_sub(1)));
    }
    format!("~{}", units(kept, decimals))
}

/// A number, rounded down to about so many digits that count.
pub fn digits(v: U256, decimals: u8, many: i64) -> String {
    let (len, decimals) = (v.to_dec().len() as i64, decimals as i64);
    let places = (many - (len - decimals)).max(2).min(decimals);
    String::from(about(v, decimals as usize, places as usize).trim_start_matches('~'))
}

/// Reads an amount such as `1.5`. None if it isn't one, or if it has more
/// places than there are.
pub fn parse_units(text: &str, decimals: usize) -> Option<U256> {
    let text: String = text.chars().filter(|c| !matches!(c, ' ' | '\u{202f}' | '\u{a0}')).collect();
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if (whole.is_empty() && part.is_empty()) || !digits(whole) || !digits(part) || part.len() > decimals {
        return None;
    }
    let all = format!("{}{}{}", whole, part, "0".repeat(decimals - part.len()));
    let all = all.trim_start_matches('0');
    if all.is_empty() { Some(U256::ZERO) } else { U256::from_dec(all) }
}

/// An address or a hash that is cut in its middle.
pub fn short(bytes: &[u8]) -> String {
    let t = hex::encode0x(bytes);
    if t.len() <= 18 { t } else { format!("{}…{}", &t[..8], &t[t.len() - 6..]) }
}

pub fn count(v: u64) -> String {
    units(U256::from_u64(v), 0)
}

/// How long ago something was.
pub fn ago(time: u64, now: u64) -> String {
    let s = now.saturating_sub(time);
    let (n, unit) = match s {
        0..=89 => return format!("{} s ago", s),
        90..=5399 => ((s + 30) / 60, "min"),
        5400..=129_599 => ((s + 1800) / 3600, "h"),
        _ => ((s + 43200) / 86400, "days"),
    };
    format!("{} {} ago", n, unit)
}

/// A Unix time as a date in UTC.
pub fn date(time: u64) -> String {
    let (days, rest) = ((time / 86400) as i64, time % 86400);
    // Howard Hinnant's algorithm, for years that start in March.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + (month <= 2) as i64;
    format!("{}-{:02}-{:02} {:02}:{:02}:{:02} UTC", year, month, day, rest / 3600, rest / 60 % 60, rest % 60)
}

/// A picture of an address: black and white stones on a small board. Two
/// addresses that look alike in text have different ones.
pub fn position(a: &Address, class: &'static str) -> Html {
    let hash = crate::crypto::keccak::keccak256(a);
    let mut out = Html::new();
    out.fill("<svg class=\"{}\" viewBox=\"0 0 60 60\" aria-hidden=\"true\">", &[class]);
    out.raw("<rect class=\"field\" width=\"60\" height=\"60\" rx=\"6\"/><path class=\"grid\" d=\"");
    for i in 0..5u32 {
        let at = format!("{}", 10 + 10 * i);
        out.fill("M10 {}H50M{} 10V50", &[&at, &at]);
    }
    out.raw("\"/>");
    for i in 0..25usize {
        let v = (hash[i / 4] >> (2 * (i % 4))) & 3;
        if v < 2 {
            let (x, y) = (format!("{}", 10 + 10 * (i % 5)), format!("{}", 10 + 10 * (i / 5)));
            let kind = if v == 0 { "black" } else { "white" };
            out.fill("<circle class=\"{}\" cx=\"{}\" cy=\"{}\" r=\"4.6\"/>", &[kind, &x, &y]);
        }
    }
    out.raw("</svg>");
    out
}

/// A token's picture: stones on a small round board, by its address. Tokens with
/// the same name look different. YIN, which has no address, has Yin's logo.
pub fn coin(a: &Address, class: &str) -> Html {
    let mut out = Html::new();
    if *a == [0; 20] {
        out.fill("<svg class=\"{}\" viewBox=\"0 0 200 200\" aria-hidden=\"true\">", &[class]).raw(look::LOGO).raw("</svg>");
        return out;
    }
    out.fill("<svg class=\"{}\" viewBox=\"0 0 36 36\" aria-hidden=\"true\">", &[class]);
    out.raw("<circle class=\"field\" cx=\"18\" cy=\"18\" r=\"18\"/>");
    out.raw("<path class=\"grid\" d=\"M9 9H27M9 18H27M9 27H27M9 9V27M18 9V27M27 9V27\"/>");
    let hash = crate::crypto::keccak::keccak256(a);
    for i in 0..9usize {
        let v = hash[i] % 5;
        if v < 4 {
            let (x, y) = (format!("{}", 9 + 9 * (i % 3)), format!("{}", 9 + 9 * (i / 3)));
            out.fill("<circle class=\"{}\" cx=\"{}\" cy=\"{}\" r=\"4.2\"/>", &[if v < 2 { "black" } else { "white" }, &x, &y]);
        }
    }
    out.raw("</svg>");
    out
}

/// The same picture as a file of its own, where the page's styles don't reach.
pub fn coin_file(a: &Address) -> String {
    let mut out = coin(a, "").show().replacen("<svg class=\"\"", "<svg xmlns=\"http://www.w3.org/2000/svg\"", 1);
    for (class, style) in [
        ("field", "fill=\"#0171b2\""),
        ("grid", "stroke=\"#5cc4ea\" stroke-width=\"0.8\" fill=\"none\""),
        ("black", "fill=\"#050b14\""),
        ("white", "fill=\"#f3f9fc\""),
    ] {
        out = out.replace(&format!("class=\"{}\"", class), style);
    }
    out
}
