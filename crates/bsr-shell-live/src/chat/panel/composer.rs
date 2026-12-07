//! The composer: its refusal line, its state, the `!` and `@` dropdowns at the caret, the emote picker.

use bsr_shell_core::json::{js_text, Json};
use bsr_shell_core::number::{is_js_whitespace, js_trim};

use super::{Badge, CHATTERS_DELAY_MS, CHATTERS_LIMIT, ERROR_MS, MAX_DROP_COMMANDS};
use crate::chat::compose::{
    command_match_indices, compose_context, insert_at, ComposeContext, ComposeKind,
};
use crate::chat::message::list;
use crate::chat::texts::{cant_chat_text, error_text, ChatError};
use crate::chat::{ChatModel, Emote};
use crate::js::{dom_text, present, strict_eq, to_number, truthy, utf16_slice};

/// A refusal under the composer; `until`: the wait it names is over then.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownError {
    pub error: ChatError,
    pub text: String,
    pub at: f64,
    pub until: Option<f64>,
}

pub fn shown_error(error_reply: &Json, name: &str, now: f64) -> ShownError {
    let error = ChatError::of(error_reply);
    ShownError {
        text: error_text(&error, name),
        until: present(Some(error_reply), "retryAfter")
            .map(|seconds| now + to_number(Some(seconds)) * 1000.0),
        error,
        at: now,
    }
}

