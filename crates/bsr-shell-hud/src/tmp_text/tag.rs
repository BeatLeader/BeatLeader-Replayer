use std::str::FromStr;

use bsr_shell_core::number::is_js_whitespace;

const SPACE: u16 = b' ' as u16;
const EQUALS: u16 = b'=' as u16;
const QUOTE: u16 = b'"' as u16;
const HASH: u16 = b'#' as u16;
const PLUS: u16 = b'+' as u16;
const MINUS: u16 = b'-' as u16;
const DOT: u16 = b'.' as u16;
const COMMA: u16 = b',' as u16;
const LESS_THAN: u32 = b'<' as u32;
const GREATER_THAN: u32 = b'>' as u32;
const MAX_TAG_LENGTH: usize = 128;

/// TMP_Text.HexToInt of one UTF-16 unit (not a hex digit: 15).
pub(super) fn hex_digit(unit: u16) -> f64 {
    char::from_u32(u32::from(unit))
        .and_then(|c| c.to_digit(16))
        .map_or(15.0, f64::from)
}

/// TMP_Text.HexCharsToColor: [r, g, b, a] 0..255.
pub(super) fn hex_color(value: &[u16]) -> Option<[f64; 4]> {
    let digits = value.get(1..).unwrap_or(&[]);
    match digits.len() {
        3 | 4 => {
            let c: Vec<f64> = digits
                .iter()
                .map(|&d| hex_digit(d) * 16.0 + hex_digit(d))
                .collect();
            Some([
                c[0],
                c[1],
                c[2],
                if digits.len() == 3 { 255.0 } else { c[3] },
            ])
        }
        6 | 8 => {
            let c: Vec<f64> = digits
                .chunks(2)
                .map(|pair| hex_digit(pair[0]) * 16.0 + hex_digit(pair[1]))
                .collect();
            Some([
                c[0],
                c[1],
                c[2],
                if digits.len() == 6 { 255.0 } else { c[3] },
            ])
        }
        _ => None,
    }
}

/// TMP_Text.ConvertToFloat: other characters skipped; 32767+ fails.
pub(super) fn to_float(value: Option<&[u16]>) -> Option<f64> {
    let value = value.filter(|value| !value.is_empty())?;
    let (sign, digits) = match value[0] {
        PLUS => (1.0, &value[1..]),
        MINUS => (-1.0, &value[1..]),
        _ => (1.0, value),
    };
    let mut number = 0.0;
    let mut fraction = 0.0;
    let mut whole = true;
    for &c in digits {
        if c == DOT {
            whole = false;
            fraction = 0.1;
            continue;
        }
        if c == COMMA {
            break;
        }
        if !(48..=57).contains(&c) {
            continue;
        }
        let digit = f64::from(c - 48);
        if whole {
            number = number * 10.0 + digit * sign;
        } else {
            number += digit * fraction * sign;
            fraction *= 0.1;
        }
    }
    (number <= 32767.0).then_some(number)
}

pub(super) fn lowercase(units: &[u16]) -> String {
    String::from_utf16_lossy(units).to_lowercase()
}

