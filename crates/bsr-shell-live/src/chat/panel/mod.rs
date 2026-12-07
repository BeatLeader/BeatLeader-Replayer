//! The chat panel's views: head, tabs, pinned message, poll card, messages, menus, composer, moderation drawer.

mod about;
mod composer;
mod head;
mod menus;
mod messages;
mod moderation;
mod poll;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::is_js_whitespace;

pub use about::{about_view, AboutView};
pub use composer::{
    chatter_item, chatters, command_item, composer, drop_ask, drop_at, drop_insert, emote_insert,
    emote_picker, error_line, mention_insert, shown_error, ChatterItem, CommandItem, ComposerView,
    DropAsk, EmotePicker, ShownError,
};
pub use head::{chat_modes, panel_head, panel_hidden, panel_tabs, PanelHead, PanelTabs, Tab};
pub use menus::{timeout_menu, user_menu, UserAction, UserMenu};
pub use messages::{
    counts_unread, mark_lefts, message_list, pinned_view, unread_badge, MessageActions,
    MessageList, MessageRow, PinnedView,
};
pub use moderation::{mod_drawer, refreshes_mod_list, slow_label, ModDrawer, People, Person};
pub use poll::{
    poll_fields, poll_view, reveal_options, vote_command, BoardRow, BoardView, PollForm,
    PollOption, PollView,
};

use super::parts::{link_parts, message_parts, LinkPart, Part, Reader};
use super::{ChatMessage, ChatModel, Emote};
use crate::js::{present, truthy};

/// PROTOCOL 2.5: the bot's avatar is the BeatLeader logo.
pub const BOT_AVATAR: &str = "assets/img/favicon-96x96.png";
/// The moderators' timeouts: s and label.
pub const TIMEOUTS: [(f64, &str); 5] = [
    (60.0, "1 minute"),
    (600.0, "10 minutes"),
    (3600.0, "1 hour"),
    (86400.0, "1 day"),
    (604800.0, "1 week"),
];
/// ms a refusal without a wait stays under the composer.
pub const ERROR_MS: f64 = 6000.0;
/// ms a note of the tools or the queue shows.
pub const NOTE_MS: f64 = 8000.0;
pub const MAX_DRAWN_MESSAGES: usize = 200;
pub const MAX_DROP_COMMANDS: usize = 12;
pub const CHATTERS_LIMIT: f64 = 8.0;
/// ms the `@` dropdown waits after a keystroke before it asks for the chatters.
pub const CHATTERS_DELAY_MS: f64 = 120.0;
/// The poll form's choices: s and label.
pub const POLL_DURATIONS: [(f64, &str); 5] = [
    (30.0, "30 s"),
    (60.0, "1 min"),
    (120.0, "2 min"),
    (300.0, "5 min"),
    (600.0, "10 min"),
];
/// The quiz form's reveal: s after voting closes (-1: by hand) and label.
pub const POLL_REVEALS: [(f64, &str); 4] = [
    (-1.0, "Reveal by hand"),
    (0.0, "Reveal when voting closes"),
    (10.0, "Reveal 10 s after voting"),
    (30.0, "Reveal 30 s after voting"),
];

/// A command the panel sends: the action and its fields.
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelCommand {
    pub action: &'static str,
    pub fields: Vec<(String, Json)>,
}

impl ChannelCommand {
    /// A field without a value is left out, as JSON.stringify leaves out undefined.
    pub(crate) fn new(action: &'static str, fields: Vec<(&str, Option<Json>)>) -> ChannelCommand {
        ChannelCommand {
            action,
            fields: fields
                .into_iter()
                .filter_map(|(key, value)| Some((key.to_owned(), value?)))
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem<A> {
    pub label: String,
    pub warn: bool,
    pub action: A,
}

/// The role badge before a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Caster,
    Moderator,
    Vip,
}

impl Badge {
    pub fn of(role: Option<&Json>) -> Option<Badge> {
        match role?.as_str()? {
            "broadcaster" => Some(Badge::Caster),
            "moderator" => Some(Badge::Moderator),
            "vip" => Some(Badge::Vip),
            _ => None,
        }
    }

    pub fn class(self) -> &'static str {
        match self {
            Badge::Caster => "caster",
            Badge::Moderator => "mod",
            Badge::Vip => "vip",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Badge::Caster => "★",
            Badge::Moderator => "MOD",
            Badge::Vip => "VIP",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Text(String),
    Link(String),
    Mention {
        name: String,
        me: bool,
    },
    Emote(Emote),
    /// A command's word (PROTOCOL 2.5).
    Command(String),
}

fn linked(text: &str, out: &mut Vec<Piece>) {
    out.extend(link_parts(text).into_iter().map(|part| match part {
        LinkPart::Text(text) => Piece::Text(text),
        LinkPart::Link(link) => Piece::Link(link),
    }));
}

fn reader(model: &ChatModel) -> Reader<'_> {
    let you = model.you.as_ref();
    Reader {
        you_id: you.and_then(|you| you.id.as_deref()),
        you_name: you.and_then(|you| you.name.as_deref()),
        emotes: Some(&model.emotes),
    }
}

/// A message's text: mentions, emotes, a command's word marked and http(s) links as links.
pub fn pieces(message: &ChatMessage, model: &ChatModel) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut first = message.command;
    for part in message_parts(message, reader(model)) {
        match part {
            Part::Mention { name, me, .. } => out.push(Piece::Mention { name, me }),
            Part::Emote(emote) => out.push(Piece::Emote(emote)),
            Part::Text(text) if first => match text.find(is_js_whitespace) {
                Some(at) if at > 0 => {
                    out.push(Piece::Command(text[..at].to_owned()));
                    linked(&text[at..], &mut out);
                }
                None if !text.is_empty() => out.push(Piece::Command(text)),
                _ => linked(&text, &mut out),
            },
            Part::Text(text) => linked(&text, &mut out),
        }
        first = false;
    }
    out
}

/// The panel's own state the views read.
#[derive(Clone, Debug, Default)]
pub struct PanelState {
    pub queue_refused: bool,
    pub board_refused: bool,
    pub show_board: bool,
    pub poll_collapsed: bool,
}

/// The panel redraws every second for a countdown: a running poll, a refusal shown, a timeout.
pub fn ticks(model: &ChatModel, error_shown: bool) -> bool {
    let active = model
        .poll
        .as_ref()
        .and_then(|poll| poll.get("status"))
        .and_then(Json::as_str)
        == Some("active");
    active || error_shown || truthy(present(model.you_raw.as_ref(), "timeoutUntil"))
}

fn info_field<'a>(model: &'a ChatModel, key: &str) -> Option<&'a Json> {
    model.info.as_ref()?.get(key)
}

/// The `userId` field of a command on `user`.
fn user_id_field(user: &Json) -> (&'static str, Option<Json>) {
    ("userId", user.get("id").cloned())
}