/// The line while it shows (a wait counts down); None once over.
pub fn error_line(shown: &ShownError, name: &str, now: f64) -> Option<String> {
    match shown.until {
        Some(until) if now > until => None,
        Some(until) => {
            let left = ((until - now) / 1000.0).ceil().max(0.0);
            let error = ChatError {
                retry_after: (left > 0.0).then_some(left),
                ..shown.error.clone()
            };
            Some(error_text(&error, name))
        }
        None if now - shown.at > ERROR_MS => None,
        None => Some(shown.text.clone()),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ComposerView {
    /// A guest reads: the login line instead of the input.
    pub guest: bool,
    pub disabled: bool,
    pub placeholder: String,
    /// "↳ Replying to ...".
    pub reply: Option<String>,
}

/// `reply_to`: the message replied to; `now`: the page's clock.
pub fn composer(
    model: &ChatModel,
    name: &str,
    sending: bool,
    reply_to: Option<&Json>,
    now: f64,
) -> ComposerView {
    let blocked = cant_chat_text(model.you.as_ref(), name, now);
    let guest = !truthy(present(model.you_raw.as_ref(), "id"));
    let replied = reply_to.filter(|replied| replied.truthy());
    let writer =
        replied.map(|replied| js_text(replied.get("user").and_then(|user| user.get("name"))));
    let placeholder = match (&blocked, &writer) {
        (Some(blocked), _) if !guest => blocked.clone(),
        (_, Some(writer)) => format!("Reply to {writer}"),
        _ => "Send a message".into(),
    };
    ComposerView {
        guest,
        disabled: blocked.is_some() || sending,
        placeholder,
        reply: replied.zip(writer).map(|(replied, writer)| {
            format!(
                "↳ Replying to {writer}: {}",
                utf16_slice(&js_text(replied.get("text")), 80)
            )
        }),
    }
}

/// The name's menu "Mention": the name added to what is typed.
pub fn mention_insert(value: &str, name: Option<&Json>) -> String {
    let space = if !value.is_empty() && !value.ends_with(' ') {
        " "
    } else {
        ""
    };
    format!("{value}{space}@{} ", js_text(name))
}

/// What the composer's dropdown asks for at the caret.
#[derive(Clone, Debug, PartialEq)]
pub enum DropAsk {
    /// None at the caret (or the channel has no such feature): the dropdown closes.
    Close,
    /// The `!` list: positions in the channel's commands, each with the alias that matched.
    Commands(Vec<(usize, Option<String>)>),
    /// The `@` list: the chatters command's fields, sent after `delay_ms`.
    Chatters {
        fields: Vec<(String, Json)>,
        delay_ms: f64,
    },
}

/// `caret`: a UTF-16 offset.
pub fn drop_ask(model: &ChatModel, text: &str, caret: usize) -> (Option<ComposeContext>, DropAsk) {
    let Some(context) = compose_context(text, caret) else {
        return (None, DropAsk::Close);
    };
    let ask = match context.kind {
        ComposeKind::Command if !model.has("commands") => DropAsk::Close,
        ComposeKind::Command => {
            let commands = list(model.info.as_ref().unwrap_or(&Json::Null), "commands");
            let mut found =
                command_match_indices(commands, model.you.as_ref(), Some(&context.query));
            found.truncate(MAX_DROP_COMMANDS);
            DropAsk::Commands(found)
        }
        ComposeKind::Mention if !model.has("mentions") => DropAsk::Close,
        ComposeKind::Mention => {
            let query = js_trim(&context.query);
            let mut fields = Vec::new();
            if !context.query.is_empty() {
                fields.push(("query".to_owned(), Json::str(query)));
            }
            fields.push(("limit".to_owned(), Json::Num(CHATTERS_LIMIT)));
            DropAsk::Chatters {
                fields,
                delay_ms: if context.query.is_empty() {
                    0.0
                } else {
                    CHATTERS_DELAY_MS
                },
            }
        }
    };
    (Some(context), ask)
}

/// The chatters answer's people but the viewer.
pub fn chatters(reply: &Json, model: &ChatModel) -> Vec<Json> {
    let me = model.you_raw.as_ref();
    list(reply, "chatters")
        .iter()
        .filter(|user| me.is_none() || !strict_eq(user.get("id"), me.and_then(|me| me.get("id"))))
        .cloned()
        .collect()
}

/// The highlighted entry after the list changed.
pub fn drop_at(at: usize, count: usize) -> usize {
    at.min(count.saturating_sub(1))
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommandItem {
    pub label: String,
    pub usage: String,
    pub description: String,
    /// "streamer" or "custom"; None for a built-in one.
    pub kind: Option<&'static str>,
}

/// A command's entry in the `!` dropdown.
pub fn command_item(command: &Json, alias: Option<&str>) -> CommandItem {
    let name = command.get("name");
    let label = alias.map_or_else(|| dom_text(name), str::to_owned);
    let usage = present(Some(command), "usage")
        .filter(|usage| !strict_eq(Some(usage), name))
        .map_or_else(String::new, |usage| {
            let usage = usage.to_js_string();
            let word = usage.find(is_js_whitespace).unwrap_or(usage.len());
            if word == 0 {
                return usage;
            }
            usage[word..]
                .trim_start_matches(is_js_whitespace)
                .to_owned()
        });
    let kind = command.get("kind").and_then(Json::as_str);
    let description = match present(Some(command), "description") {
        Some(description) => description.to_js_string(),
        None if kind == Some("streamer") => "The streamer's command".into(),
        None => String::new(),
    };
    CommandItem {
        label,
        usage,
        description,
        kind: match kind {
            Some("builtin") => None,
            Some("streamer") => Some("streamer"),
            _ => Some("custom"),
        },
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatterItem {
    pub avatar: String,
    pub badge: Option<Badge>,
    pub name: String,
    pub online: bool,
}

/// A person's entry in the `@` dropdown ("here" online, else "left").
pub fn chatter_item(user: &Json) -> ChatterItem {
    ChatterItem {
        avatar: present(Some(user), "avatar").map_or_else(String::new, Json::to_js_string),
        badge: Badge::of(user.get("role")),
        name: dom_text(user.get("name")),
        online: truthy(user.get("online")),
    }
}

/// What a dropdown entry (a command, else a person) puts at the caret: a command's name, `@` and a person's name.
pub fn drop_insert(entry: &Json, command: bool) -> String {
    if command {
        js_text(entry.get("name"))
    } else {
        format!("@{}", js_text(entry.get("name")))
    }
}

/// An emote picked: its code at the caret, a space before it unless one is there.
pub fn emote_insert(value: &str, caret: usize, code: &str) -> (String, usize) {
    let before = utf16_slice(value, caret);
    let lead = if !before.is_empty() && !before.ends_with(is_js_whitespace) {
        " "
    } else {
        ""
    };
    let at = before.encode_utf16().count();
    insert_at(value, at, at, &format!("{lead}{code}"))
}

/// The emote picker: the channel's emotes, then the global ones a channel emote does not hide (PROTOCOL 2.7).
#[derive(Clone, Debug, PartialEq)]
pub struct EmotePicker {
    pub channel_title: String,
    pub channel: Vec<Emote>,
    pub global: Vec<Emote>,
}

/// None: no emotes (no picker button).
pub fn emote_picker(model: &ChatModel, name: &str) -> Option<EmotePicker> {
    let info = model.info.as_ref().filter(|_| model.has("emotes"))?;
    let channel = list(info, "emotes");
    let global = list(info, "globalEmotes");
    if channel.is_empty() && global.is_empty() {
        return None;
    }
    let codes: Vec<Option<&Json>> = channel.iter().map(|emote| emote.get("code")).collect();
    Some(EmotePicker {
        channel_title: format!("{name}'s emotes"),
        channel: channel.iter().map(Emote::of).collect(),
        global: global
            .iter()
            .filter(|global| {
                !codes
                    .iter()
                    .any(|code| strict_eq(*code, global.get("code")))
            })
            .map(Emote::of)
            .collect(),
    })
}
