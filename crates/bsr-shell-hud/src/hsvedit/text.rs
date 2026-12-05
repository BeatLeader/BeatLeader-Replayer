use std::str::FromStr;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{is_js_whitespace, js_number, js_parse_int, js_round};

use super::styles::Style;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Text(String),
    Token(String),
    Tag(String),
}

impl Item {
    pub fn kind(&self) -> &'static str {
        match self {
            Item::Text(_) => "text",
            Item::Token(_) => "tok",
            Item::Tag(_) => "tag",
        }
    }

    pub fn value(&self) -> &str {
        match self {
            Item::Text(value) | Item::Token(value) | Item::Tag(value) => value,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenSet {
    Format,
    TimeDependence,
    Plain,
}

impl TokenSet {
    pub fn as_str(self) -> &'static str {
        match self {
            TokenSet::Format => "format",
            TokenSet::TimeDependence => "td",
            TokenSet::Plain => "plain",
        }
    }

    pub fn letters(self) -> Vec<&'static str> {
        match self {
            TokenSet::Format => TOKENS.iter().map(|token| token.letter).collect(),
            TokenSet::TimeDependence => vec!["t", "n", "%"],
            TokenSet::Plain => Vec::new(),
        }
    }
}

impl FromStr for TokenSet {
    type Err = ();

    fn from_str(name: &str) -> Result<TokenSet, ()> {
        Ok(match name {
            "format" => TokenSet::Format,
            "td" => TokenSet::TimeDependence,
            "plain" => TokenSet::Plain,
            _ => return Err(()),
        })
    }
}

pub fn token_set_for(json: &Json) -> TokenSet {
    let mode = json
        .get("displayMode")
        .filter(|mode| mode.truthy())
        .map_or_else(String::new, Json::to_js_string);
    if mode.to_lowercase() == "format" {
        TokenSet::Format
    } else {
        TokenSet::Plain
    }
}

pub struct TokenInfo {
    pub letter: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
}

pub const TOKENS: [TokenInfo; 13] = [
    TokenInfo {
        letter: "s",
        label: "total score",
        hint: "The cut score (up to 115; 85 for chain heads, 20 for chain links)",
    },
    TokenInfo {
        letter: "b",
        label: "before-cut points",
        hint: "Points for the swing before the cut (0-70)",
    },
    TokenInfo {
        letter: "c",
        label: "center points",
        hint: "Points for cutting near the center (0-15)",
    },
    TokenInfo {
        letter: "a",
        label: "after-cut points",
        hint: "Points for the swing after the cut (0-30)",
    },
    TokenInfo {
        letter: "p",
        label: "score %",
        hint: "The cut score as a percent of the maximum",
    },
    TokenInfo {
        letter: "t",
        label: "time dependency",
        hint:
            "How much the cut depended on its timing (0 = not at all), scaled as set under Timing",
    },
    TokenInfo {
        letter: "B",
        label: "before-cut judgment",
        hint: "The text of the before-cut region the swing's points fall in",
    },
    TokenInfo {
        letter: "C",
        label: "center judgment",
        hint: "The text of the center region the points fall in",
    },
    TokenInfo {
        letter: "A",
        label: "after-cut judgment",
        hint: "The text of the after-cut region the points fall in",
    },
    TokenInfo {
        letter: "T",
        label: "time dependency judgment",
        hint: "The text of the time dependency region the cut falls in",
    },
    TokenInfo {
        letter: "d",
        label: "direction arrow",
        hint: "An arrow from the cut line toward the note's center",
    },
    TokenInfo {
        letter: "n",
        label: "line break",
        hint: "Starts a new line",
    },
    TokenInfo {
        letter: "%",
        label: "% sign",
        hint: "A percent sign",
    },
];

pub fn token(letter: &str) -> Option<&'static TokenInfo> {
    TOKENS.iter().find(|token| token.letter == letter)
}

const MAX_TAG_UNITS: usize = 128;

pub fn parse(text: &str, tokens: TokenSet) -> Vec<Item> {
    let mut items = Vec::new();
    let takes_tokens = tokens != TokenSet::Plain;
    let mut text_run = String::new();
    let chars: Vec<char> = text.chars().collect();
    // The page measures the tag length in UTF-16 units.
    let utf16_length =
        |from: usize, to: usize| chars[from..to].iter().map(|c| c.len_utf16()).sum::<usize>();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if takes_tokens && c == '%' {
            if !text_run.is_empty() {
                items.push(Item::Text(std::mem::take(&mut text_run)));
            }
            items.push(Item::Token(
                chars.get(i + 1).map_or_else(String::new, char::to_string),
            ));
            i += 2;
            continue;
        }
        if c == '<' {
            let end = chars[i + 1..]
                .iter()
                .position(|&c| c == '>')
                .map(|at| i + 1 + at);
            let next = chars[i + 1..]
                .iter()
                .position(|&c| c == '<')
                .map(|at| i + 1 + at);
            if let Some(end) = end {
                if next.is_none_or(|next| next > end) && utf16_length(i, end) <= MAX_TAG_UNITS {
                    if !text_run.is_empty() {
                        items.push(Item::Text(std::mem::take(&mut text_run)));
                    }
                    items.push(Item::Tag(chars[i..=end].iter().collect()));
                    i = end + 1;
                    continue;
                }
            }
        }
        text_run.push(c);
        i += 1;
    }
    if !text_run.is_empty() {
        items.push(Item::Text(text_run));
    }
    items
}

