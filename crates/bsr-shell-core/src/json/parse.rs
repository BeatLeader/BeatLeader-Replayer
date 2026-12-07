use std::collections::BinaryHeap;

use super::{array_index, plain_len, Json, Object};

const MAX_DEPTH: usize = 512;
const LINEAR_KEY_SEARCH_MAX: usize = 32;
const EXACT_POWERS_OF_TEN: [f64; 16] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
];

/// JSON.parse: a duplicate key keeps its first position with the last value.
pub fn parse(text: &str) -> Result<Json, String> {
    let mut parser = Parser {
        text,
        bytes: text.as_bytes(),
        pos: 0,
        items: Vec::new(),
        entries: Object::new(),
    };
    parser.skip_whitespace();
    let value = parser.value(0)?;
    parser.skip_whitespace();
    if parser.pos != parser.bytes.len() {
        return Err(format!("JSON: unexpected text at {}", parser.pos));
    }
    Ok(value)
}

/// [`parse`], null for text that is no JSON.
pub fn parse_or_null(text: &str) -> Json {
    parse(text).unwrap_or(Json::Null)
}

/// FNV-1a.
fn key_hash(key: &str) -> usize {
    key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    }) as usize
}

/// The key's position among the entries, or the empty slot for it.
fn probe(slots: &[usize], entries: &[(String, Json)], key: &str) -> Result<usize, usize> {
    let mask = slots.len() - 1;
    let mut slot = key_hash(key) & mask;
    loop {
        match slots[slot] {
            0 => return Err(slot),
            filled if entries[filled - 1].0 == key => return Ok(filled - 1),
            _ => slot = (slot + 1) & mask,
        }
    }
}

/// An object being parsed: its entries on top of the parser's entry stack in first-seen order, until finish puts them
/// in obj_set's order.
struct OpenObject {
    start: usize,
    /// Open addressing over the entries (position + 1, 0 for none), once they outgrow a linear search.
    slots: Vec<usize>,
    last_index: Option<u32>,
    has_other_keys: bool,
    needs_sort: bool,
}

impl OpenObject {
    fn new(start: usize) -> OpenObject {
        OpenObject {
            start,
            slots: Vec::new(),
            last_index: None,
            has_other_keys: false,
            needs_sort: false,
        }
    }

    // Out of line, the recursive frames stay as small as before: a release build needs the same stack at MAX_DEPTH.
    #[inline(never)]
    fn set(&mut self, stack: &mut Object, key: String, value: Json) {
        let entries = &mut stack[self.start..];
        let found = if self.slots.is_empty() {
            entries.iter().position(|(k, _)| *k == key).ok_or(None)
        } else {
            probe(&self.slots, entries, &key).map_err(Some)
        };
        let empty_slot = match found {
            Ok(at) => {
                entries[at].1 = value;
                return;
            }
            Err(slot) => slot,
        };
        match array_index(&key) {
            Some(index) => {
                if self.has_other_keys || self.last_index.is_some_and(|last| last > index) {
                    self.needs_sort = true;
                }
                self.last_index = Some(index);
            }
            None => self.has_other_keys = true,
        }
        stack.push((key, value));
        let len = stack.len() - self.start;
        if len > LINEAR_KEY_SEARCH_MAX {
            match empty_slot {
                Some(slot) if 2 * len <= self.slots.len() => self.slots[slot] = len,
                _ => self.rebuild_slots(&stack[self.start..]),
            }
        }
    }

    fn rebuild_slots(&mut self, entries: &[(String, Json)]) {
        self.slots = vec![0; (4 * entries.len()).next_power_of_two()];
        for (at, (key, _)) in entries.iter().enumerate() {
            if let Err(slot) = probe(&self.slots, entries, key) {
                self.slots[slot] = at + 1;
            }
        }
    }

    fn finish(self, stack: &mut Object) -> Object {
        let object: Object = stack.drain(self.start..).collect();
        if !self.needs_sort {
            return object;
        }
        let order: BinaryHeap<(u32, usize)> = object
            .iter()
            .enumerate()
            .filter_map(|(at, (key, _))| Some((array_index(key)?, at)))
            .collect();
        let mut entries: Vec<Option<(String, Json)>> = object.into_iter().map(Some).collect();
        let mut sorted: Object = order
            .into_sorted_vec()
            .into_iter()
            .filter_map(|(_, at)| entries[at].take())
            .collect();
        sorted.extend(entries.into_iter().flatten());
        sorted
    }
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
    /// The open arrays' items and objects' entries: each array or object is allocated once, at its full length.
    items: Vec<Json>,
    entries: Object,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    /// Digits appended to a mantissa (wrapping past u64) and their count.
    fn digits(&mut self, mut mantissa: u64) -> (u64, usize) {
        let start = self.pos;
        while let Some(digit) = self.peek().filter(u8::is_ascii_digit) {
            mantissa = mantissa
                .wrapping_mul(10)
                .wrapping_add(u64::from(digit - b'0'));
            self.pos += 1;
        }
        (mantissa, self.pos - start)
    }

