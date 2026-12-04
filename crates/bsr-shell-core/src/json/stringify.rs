use std::fmt::Write as _;

use super::Json;
use crate::number::js_number;

const PRETTY_INDENT: usize = 2;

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
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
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

fn write_line_break(out: &mut String, indent: Option<usize>, depth: usize) {
    if let Some(width) = indent {
        out.push('\n');
        out.extend(std::iter::repeat_n(' ', width * depth));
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
        Json::Num(n) if n.is_finite() => out.push_str(&js_number(*n)),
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
