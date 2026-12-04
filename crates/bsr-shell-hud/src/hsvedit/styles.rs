use std::str::FromStr;

use bsr_shell_core::number::{js_number, js_parse_int};

use super::text::{parse, partner, serialize, tag_info, Item, TokenSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Bold,
    Italic,
    Underline,
    Strikethrough,
    Size,
    Color,
    Alpha,
    Mark,
    Superscript,
    Subscript,
    Uppercase,
    Lowercase,
}

impl Style {
    pub fn tag_name(self) -> &'static str {
        match self {
            Style::Bold => "b",
            Style::Italic => "i",
            Style::Underline => "u",
            Style::Strikethrough => "s",
            Style::Size => "size",
            Style::Color => "color",
            Style::Alpha => "alpha",
            Style::Mark => "mark",
            Style::Superscript => "sup",
            Style::Subscript => "sub",
            Style::Uppercase => "uppercase",
            Style::Lowercase => "lowercase",
        }
    }

    fn tags(self, value: &StyleValue) -> (String, String) {
        let value = value.text();
        match self {
            Style::Size => (format!("<size={value}%>"), "</size>".into()),
            Style::Color => (format!("<color={value}>"), "</color>".into()),
            Style::Alpha => (format!("<alpha=#{value}>"), ALPHA_RESET.into()),
            _ => {
                let name = self.tag_name();
                (format!("<{name}>"), format!("</{name}>"))
            }
        }
    }
}

impl FromStr for Style {
    type Err = ();

    fn from_str(name: &str) -> Result<Style, ()> {
        Ok(match name {
            "b" => Style::Bold,
            "i" => Style::Italic,
            "u" => Style::Underline,
            "s" => Style::Strikethrough,
            "size" => Style::Size,
            "color" => Style::Color,
            "alpha" => Style::Alpha,
            "mark" => Style::Mark,
            "sup" => Style::Superscript,
            "sub" => Style::Subscript,
            "uppercase" => Style::Uppercase,
            "lowercase" => Style::Lowercase,
            _ => return Err(()),
        })
    }
}

/// `<alpha>` has no closing tag.
const ALPHA_RESET: &str = "<alpha=#FF>";

#[derive(Clone, Debug, PartialEq)]
pub enum StyleValue {
    None,
    On,
    Num(f64),
    Str(String),
}

impl StyleValue {
    /// JS String(value).
    fn text(&self) -> String {
        match self {
            StyleValue::None => "null".into(),
            StyleValue::On => "true".into(),
            StyleValue::Num(n) => js_number(*n),
            StyleValue::Str(text) => text.clone(),
        }
    }
}

pub fn wrapped_by(items: &[Item], from: usize, to: usize, style: Style) -> bool {
    if from == 0 || to + 1 >= items.len() {
        return false;
    }
    let (Item::Tag(open), Item::Tag(close)) = (&items[from - 1], &items[to + 1]) else {
        return false;
    };
    let open = tag_info(open);
    if style == Style::Alpha {
        return open.name == Style::Alpha.tag_name() && close == ALPHA_RESET;
    }
    open.name == style.tag_name() && !open.close && partner(items, from - 1) == Some(to + 1)
}

pub fn apply_style(
    items: &[Item],
    from: usize,
    to: usize,
    style: Style,
    value: &StyleValue,
) -> Vec<Item> {
    let mut out = items.to_vec();
    if wrapped_by(&out, from, to, style) {
        if *value == StyleValue::None {
            out.remove(to + 1);
            out.remove(from - 1);
            return out;
        }
        let (open, close) = style.tags(value);
        out[from - 1] = Item::Tag(open);
        out[to + 1] = Item::Tag(close);
        return out;
    }
    if *value == StyleValue::None {
        return out;
    }
    let (open, close) = style.tags(value);
    out.insert((to + 1).min(out.len()), Item::Tag(close));
    out.insert(from.min(out.len()), Item::Tag(open));
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum StyleState {
    On,
    Value(String),
    Unset,
}

/// Ordered as the page's object keys.
pub fn styles_at(items: &[Item], i: usize) -> Vec<(String, StyleState)> {
    let mut styles: Vec<(String, StyleState)> = Vec::new();
    let put = |styles: &mut Vec<(String, StyleState)>, name: &str, state: StyleState| match styles
        .iter_mut()
        .find(|(key, _)| key == name)
    {
        Some(entry) => entry.1 = state,
        None => styles.push((name.to_owned(), state)),
    };
    for item in items.iter().take(i) {
        let Item::Tag(tag) = item else {
            continue;
        };
        let info = tag_info(tag);
        if info.name == Style::Alpha.tag_name() {
            let kept = info
                .value
                .filter(|value| !value.is_empty() && value.to_uppercase() != "#FF");
            put(
                &mut styles,
                &info.name,
                kept.map_or(StyleState::Unset, StyleState::Value),
            );
        } else if info.close {
            styles.retain(|(name, _)| *name != info.name);
        } else {
            put(
                &mut styles,
                &info.name,
                info.value.map_or(StyleState::On, StyleState::Value),
            );
        }
    }
    styles
}

pub fn size_at(items: &[Item], i: usize) -> Option<String> {
    let (_, state) = styles_at(items, i)
        .into_iter()
        .find(|(name, _)| name == Style::Size.tag_name())?;
    match state {
        StyleState::Value(size) => Some(size),
        StyleState::On => Some("true".into()),
        StyleState::Unset => None,
    }
}

pub fn remove_item(items: &[Item], i: usize) -> Vec<Item> {
    let mut out = items.to_vec();
    if matches!(out[i], Item::Tag(_)) {
        if let Some(other) = partner(&out, i) {
            out.remove(i.max(other));
            out.remove(i.min(other));
            return out;
        }
    }
    out.remove(i);
    out
}

pub fn insert_item(items: &[Item], at: usize, item: Item) -> Vec<Item> {
    let mut out = items.to_vec();
    out.insert(at.min(out.len()), item);
    out
}

fn starts_with_alpha(items: &[Item]) -> bool {
    matches!(items.first(), Some(Item::Tag(tag)) if tag_info(tag).name == Style::Alpha.tag_name())
}

pub fn opacity_of(text: &str) -> f64 {
    let items = parse(text, TokenSet::Format);
    if !starts_with_alpha(&items) {
        return 255.0;
    }
    let value = tag_info(items[0].value())
        .value
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "#FF".into());
    let digits: String = value.chars().skip(1).take(2).collect();
    let opacity = js_parse_int(&digits, 16);
    if opacity.is_nan() || opacity == 0.0 {
        0.0
    } else {
        opacity
    }
}

pub fn with_opacity(text: &str, opacity: u32) -> String {
    let mut items = parse(text, TokenSet::Format);
    if opacity >= 255 {
        if starts_with_alpha(&items) {
            items.remove(0);
        }
    } else {
        let tag = Item::Tag(format!("<alpha=#{opacity:02X}>"));
        if starts_with_alpha(&items) {
            items[0] = tag;
        } else {
            items.insert(0, tag);
        }
    }
    serialize(&items, TokenSet::Format)
}