    fn error<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("JSON: {what} at {}", self.pos))
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        if found {
            self.pos += 1;
        }
        found
    }

    fn eat_literal(&mut self, literal: &str) -> bool {
        let found = self.bytes[self.pos..].starts_with(literal.as_bytes());
        if found {
            self.pos += literal.len();
        }
        found
    }

    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > MAX_DEPTH {
            return self.error("too deep");
        }
        match self.peek() {
            None => self.error("unexpected end"),
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') if self.eat_literal("true") => Ok(Json::Bool(true)),
            Some(b'f') if self.eat_literal("false") => Ok(Json::Bool(false)),
            Some(b'n') if self.eat_literal("null") => Ok(Json::Null),
            Some(c) if c == b'-' || c.is_ascii_digit() => self.number(),
            _ => self.error("unexpected character"),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, String> {
        self.pos += 1;
        self.skip_whitespace();
        if self.eat(b'}') {
            return Ok(Json::Obj(Object::new()));
        }
        let mut object = OpenObject::new(self.entries.len());
        loop {
            self.skip_whitespace();
            if self.peek() != Some(b'"') {
                return self.error("expected a key");
            }
            let key = self.string()?;
            self.skip_whitespace();
            if !self.eat(b':') {
                return self.error("expected ':'");
            }
            self.skip_whitespace();
            let value = self.value(depth + 1)?;
            object.set(&mut self.entries, key, value);
            self.skip_whitespace();
            if self.eat(b',') {
                continue;
            }
            if self.eat(b'}') {
                return Ok(Json::Obj(object.finish(&mut self.entries)));
            }
            return self.error("expected ',' or '}'");
        }
    }

    fn array(&mut self, depth: usize) -> Result<Json, String> {
        self.pos += 1;
        self.skip_whitespace();
        if self.eat(b']') {
            return Ok(Json::Arr(Vec::new()));
        }
        let start = self.items.len();
        loop {
            self.skip_whitespace();
            let item = self.value(depth + 1)?;
            self.items.push(item);
            self.skip_whitespace();
            if self.eat(b',') {
                continue;
            }
            if self.eat(b']') {
                return Ok(Json::Arr(self.items.drain(start..).collect()));
            }
            return self.error("expected ',' or ']'");
        }
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        let negative = self.eat(b'-');
        let integer_start = self.pos;
        let (mantissa, integer_digits) = self.digits(0);
        if integer_digits == 0 || (self.bytes[integer_start] == b'0' && integer_digits > 1) {
            return self.error("bad number");
        }
        let (mantissa, fraction_digits) = if self.eat(b'.') {
            let (mantissa, fraction_digits) = self.digits(mantissa);
            if fraction_digits == 0 {
                return self.error("bad number");
            }
            (mantissa, fraction_digits)
        } else {
            (mantissa, 0)
        };
        let has_exponent = matches!(self.peek(), Some(b'e' | b'E'));
        if !has_exponent && integer_digits + fraction_digits < EXACT_POWERS_OF_TEN.len() {
            // Both operands exact: the quotient is the correctly rounded value, as str::parse and JSON.parse give.
            let magnitude = mantissa as f64 / EXACT_POWERS_OF_TEN[fraction_digits];
            return Ok(Json::Num(if negative { -magnitude } else { magnitude }));
        }
        if has_exponent {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if self.digits(0).1 == 0 {
                return self.error("bad number");
            }
        }
        // str::parse is correctly rounded, as JSON.parse.
        self.text[start..self.pos]
            .parse::<f64>()
            .map(Json::Num)
            .map_err(|e| format!("JSON: {e}"))
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let Some(digits) = self.bytes.get(self.pos..self.pos + 4) else {
            return self.error("bad escape");
        };
        let value = digits.iter().try_fold(0, |value, &digit| {
            char::from(digit)
                .to_digit(16)
                .map(|digit| value * 16 + digit)
        });
        let Some(value) = value else {
            return Err("JSON: bad \\u escape".to_string());
        };
        self.pos += 4;
        Ok(value)
    }

    fn unicode_escape(&mut self) -> Result<char, String> {
        let high = self.hex4()?;
        let code_point =
            if (0xd800..0xdc00).contains(&high) && self.bytes[self.pos..].starts_with(b"\\u") {
                let before_low = self.pos;
                self.pos += 2;
                let low = self.hex4()?;
                if (0xdc00..0xe000).contains(&low) {
                    0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00)
                } else {
                    self.pos = before_low;
                    0xfffd
                }
            } else {
                high
            };
        // A lone surrogate: JavaScript keeps it, a Rust String can't.
        Ok(char::from_u32(code_point).unwrap_or('\u{fffd}'))
    }

    /// Up to the next quote, backslash or control character: text kept as it is.
    fn skip_plain(&mut self) -> &'a str {
        let start = self.pos;
        self.pos += plain_len(&self.bytes[start..]);
        let text: &'a str = self.text;
        &text[start..self.pos]
    }

    fn string(&mut self) -> Result<String, String> {
        self.pos += 1;
        let plain = self.skip_plain();
        if self.eat(b'"') {
            return Ok(plain.to_owned());
        }
        let mut out = String::with_capacity(plain.len() + 16);
        out.push_str(plain);
        loop {
            let Some(byte) = self.peek() else {
                return self.error("unterminated string");
            };
            match byte {
                b'"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.pos += 1;
                    let Some(escape) = self.peek() else {
                        return self.error("bad escape");
                    };
                    self.pos += 1;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => out.push(self.unicode_escape()?),
                        _ => return self.error("bad escape"),
                    }
                }
                _ => return self.error("control character in string"),
            }
            out.push_str(self.skip_plain());
        }
    }
}
