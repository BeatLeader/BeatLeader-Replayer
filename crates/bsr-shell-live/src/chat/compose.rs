//! The composer (PROTOCOL 2.1, 2.5, 2.8): the caret's command or mention, picks, a message's fields; UTF-16 offsets.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{is_js_whitespace, js_trim};

use super::message::{list, text, You};

include!(concat!(env!("OUT_DIR"), "/word_units.rs"));

const MAX_COMMAND_WORD: usize = 24;
const MAX_MENTION_QUERY: usize = 32;
const MAX_MENTIONS: usize = 10;
/// Characters left from which the count shows.
const COUNT_FROM: usize = super::MAX_TEXT - 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposeKind {
    Command,
    Mention,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposeContext {
    pub kind: ComposeKind,
    /// A command: the word so far lowercased, its `!` included; a mention: the text after the `@`.
    pub query: String,
    pub start: usize,
    pub end: usize,
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// `\p{L}`, `\p{N}` or `_`; half a surrogate pair is neither.
fn word_unit(unit: u16) -> bool {
    unit == u16::from(b'_') || WORD_UNITS[usize::from(unit / 64)] >> (unit % 64) & 1 != 0
}

fn command_word(units: &[u16]) -> bool {
    units.len() <= MAX_COMMAND_WORD
        && units
            .iter()
            .all(|u| u8::try_from(*u).is_ok_and(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

/// What the caret (a UTF-16 offset) is in: a command word at the text's start, an @mention being typed (names may
/// hold spaces), or neither.
pub fn compose_context(text: &str, caret: usize) -> Option<ComposeContext> {
    let all = units(text);
    let before = &all[..caret.min(all.len())];
    if before.first() == Some(&u16::from(b'!')) && command_word(&before[1..]) {
        return Some(ComposeContext {
            kind: ComposeKind::Command,
            query: String::from_utf16_lossy(before).to_lowercase(),
            start: 0,
            end: caret,
        });
    }
    let at = before.iter().rposition(|u| *u == u16::from(b'@'))?;
    if at > 0 && word_unit(before[at - 1]) {
        return None;
    }
    let query = &before[at + 1..];
    let breaks = query
        .iter()
        .any(|u| *u == u16::from(b'\n') || *u == u16::from(b'@'));
    let leading_space = String::from_utf16_lossy(query)
        .chars()
        .next()
        .is_some_and(is_js_whitespace);
    if query.len() > MAX_MENTION_QUERY || breaks || leading_space {
        return None;
    }
    Some(ComposeContext {
        kind: ComposeKind::Mention,
        query: String::from_utf16_lossy(query),
        start: at,
        end: caret,
    })
}

/// [start, end) replaced by `insert` and a space (unless one follows); the text and the caret after it.
pub fn insert_at(text: &str, start: usize, end: usize, insert: &str) -> (String, usize) {
    let all = units(text);
    let rest = &all[end.min(all.len())..];
    let sep: &[u16] = if rest.first() == Some(&u16::from(b' ')) {
        &[]
    } else {
        &[0x20]
    };
    let insert = units(insert);
    let head = &all[..start.min(all.len())];
    let out: Vec<u16> = [head, &insert, sep, rest].concat();
    (
        String::from_utf16_lossy(&out),
        head.len() + insert.len() + sep.len(),
    )
}

/// UTF-16 offset of a char index, and back.
pub fn utf16_of_char(text: &str, chars: usize) -> usize {
    text.chars().take(chars).map(char::len_utf16).sum()
}

pub fn char_of_utf16(text: &str, offset: usize) -> usize {
    let mut units = 0;
    for (k, c) in text.chars().enumerate() {
        if units >= offset {
            return k;
        }
        units += c.len_utf16();
    }
    text.chars().count()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandKind {
    Builtin,
    Text,
    Streamer,
}

impl CommandKind {
    fn of(kind: &str) -> Option<CommandKind> {
        Some(match kind {
            "builtin" => CommandKind::Builtin,
            "text" => CommandKind::Text,
            "streamer" => CommandKind::Streamer,
            _ => return None,
        })
    }
}

/// A channel's command (PROTOCOL 2.5, channelInfo.commands).
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub name: String,
    pub aliases: Vec<String>,
    pub kind: Option<CommandKind>,
    pub description: String,
    pub usage: String,
    pub min_role: Option<String>,
    pub response: String,
    pub cooldown: f64,
}

impl Command {
    pub fn of(value: &Json) -> Command {
        Command {
            name: text(value, "name"),
            aliases: list(value, "aliases")
                .iter()
                .filter_map(|a| a.as_str().map(str::to_owned))
                .collect(),
            kind: value
                .get("kind")
                .and_then(Json::as_str)
                .and_then(CommandKind::of),
            description: text(value, "description"),
            usage: text(value, "usage"),
            min_role: value
                .get("minRole")
                .filter(|r| r.truthy())
                .map(Json::to_js_string),
            response: text(value, "response"),
            cooldown: value.get("cooldown").and_then(Json::as_f64).unwrap_or(0.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommandMatch {
    pub command: Command,
    /// The alias that matched.
    pub alias: Option<String>,
}

/// The commands the viewer may use whose name or an alias starts with `prefix` (`!` alone: all), in the server's
/// order.
pub fn command_matches(
    commands: &[Json],
    you: Option<&You>,
    prefix: Option<&str>,
) -> Vec<CommandMatch> {
    command_match_indices(commands, you, prefix)
        .into_iter()
        .map(|(k, alias)| CommandMatch {
            command: Command::of(&commands[k]),
            alias,
        })
        .collect()
}

/// [`command_matches`] as positions in `commands`, each with the alias that matched.
pub fn command_match_indices(
    commands: &[Json],
    you: Option<&You>,
    prefix: Option<&str>,
) -> Vec<(usize, Option<String>)> {
    let prefix = prefix
        .filter(|p| !p.is_empty())
        .unwrap_or("!")
        .to_lowercase();
    let guest = You::default();
    let you = you.unwrap_or(&guest);
    let mut out = Vec::new();
    for (k, value) in commands.iter().enumerate() {
        if !value.truthy() {
            continue;
        }
        let command = Command::of(value);
        if command.name.is_empty() || !you.may_use(command.min_role.as_deref()) {
            continue;
        }
        if command.name.starts_with(&prefix) {
            out.push((k, None));
        } else if let Some(alias) = command
            .aliases
            .iter()
            .find(|a| a.starts_with(&prefix))
            .cloned()
        {
            out.push((k, Some(alias)));
        }
    }
    out
}

/// A name the `@` dropdown or a name's menu picked: its id goes with the message while the name is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picked {
    pub id: String,
    pub name: String,
}

fn is_control(c: char) -> bool {
    c <= '\u{1f}' || c == '\u{7f}'
}

/// A `chat` command's fields: the text trimmed with control runs as spaces, the reply, the picked names still in it
/// (PROTOCOL 2.8: the server matches them first). None: nothing to send.
pub fn send_fields(
    input: &str,
    reply_to: Option<&Json>,
    picked: &[Picked],
) -> Option<Vec<(String, Json)>> {
    let mut text = String::new();
    let mut in_run = false;
    for c in js_trim(input).chars() {
        if is_control(c) {
            if !in_run {
                text.push(' ');
            }
            in_run = true;
        } else {
            text.push(c);
            in_run = false;
        }
    }
    if text.is_empty() {
        return None;
    }
    let lower = text.to_lowercase();
    let mut ids: Vec<String> = Vec::new();
    for pick in picked {
        if lower.contains(&format!("@{}", pick.name.to_lowercase())) && !ids.contains(&pick.id) {
            ids.push(pick.id.clone());
        }
    }
    ids.truncate(MAX_MENTIONS);
    let mut fields = vec![("text".to_owned(), Json::Str(text))];
    if let Some(id) = reply_to {
        fields.push(("replyTo".into(), id.clone()));
    }
    if !ids.is_empty() {
        fields.push((
            "mentions".into(),
            Json::Arr(ids.into_iter().map(Json::Str).collect()),
        ));
    }
    Some(fields)
}

/// The composer's count, shown near the limit.
pub fn count_text(text: &str) -> String {
    let count = text.chars().count();
    if count > COUNT_FROM {
        format!("{count} / {}", super::MAX_TEXT)
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use unicode_general_category::{get_general_category, GeneralCategory as G};

    #[test]
    fn word_units_as_the_general_category() {
        for unit in 0..=u16::MAX {
            let want = char::from_u32(u32::from(unit)).is_some_and(|c| {
                c == '_'
                    || matches!(
                        get_general_category(c),
                        G::UppercaseLetter
                            | G::LowercaseLetter
                            | G::TitlecaseLetter
                            | G::ModifierLetter
                            | G::OtherLetter
                            | G::DecimalNumber
                            | G::LetterNumber
                            | G::OtherNumber
                    )
            });
            assert_eq!(super::word_unit(unit), want, "{unit:#06x}");
        }
    }
}
