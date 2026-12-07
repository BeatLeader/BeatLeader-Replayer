//! The pinned message, the messages and what the viewer may do with each, the unread count, the timeline's marks.

use bsr_shell_core::json::{js_text, Json};
use bsr_shell_core::number::{js_max, js_min};

use super::{pieces, Badge, Piece, Tab, MAX_DRAWN_MESSAGES};
use crate::chat::message::{list, mentions_you, replies_to_you};
use crate::chat::{ChatMessage, ChatModel, ChatUser, You};
use crate::js::{dom_text, present, strict_eq, truthy};
use crate::view::clock_text;

const SUPPORTER_BADGES: [&str; 4] = ["tipper", "supporter", "sponsor", "booster"];

#[derive(Clone, Debug, PartialEq)]
pub struct PinnedView {
    /// "name: " before the text.
    pub user: String,
    pub pieces: Vec<Piece>,
    pub unpin: bool,
}

pub fn pinned_view(model: &ChatModel) -> Option<PinnedView> {
    let pinned = model.pinned.as_ref()?;
    Some(PinnedView {
        user: present(Some(&pinned.raw), "user").map_or_else(String::new, |user| {
            format!("{}: ", js_text(user.get("name")))
        }),
        pieces: pieces(pinned, model),
        unpin: model.you.as_ref().is_some_and(You::can_moderate),
    })
}

/// What the viewer may do with a message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MessageActions {
    pub reply: bool,
    pub pin: bool,
    pub delete: bool,
    /// Time out and ban its writer.
    pub punish: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MessageRow {
    pub id: Json,
    /// Written by the viewer.
    pub mine: bool,
    pub reply_to_you: bool,
    pub mention: bool,
    pub bot: bool,
    /// The line of the message it answers: whether to the viewer, "name: text".
    pub reply: Option<(bool, String)>,
    /// "@ mentions you" above (no reply line).
    pub mention_tag: bool,
    pub time: Option<String>,
    pub badge: Option<Badge>,
    pub supporter: bool,
    pub name: String,
    /// The name's color: "bot", the badge's class or "viewer".
    pub name_class: &'static str,
    pub pieces: Vec<Piece>,
    pub actions: MessageActions,
    /// The writer as the name's menu reads them (`m.user || {}`).
    pub user: Json,
}

fn message_row(message: &ChatMessage, model: &ChatModel) -> MessageRow {
    let me = model.you_raw.as_ref();
    let you = model.you.as_ref();
    let user = present(Some(&message.raw), "user");
    let reply_to_you = replies_to_you(message, you);
    let mention = !reply_to_you && mentions_you(message, you);
    let reply = present(Some(&message.raw), "replyTo").map(|replied| {
        (
            reply_to_you,
            format!(
                "{}: {}",
                js_text(replied.get("userName")),
                js_text(replied.get("text"))
            ),
        )
    });
    let badge = Badge::of(user.and_then(|user| user.get("role")));
    let writer = user.map_or_else(|| ChatUser::of(&Json::Obj(Vec::new())), ChatUser::of);
    let user_id = user.and_then(|user| user.get("id"));
    let my_id = me.and_then(|me| me.get("id"));
    let outranked = you.is_some_and(|you| you.outranks(&writer));
    let moderator = you.is_some_and(You::can_moderate);
    MessageRow {
        id: message.id.clone(),
        mine: me.is_some() && user.is_some() && strict_eq(user_id, my_id),
        reply_to_you,
        mention,
        bot: message.bot,
        mention_tag: reply.is_none() && mention,
        reply,
        time: message
            .song_time
            .map(|song_time| clock_text(song_time * 1000.0)),
        badge,
        supporter: list(user.unwrap_or(&Json::Null), "badges")
            .iter()
            .any(|badge| {
                badge
                    .as_str()
                    .is_some_and(|badge| SUPPORTER_BADGES.contains(&badge))
            }),
        name: match present(user, "name") {
            Some(name) => name.to_js_string(),
            None => dom_text(user_id),
        },
        name_class: if message.bot {
            "bot"
        } else {
            badge.map_or("viewer", Badge::class)
        },
        pieces: pieces(message, model),
        actions: MessageActions {
            reply: truthy(my_id) && truthy(me.and_then(|me| me.get("canChat"))),
            pin: moderator,
            delete: moderator && (strict_eq(user_id, my_id) || outranked),
            punish: moderator && outranked && !message.bot,
        },
        user: user.cloned().unwrap_or(Json::Obj(Vec::new())),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MessageList {
    pub rows: Vec<MessageRow>,
    /// Shown without rows.
    pub empty: &'static str,
    /// The bar under the list: the unread live, the newer ones watching back.
    pub new_bar: Option<String>,
}

/// `back`: watching back this recording at song time t.
pub fn message_list(model: &ChatModel, back: Option<(&Json, f64)>, unread: usize) -> MessageList {
    let visible = model.visible(back);
    let skip = visible.list.len().saturating_sub(MAX_DRAWN_MESSAGES);
    let pending = if back.is_some() {
        visible.later
    } else {
        unread
    };
    let plural = if pending == 1 { "" } else { "s" };
    MessageList {
        rows: visible.list[skip..]
            .iter()
            .map(|message| message_row(message, model))
            .collect(),
        empty: if back.is_some() {
            "No messages at this point of the map."
        } else {
            "No messages yet. Say hi!"
        },
        new_bar: (pending > 0).then(|| {
            if back.is_some() {
                format!("{pending} newer message{plural} · Go live")
            } else {
                format!("{pending} new message{plural}")
            }
        }),
    }
}

/// A chat message counts as unread while the viewer can't see it come.
pub fn counts_unread(hidden: bool, at_bottom: bool, tab: Tab) -> bool {
    hidden || !at_bottom || tab != Tab::Chat
}

/// The bar button's badge (None: hidden).
pub fn unread_badge(hidden: bool, unread: usize) -> Option<String> {
    let count = if hidden { unread } else { 0 };
    match count {
        0 => None,
        count if count > 99 => Some("99+".into()),
        count => Some(count.to_string()),
    }
}

/// The timeline's chat marks: % along a map of `duration` s.
pub fn mark_lefts(marks: &[f64], duration: f64) -> Vec<f64> {
    marks
        .iter()
        .map(|song_time| js_min(100.0, js_max(0.0, 100.0 * song_time / duration)))
        .collect()
}
