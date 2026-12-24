//! JSON text, as JSON-RPC uses it. Numbers are kept as text, so that no
//! precision is lost.

use std::fmt::Write;

#[derive(Clone, PartialEq, Debug)]
pub enum Json {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

const MAX_DEPTH: usize = 128;

struct Parser<'a> {
    text: &'a [u8],
    at: usize,
}

impl<'a> Parser<'a> {
    fn space(&mut self) {
        while self.at < self.text.len() && matches!(self.text[self.at], b' ' | b'\n' | b'\r' | b'\t') {
            self.at += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    fn word(&mut self, word: &str, value: Json) -> Option<Json> {
        if self.text[self.at..].starts_with(word.as_bytes()) {
            self.at += word.len();
            Some(value)
        } else {
            None
        }
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.space();
        match self.peek()? {
            b'n' => self.word("null", Json::Null),
            b't' => self.word("true", Json::Bool(true)),
            b'f' => self.word("false", Json::Bool(false)),
            b'"' => Some(Json::String(self.string()?)),
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                self.space();
                if self.peek()? == b']' {
                    self.at += 1;
                    return Some(Json::Array(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    self.space();
                    let next = self.peek()?;
                    self.at += 1;
                    match next {
                        b',' => {}
                        b']' => return Some(Json::Array(items)),
                        _ => return None,
                    }
                }
            }
            b'{' => {
                self.at += 1;
                let mut fields = Vec::new();
                self.space();
                if self.peek()? == b'}' {
                    self.at += 1;
                    return Some(Json::Object(fields));
                }
                loop {
                    self.space();
                    let key = self.string()?;
                    self.space();
                    if self.peek()? != b':' {
                        return None;
                    }
                    self.at += 1;
                    let value = self.value(depth + 1)?;
                    fields.push((key, value));
                    self.space();
                    let next = self.peek()?;
                    self.at += 1;
                    match next {
                        b',' => {}
                        b'}' => return Some(Json::Object(fields)),
                        _ => return None,
                    }
                }
            }
            b'-' | b'0'..=b'9' => {
                let start = self.at;
                while self.at < self.text.len()
                    && matches!(self.text[self.at], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
                {
                    self.at += 1;
                }
                let digits = String::from_utf8(self.text[start..self.at].to_vec()).ok()?;
                Some(Json::Number(digits))
            }
            _ => None,
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let digits = self.text.get(self.at..self.at + 4)?;
        let mut v = 0u32;
        for d in digits {
            v = v * 16 + (*d as char).to_digit(16)?;
        }
        self.at += 4;
        Some(v)
    }

    fn string(&mut self) -> Option<String> {
        if self.peek()? != b'"' {
            return None;
        }
        self.at += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = self.peek()?;
            self.at += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = self.peek()?;
                    self.at += 1;
                    match e {
                        b'"' | b'\\' | b'/' => out.push(e),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let mut code = self.hex4()?;
                            if (0xd800..0xdc00).contains(&code) && self.text[self.at..].starts_with(b"\\u") {
                                self.at += 2;
                                let low = self.hex4()?;
                                if !(0xdc00..0xe000).contains(&low) {
                                    return None;
                                }
                                code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
                            }
                            let c = char::from_u32(code).unwrap_or('\u{fffd}');
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => return None,
                    }
                }
                _ if c < 0x20 => return None,
                _ => out.push(c),
            }
        }
    }
}

pub fn parse(text: &str) -> Option<Json> {
    let mut p = Parser { text: text.as_bytes(), at: 0 };
    let v = p.value(0)?;
    p.space();
    if p.at == p.text.len() { Some(v) } else { None }
}

/// The text that a contract's function returned: as a string, or as 32 bytes,
/// as some old tokens do.
pub fn abi_text(output: &[u8]) -> Option<String> {
    if output.len() == 32 {
        let end = output.iter().position(|b| *b == 0).unwrap_or(32);
        return String::from_utf8(output[..end].to_vec()).ok();
    }
    let number = |at: usize| {
        let word = output.get(at..at.checked_add(32)?)?;
        if word[..28].iter().any(|b| *b != 0) {
            return None;
        }
        Some(u32::from_be_bytes([word[28], word[29], word[30], word[31]]) as usize)
    };
    let at = number(0)?;
    let start = at.checked_add(32)?;
    let bytes = output.get(start..start.checked_add(number(at)?)?)?;
    String::from_utf8(bytes.to_vec()).ok()
}

pub fn text(s: &str) -> Json {
    Json::String(String::from(s))
}

pub fn number(v: u64) -> Json {
    Json::Number(format!("{}", v))
}

/// A quantity, in JSON-RPC's hexadecimal form.
pub fn quantity(v: u64) -> Json {
    Json::String(format!("0x{:x}", v))
}

pub fn data(bytes: &[u8]) -> Json {
    Json::String(crate::hex::encode0x(bytes))
}

pub fn object(fields: Vec<(&str, Json)>) -> Json {
    let mut out = Vec::with_capacity(fields.len());
    for (k, v) in fields {
        out.push((String::from(k), v));
    }
    Json::Object(out)
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(fields) => {
                for (k, v) in fields {
                    if k.as_str() == key {
                        return Some(v);
                    }
                }
                None
            }
            _ => None,
        }
    }

    #[cfg(feature = "ethereum")]
    pub fn at(&self, index: usize) -> Option<&Json> {
        self.array()?.get(index)
    }

    pub fn str(&self) -> Option<&str> {
        match self {
            Json::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn fields(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Object(fields) => Some(fields),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Json::Null)
    }

    /// A number, or text that holds a decimal or 0x number.
    pub fn u256(&self) -> Option<crate::u256::U256> {
        match self {
            Json::Number(n) => crate::u256::U256::from_dec(n),
            Json::String(s) => crate::u256::U256::parse(s),
            _ => None,
        }
    }

    pub fn u64(&self) -> Option<u64> {
        self.u256()?.to_u64()
    }

    pub fn bytes(&self) -> Option<Vec<u8>> {
        crate::hex::decode(self.str()?)
    }

    pub fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(true) => out.push_str("true"),
            Json::Bool(false) => out.push_str("false"),
            Json::Number(n) => out.push_str(n),
            Json::String(s) => write_string(out, s),
            Json::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write(out);
                }
                out.push(']');
            }
            Json::Object(fields) => {
                out.push('{');
                for (i, (k, v)) in fields.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_string(out, k);
                    out.push(':');
                    v.write(out);
                }
                out.push('}');
            }
        }
    }

    pub fn show(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }
}

fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}