/// String.prototype.trim of UTF-16 units.
pub(super) fn trim_utf16(units: &[u16]) -> &[u16] {
    let is_space = |c: u16| char::from_u32(u32::from(c)).is_some_and(is_js_whitespace);
    let start = units
        .iter()
        .position(|&c| !is_space(c))
        .unwrap_or(units.len());
    let end = units
        .iter()
        .rposition(|&c| !is_space(c))
        .map_or(start, |last| last + 1);
    &units[start..end.max(start)]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ValueType {
    Number,
    Color,
    String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unit {
    Pixels,
    FontUnits,
    Percent,
}

#[derive(Clone, Debug)]
pub(super) struct Attribute {
    pub name: String,
    pub value: Option<Vec<u16>>,
    pub value_type: Option<ValueType>,
    pub unit: Unit,
}

pub(super) struct Tag {
    pub attributes: Vec<Attribute>,
    pub end: usize,
}

fn next_space(body: &[u16], from: usize) -> usize {
    body[from..]
        .iter()
        .position(|&c| c == SPACE)
        .map_or(body.len(), |at| from + at)
}

fn read_value(body: &[u16], start: usize) -> (Vec<u16>, ValueType, Unit, usize) {
    match body.get(start).copied() {
        Some(QUOTE) => {
            let close = body[start + 1..]
                .iter()
                .position(|&c| c == QUOTE)
                .map(|at| start + 1 + at);
            let value = body[start + 1..close.unwrap_or(body.len())].to_vec();
            let next = close.map_or(body.len(), |close| close + 1);
            (value, ValueType::String, Unit::Pixels, next)
        }
        Some(HASH) => {
            let end = next_space(body, start);
            (
                body[start..end].to_vec(),
                ValueType::Color,
                Unit::Pixels,
                end,
            )
        }
        Some(c) if (48..=57).contains(&c) || c == PLUS || c == MINUS || c == DOT => {
            let number_end = body[start..]
                .iter()
                .position(|&c| b"pe% ".iter().any(|&stop| c == u16::from(stop)))
                .map_or(body.len(), |at| start + at);
            let unit = match body.get(number_end).copied() {
                Some(c) if c == u16::from(b'e') => Unit::FontUnits,
                Some(c) if c == u16::from(b'%') => Unit::Percent,
                _ => Unit::Pixels,
            };
            let value = body[start..number_end].to_vec();
            (value, ValueType::Number, unit, next_space(body, number_end))
        }
        _ => {
            let end = next_space(body, start);
            (
                body[start..end].to_vec(),
                ValueType::String,
                Unit::Pixels,
                end,
            )
        }
    }
}

fn read_attribute(body: &[u16], start: usize) -> (Attribute, usize) {
    let name_end = body[start..]
        .iter()
        .position(|&c| c == EQUALS || c == SPACE)
        .map_or(body.len(), |at| start + at);
    let mut attribute = Attribute {
        name: lowercase(&body[start..name_end]),
        value: None,
        value_type: None,
        unit: Unit::Pixels,
    };
    if body.get(name_end) != Some(&EQUALS) {
        return (attribute, name_end);
    }
    let (value, value_type, unit, end) = read_value(body, name_end + 1);
    attribute.value = Some(value);
    attribute.value_type = Some(value_type);
    attribute.unit = unit;
    (attribute, end)
}

/// TMP's ValidateHtmlTag tokenizer; `start` is after the '<'.
pub(super) fn parse_tag(code_points: &[u32], start: usize) -> Option<Tag> {
    let length = code_points[start..]
        .iter()
        .take(MAX_TAG_LENGTH)
        .position(|&c| c == LESS_THAN || c == GREATER_THAN)?;
    let end = start + length;
    if code_points[end] == LESS_THAN {
        return None;
    }
    // TMP copies each code point into its tag buffer as a (char).
    let body: Vec<u16> = code_points[start..end].iter().map(|&c| c as u16).collect();
    let (first, mut at) = read_attribute(&body, 0);
    let first_has_value = first.value.is_some();
    let mut attributes = vec![first];
    while at < body.len() {
        while body.get(at) == Some(&SPACE) {
            at += 1;
        }
        if at >= body.len() {
            break;
        }
        let (attribute, next) = read_attribute(&body, at);
        at = next;
        let has_value = attribute.value.is_some();
        attributes.push(attribute);
        if !has_value && attributes.len() == 2 && !first_has_value {
            return None;
        }
    }
    Some(Tag { attributes, end })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TagKind {
    Bold,
    Italic,
    Strikethrough,
    Underline,
    Mark,
    Subscript,
    Superscript,
    FontWeight,
    Position,
    VerticalOffset,
    Size,
    Space,
    Alpha,
    Align,
    Width,
    Color,
    CharacterSpacing,
    Monospace,
    Indent,
    LineIndent,
    Lowercase,
    Uppercase,
    SmallCaps,
    LineHeight,
    NoParse,
    Scale,
    Rotate,
    Margin,
    MarginSide,
    Page,
    NoBreak,
    Anchor,
    Link,
    Action,
    LineBreak,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TagName {
    pub kind: TagKind,
    pub closing: bool,
}

impl TagName {
    pub const LINE_BREAK: TagName = TagName {
        kind: TagKind::LineBreak,
        closing: false,
    };
    pub const END_NO_PARSE: TagName = TagName {
        kind: TagKind::NoParse,
        closing: true,
    };
}

impl FromStr for TagName {
    type Err = ();

    fn from_str(name: &str) -> Result<TagName, ()> {
        let (closing, name) = match name.strip_prefix('/') {
            Some(name) => (true, name),
            None => (false, name),
        };
        let kind = match name {
            "b" => TagKind::Bold,
            "i" => TagKind::Italic,
            "s" => TagKind::Strikethrough,
            "u" => TagKind::Underline,
            "mark" => TagKind::Mark,
            "sub" => TagKind::Subscript,
            "sup" => TagKind::Superscript,
            "font-weight" => TagKind::FontWeight,
            "pos" => TagKind::Position,
            "voffset" => TagKind::VerticalOffset,
            "size" => TagKind::Size,
            "space" => TagKind::Space,
            "alpha" => TagKind::Alpha,
            "align" => TagKind::Align,
            "width" => TagKind::Width,
            "color" => TagKind::Color,
            "cspace" => TagKind::CharacterSpacing,
            "mspace" => TagKind::Monospace,
            "indent" => TagKind::Indent,
            "line-indent" => TagKind::LineIndent,
            "lowercase" => TagKind::Lowercase,
            "uppercase" | "allcaps" => TagKind::Uppercase,
            "smallcaps" => TagKind::SmallCaps,
            "line-height" => TagKind::LineHeight,
            "noparse" => TagKind::NoParse,
            "scale" => TagKind::Scale,
            "rotate" => TagKind::Rotate,
            "margin" => TagKind::Margin,
            "margin-left" | "margin-right" => TagKind::MarginSide,
            "page" => TagKind::Page,
            "nobr" => TagKind::NoBreak,
            "a" => TagKind::Anchor,
            "link" => TagKind::Link,
            "action" => TagKind::Action,
            "br" => TagKind::LineBreak,
            _ => return Err(()),
        };
        Ok(TagName { kind, closing })
    }
}

impl Tag {
    pub(super) fn name(&self) -> Option<TagName> {
        self.attributes[0].name.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::trim_utf16;

    #[test]
    fn trims_as_string_trim() {
        // String.prototype.trim in node; a lone surrogate stays.
        for (text, want) in [
            ("\u{85} 1 \u{85}", "\u{85} 1 \u{85}"),
            ("\u{feff}1\u{feff}", "1"),
            ("\u{180e}1", "\u{180e}1"),
            ("\u{2028}\u{2029}1\u{3000}", "1"),
        ] {
            let units: Vec<u16> = text.encode_utf16().collect();
            let want: Vec<u16> = want.encode_utf16().collect();
            assert_eq!(trim_utf16(&units), want, "{text:?}");
        }
        assert_eq!(trim_utf16(&[0xd83d, 0x31, 0x20]), [0xd83d, 0x31]);
    }
}