pub fn serialize(items: &[Item], tokens: TokenSet) -> String {
    let takes_tokens = tokens != TokenSet::Plain;
    items
        .iter()
        .map(|item| match item {
            Item::Token(letter) => format!("%{letter}"),
            Item::Tag(tag) => tag.clone(),
            Item::Text(text) if takes_tokens => text.replace('%', "%%"),
            Item::Text(text) => text.clone(),
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct TagInfo {
    pub name: String,
    pub value: Option<String>,
    pub close: bool,
}

/// /^\/?([a-zA-Z-]+)\s*(?:=\s*"?([^">\s]*)"?)?/ over the tag's text.
pub fn tag_info(raw: &str) -> TagInfo {
    let chars: Vec<char> = raw.chars().collect();
    let body: String = if chars.len() >= 2 {
        chars[1..chars.len() - 1].iter().collect()
    } else {
        String::new()
    };
    if body.starts_with('#') {
        return TagInfo {
            name: "color".into(),
            value: Some(body),
            close: false,
        };
    }
    let close = body.starts_with('/');
    let body: Vec<char> = body.chars().collect();
    let skip_space = |i: &mut usize| {
        while *i < body.len() && is_js_whitespace(body[*i]) {
            *i += 1;
        }
    };
    let mut i = usize::from(close);
    let name_start = i;
    while i < body.len() && (body[i].is_ascii_alphabetic() || body[i] == '-') {
        i += 1;
    }
    if i == name_start {
        let name = body.iter().collect::<String>().to_lowercase();
        return TagInfo {
            name,
            value: None,
            close,
        };
    }
    let name = body[name_start..i]
        .iter()
        .collect::<String>()
        .to_ascii_lowercase();
    skip_space(&mut i);
    let mut value = None;
    if i < body.len() && body[i] == '=' {
        i += 1;
        skip_space(&mut i);
        if i < body.len() && body[i] == '"' {
            i += 1;
        }
        let value_start = i;
        while i < body.len() && !matches!(body[i], '"' | '>') && !is_js_whitespace(body[i]) {
            i += 1;
        }
        value = Some(body[value_start..i].iter().collect());
    }
    TagInfo { name, value, close }
}

const TAG_LABELS: [(&str, &str); 23] = [
    ("b", "Bold"),
    ("i", "Italic"),
    ("u", "Underline"),
    ("s", "Strikethrough"),
    ("size", "Size"),
    ("color", "Color"),
    ("alpha", "Transparency"),
    ("mark", "Highlight"),
    ("sup", "Superscript"),
    ("sub", "Subscript"),
    ("voffset", "Raised"),
    ("cspace", "Letter spacing"),
    ("line-height", "Line height"),
    ("lowercase", "Lowercase"),
    ("uppercase", "Uppercase"),
    ("allcaps", "Capitals"),
    ("smallcaps", "Small capitals"),
    ("mspace", "Monospace"),
    ("width", "Width"),
    ("align", "Alignment"),
    ("rotate", "Rotate"),
    ("scale", "Stretch"),
    ("br", "Line break"),
];

pub fn label(item: &Item) -> String {
    match item {
        Item::Token(letter) => {
            token(letter).map_or_else(|| format!("%{letter}"), |token| token.label.to_owned())
        }
        Item::Text(text) => text.replace('\n', "↵"),
        Item::Tag(tag) => {
            let info = tag_info(tag);
            let name = TAG_LABELS
                .iter()
                .find(|(tag_name, _)| *tag_name == info.name)
                .map_or_else(
                    || format!("<{}>", info.name),
                    |(_, label)| (*label).to_owned(),
                );
            let value = info.value.as_deref().filter(|value| !value.is_empty());
            if info.close {
                return format!("end {}", name.to_lowercase());
            }
            match (value, info.name.parse()) {
                (Some(value), Ok(Style::Alpha)) => {
                    let digits: String = value.chars().skip(1).collect();
                    let transparency = js_round((1.0 - js_parse_int(&digits, 16) / 255.0) * 100.0);
                    format!("{name} {}%", js_number(transparency))
                }
                (Some(value), Ok(Style::Size)) => format!("{name} {value}"),
                _ => name,
            }
        }
    }
}

pub fn partner(items: &[Item], i: usize) -> Option<usize> {
    let Item::Tag(tag) = &items[i] else {
        return None;
    };
    let info = tag_info(tag);
    let same_name = |item: &Item| match item {
        Item::Tag(other) => Some(tag_info(other)).filter(|other| other.name == info.name),
        _ => None,
    };
    let mut depth = 0;
    if info.close {
        for k in (0..i).rev() {
            let Some(other) = same_name(&items[k]) else {
                continue;
            };
            if other.close {
                depth += 1;
            } else if depth == 0 {
                return Some(k);
            } else {
                depth -= 1;
            }
        }
        return None;
    }
    for (k, item) in items.iter().enumerate().skip(i + 1) {
        let Some(other) = same_name(item) else {
            continue;
        };
        if !other.close {
            depth += 1;
        } else if depth == 0 {
            return Some(k);
        } else {
            depth -= 1;
        }
    }
    None
}
