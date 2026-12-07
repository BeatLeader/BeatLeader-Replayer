//! A message's text in parts: the server's mention and emote ranges (UTF-16 offsets), v2's @names, http(s) links.

use std::collections::HashMap;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::is_js_whitespace;

use super::{ChatMessage, Emote};

const MENTION_NAME_UNITS: usize = 40;
const MENTION_TRAIL: &[char] = &['.', ',', '!', '?', ':', ';', ')', ']', '}', '\'', '"'];
const LINK_STOP: &[char] = &['<', '>', '"', '\''];
const LINK_END_PUNCTUATION: &[char] = &['.', ',', ';', ':', '!', '?', ')', ']', '}'];

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text(String),
    Mention {
        user_id: Option<String>,
        name: String,
        me: bool,
    },
    Emote(Emote),
}

#[derive(Clone, Debug, PartialEq)]
pub enum LinkPart {
    Text(String),
    Link(String),
}

/// A channel emote wins over a global one of the same code (PROTOCOL 2.7).
#[derive(Clone, Debug, Default)]
pub struct EmoteIndex {
    by_code: HashMap<String, Emote>,
    by_id: HashMap<String, Emote>,
}

impl EmoteIndex {
    pub fn new<'a>(global: &'a [Emote], channel: &'a [Emote]) -> EmoteIndex {
        let mut index = EmoteIndex::default();
        for emote in global.iter().chain(channel) {
            index.by_code.insert(emote.code.clone(), emote.clone());
            index.by_id.insert(emote.id.to_js_string(), emote.clone());
        }
        index
    }

    pub fn by_code(&self, code: &str) -> Option<&Emote> {
        self.by_code.get(code)
    }

    pub fn by_id(&self, id: &Json) -> Option<&Emote> {
        self.by_id.get(&id.to_js_string())
    }

    fn find(&self, id: &Json, code: Option<&str>) -> Option<&Emote> {
        self.by_id
            .get(&id.to_js_string())
            .or_else(|| code.and_then(|c| self.by_code.get(c)))
    }
}

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn slice(units: &[u16], from: usize, to: usize) -> String {
    String::from_utf16_lossy(&units[from.min(units.len())..to.min(units.len())])
}

fn unit_is_space(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(is_js_whitespace)
}

/// v2's @name reading: @ and the name's characters up to a space; trailing punctuation stays text. `me`: the viewer's
/// name.
pub fn text_parts(text: &str, me: Option<&str>) -> Vec<Part> {
    let units = utf16(text);
    let mine: Option<String> = me.map(|m| {
        m.to_lowercase()
            .chars()
            .filter(|c| !is_js_whitespace(*c))
            .collect()
    });
    let mut parts = Vec::new();
    let mut at = 0;
    let mut i = 0;
    while i < units.len() {
        if units[i] != u16::from(b'@') {
            i += 1;
            continue;
        }
        let run = units[i + 1..]
            .iter()
            .take(MENTION_NAME_UNITS)
            .take_while(|u| **u != u16::from(b'@') && !unit_is_space(**u))
            .count();
        if run == 0 {
            i += 1;
            continue;
        }
        let matched = slice(&units, i + 1, i + 1 + run);
        let name = matched.trim_end_matches(MENTION_TRAIL);
        let next = i + 1 + run;
        if !name.is_empty() {
            if i > at {
                parts.push(Part::Text(slice(&units, at, i)));
            }
            let me = mine.as_deref().is_some_and(|m| name.to_lowercase() == m);
            parts.push(Part::Mention {
                user_id: None,
                name: name.to_owned(),
                me,
            });
            at = i + 1 + name.encode_utf16().count();
        }
        i = next;
    }
    if at < units.len() {
        parts.push(Part::Text(slice(&units, at, units.len())));
    }
    parts
}

pub fn mentions_name(text: &str, me: Option<&str>) -> bool {
    text_parts(text, me)
        .iter()
        .any(|p| matches!(p, Part::Mention { me: true, .. }))
}

/// The viewer as the parts read it: their id and name.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reader<'a> {
    pub you_id: Option<&'a str>,
    pub you_name: Option<&'a str>,
    pub emotes: Option<&'a EmoteIndex>,
}

/// Mentions, emotes and text from the server's ranges (PROTOCOL 2.1: UTF-16 offsets, end exclusive). Ranges that
/// overlap a taken one, fall outside the text or name an unknown emote stay text. A message without `mentions` (a v2
/// server) gets v2's @name reading.
pub fn message_parts(message: &ChatMessage, reader: Reader) -> Vec<Part> {
    let Some(mentions) = &message.mentions else {
        return text_parts(&message.text, reader.you_name);
    };
    enum Range<'a> {
        Mention(Option<&'a str>),
        Emote(&'a Emote),
    }
    let mut ranges: Vec<(f64, f64, Range)> = mentions
        .iter()
        .map(|range| {
            (
                range.start,
                range.end,
                Range::Mention(range.user_id.as_deref()),
            )
        })
        .collect();
    for range in &message.emotes {
        if let Some(emote) = reader
            .emotes
            .and_then(|i| i.find(&range.id, range.code.as_deref()))
        {
            ranges.push((range.start, range.end, Range::Emote(emote)));
        }
    }
    ranges.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let units = utf16(&message.text);
    let length = units.len() as f64;
    let mut parts = Vec::new();
    let mut at = 0.0;
    for (start, end, range) in ranges {
        let whole = start.fract() == 0.0 && end.fract() == 0.0;
        if !whole || start < at || end <= start || end > length {
            continue;
        }
        if start > at {
            parts.push(Part::Text(slice(&units, at as usize, start as usize)));
        }
        parts.push(match range {
            Range::Mention(user_id) => Part::Mention {
                user_id: user_id.map(str::to_owned),
                name: slice(&units, start as usize + 1, end as usize),
                me: reader.you_id.is_some_and(|y| user_id == Some(y)),
            },
            Range::Emote(emote) => Part::Emote(emote.clone()),
        });
        at = end;
    }
    if at < length {
        parts.push(Part::Text(slice(&units, at as usize, units.len())));
    }
    parts
}

fn is_link_char(c: char) -> bool {
    !is_js_whitespace(c) && !LINK_STOP.contains(&c)
}

/// The link starting at `at` (after the scheme's `//`), if one: its length in bytes.
fn link_at(text: &str, at: usize) -> Option<usize> {
    let rest = &text[at..];
    let scheme = ["https://", "http://"]
        .iter()
        .find(|s| rest.starts_with(*s))?
        .len();
    let run: Vec<(usize, char)> = rest[scheme..]
        .char_indices()
        .take_while(|(_, c)| is_link_char(*c))
        .collect();
    let last = (1..run.len())
        .rev()
        .find(|k| !LINK_END_PUNCTUATION.contains(&run[*k].1))?;
    let (offset, c) = run[last];
    Some(scheme + offset + c.len_utf8())
}

/// http(s) URLs as links, the rest text.
pub fn link_parts(text: &str) -> Vec<LinkPart> {
    let mut parts = Vec::new();
    let mut at = 0;
    let mut i = 0;
    while i < text.len() {
        if let Some(length) = link_at(text, i) {
            if i > at {
                parts.push(LinkPart::Text(text[at..i].to_owned()));
            }
            parts.push(LinkPart::Link(text[i..i + length].to_owned()));
            at = i + length;
            i = at;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    if at < text.len() {
        parts.push(LinkPart::Text(text[at..].to_owned()));
    }
    parts
}
