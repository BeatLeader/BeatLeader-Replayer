use super::{plain_len, Json};
use crate::number::js_number;

const PRETTY_INDENT: usize = 2;
const SAFE_INTEGER_LIMIT: f64 = 9_007_199_254_740_992.0;

impl Json {
    pub fn stringify(&self) -> String {
        let mut out = String::new();
        write_value(&mut out, self, None, 0);
        out
    }

    pub fn stringify_pretty(&self) -> String {
        let mut out = String::new();
        write_value(&mut out, self, Some(PRETTY_INDENT), 0);
        out
    }
}

fn write_string(out: &mut String, text: &str) {
    const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
    out.reserve(text.len() + 2);
    out.push('"');
    let mut rest = text;
    loop {
        let plain = plain_len(rest.as_bytes());
        out.push_str(&rest[..plain]);
        let Some(&byte) = rest.as_bytes().get(plain) else {
            break;
        };
        rest = &rest[plain + 1..];
        match byte {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            0x08 => out.push_str("\\b"),
            0x0c => out.push_str("\\f"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            _ => {
                out.push_str("\\u00");
                out.push(char::from(HEX_DIGITS[usize::from(byte >> 4)]));
                out.push(char::from(HEX_DIGITS[usize::from(byte & 0xf)]));
            }
        }
    }
    out.push('"');
}

fn write_number(out: &mut String, n: f64) {
    // Number.prototype.toString writes an integer below 2^53 as its digits (-0 as 0).
    if n.fract() == 0.0 && n.abs() < SAFE_INTEGER_LIMIT {
        let mut digits = [0u8; 16];
        let mut start = digits.len();
        let mut rest = n.abs() as u64;
        loop {
            start -= 1;
            digits[start] = b'0' + (rest % 10) as u8;
            rest /= 10;
            if rest == 0 {
                break;
            }
        }
        if n < 0.0 {
            out.push('-');
        }
        out.extend(digits[start..].iter().map(|&digit| char::from(digit)));
    } else {
        out.push_str(&js_number(n));
    }
}

fn write_line_break(out: &mut String, indent: Option<usize>, depth: usize) {
    const SPACES: &str = "                                ";
    if let Some(width) = indent {
        out.push('\n');
        let mut remaining = width * depth;
        while remaining > 0 {
            let run = remaining.min(SPACES.len());
            out.push_str(&SPACES[..run]);
            remaining -= run;
        }
    }
}

fn write_list<T>(
    out: &mut String,
    items: &[T],
    (open, close): (char, char),
    indent: Option<usize>,
    depth: usize,
    write_item: impl Fn(&mut String, &T),
) {
    out.push(open);
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        write_line_break(out, indent, depth + 1);
        write_item(out, item);
    }
    write_line_break(out, indent, depth);
    out.push(close);
}

fn write_value(out: &mut String, value: &Json, indent: Option<usize>, depth: usize) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(true) => out.push_str("true"),
        Json::Bool(false) => out.push_str("false"),
        // JSON.stringify writes non-finite numbers as null.
        Json::Num(n) if n.is_finite() => write_number(out, *n),
        Json::Num(_) => out.push_str("null"),
        Json::Str(text) => write_string(out, text),
        Json::Arr(items) if items.is_empty() => out.push_str("[]"),
        Json::Arr(items) => write_list(out, items, ('[', ']'), indent, depth, |out, item| {
            write_value(out, item, indent, depth + 1)
        }),
        Json::Obj(entries) if entries.is_empty() => out.push_str("{}"),
        Json::Obj(entries) => write_list(
            out,
            entries,
            ('{', '}'),
            indent,
            depth,
            |out, (key, item)| {
                write_string(out, key);
                out.push(':');
                if indent.is_some() {
                    out.push(' ');
                }
                write_value(out, item, indent, depth + 1);
            },
        ),
    }
}
