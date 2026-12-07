//! The chat panel as the page draws it (web/live-chat-ui.js): its head and tabs, the chat's modes, the pinned message,
//! the poll / quiz card and its leaderboard, the messages and what the viewer may do with each, the menus, the composer
//! with its dropdowns and emote picker, the moderation drawer.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{is_js_whitespace, js_max, js_min, js_number, js_round, js_trim};
use bsr_shell_core::sources::encode_component;

use super::compose::{
    command_match_indices, compose_context, insert_at, ComposeContext, ComposeKind,
};
use super::message::{list, mentions_you, replies_to_you};
use super::parts::{link_parts, message_parts, LinkPart, Part, Reader};
use super::texts::{cant_chat_text, error_text, log_text, quiz_phase, ChatError, QuizPhase};
use super::{ChatMessage, ChatModel, ChatUser, Emote, You};
use crate::js::{dom_text, greater, number, present, strict_eq, tpl, truthy, utf16_slice};
use crate::view::clock_text;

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
const MOD_LOG_KEPT: usize = 50;
const MOD_LOG_SHOWN: usize = 20;
const WINNERS_SHOWN: usize = 5;
const SUPPORTER_BADGES: [&str; 4] = ["tipper", "supporter", "sponsor", "booster"];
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
                .filter_map(|(k, v)| Some((k.to_owned(), v?)))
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
    out.extend(link_parts(text).into_iter().map(|p| match p {
        LinkPart::Text(t) => Piece::Text(t),
        LinkPart::Link(l) => Piece::Link(l),
    }));
}

fn reader(model: &ChatModel) -> Reader<'_> {
    let you = model.you.as_ref();
    Reader {
        you_id: you.and_then(|y| y.id.as_deref()),
        you_name: you.and_then(|y| y.name.as_deref()),
        emotes: Some(&model.emotes),
    }
}

/// A message's text: mentions, emotes, a command's word marked and http(s) links as links.
pub fn pieces(m: &ChatMessage, model: &ChatModel) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut first = m.command;
    for part in message_parts(m, reader(model)) {
        match part {
            Part::Mention { name, me, .. } => out.push(Piece::Mention { name, me }),
            Part::Emote(e) => out.push(Piece::Emote(e)),
            Part::Text(t) if first => match t.find(is_js_whitespace) {
                Some(at) if at > 0 => {
                    out.push(Piece::Command(t[..at].to_owned()));
                    linked(&t[at..], &mut out);
                }
                None if !t.is_empty() => out.push(Piece::Command(t)),
                _ => linked(&t, &mut out),
            },
            Part::Text(t) => linked(&t, &mut out),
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

/// Opened by the viewer's own choice once made (`saved`: "1" hidden), else open on desktop, closed on phones;
/// ?stream=1 draws none.
pub fn panel_hidden(stream: bool, saved: Option<&str>, phone: bool) -> bool {
    stream || saved.map_or(phone, |s| s == "1")
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelHead {
    pub name: String,
    pub avatar: String,
    pub sub: String,
    /// The moderation drawer's gear.
    pub moderator: bool,
}

/// `back`: watching back a recording at this song time.
pub fn panel_head(
    name: &str,
    channel: Option<&Json>,
    profile: Option<&Json>,
    back: Option<f64>,
    model: &ChatModel,
) -> PanelHead {
    let moderator = model.you.as_ref().is_some_and(You::can_moderate);
    let viewers = match channel.and_then(|c| c.get("viewers")) {
        Some(Json::Num(n)) => format!(" · {} watching", js_number(*n)),
        _ => String::new(),
    };
    let sub = match back {
        Some(t) => format!("Chat at {} of this map", clock_text(t * 1000.0)),
        None if moderator => format!("You moderate this chat{viewers}"),
        None => {
            let doing = match channel
                .and_then(|c| c.get("activity"))
                .and_then(Json::as_str)
            {
                Some("map") => "Playing",
                Some("menu") => "In the menu",
                _ => "Offline",
            };
            format!("{doing}{viewers}")
        }
    };
    let avatar = present(channel, "avatar").or_else(|| present(profile, "avatar"));
    PanelHead {
        name: name.to_owned(),
        avatar: avatar.map_or_else(String::new, Json::to_js_string),
        sub,
        moderator,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Chat,
    Queue,
    About,
}

impl Tab {
    pub fn of(name: &str) -> Tab {
        match name {
            "queue" => Tab::Queue,
            "about" => Tab::About,
            _ => Tab::Chat,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Tab::Chat => "chat",
            Tab::Queue => "queue",
            Tab::About => "about",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelTabs {
    /// The tab shown (one turned off falls back to the chat).
    pub tab: Tab,
    /// The Queue tab's label while requests are on.
    pub queue: Option<String>,
    pub about: bool,
}

impl PanelTabs {
    /// The tab row shows with a tab besides the chat.
    pub fn shown(&self) -> bool {
        self.queue.is_some() || self.about
    }
}

fn info_field<'a>(model: &'a ChatModel, key: &str) -> Option<&'a Json> {
    model.info.as_ref()?.get(key)
}

fn array_len(value: Option<&Json>) -> usize {
    value.and_then(Json::as_array).map_or(0, <[Json]>::len)
}

pub fn panel_tabs(model: &ChatModel, queue_refused: bool, tab: Tab) -> PanelTabs {
    let q = model.queue.as_ref();
    let requests_on = present(info_field(model, "requests"), "enabled").is_some()
        || truthy(q.and_then(|q| q.get("enabled")));
    let queue_on = model.has("requests") && !queue_refused && requests_on;
    let about = info_field(model, "about").filter(|a| a.truthy());
    let described = about
        .is_some_and(|a| truthy(a.get("description")) || array_len(present(Some(a), "links")) > 0);
    let can_edit = model.you.as_ref().is_some_and(You::can_edit_about);
    let about_on = model.has("about") && (described || can_edit);
    let waiting = array_len(q.and_then(|q| q.get("items")));
    PanelTabs {
        tab: match tab {
            Tab::Queue if !queue_on => Tab::Chat,
            Tab::About if !about_on => Tab::Chat,
            tab => tab,
        },
        queue: queue_on.then(|| {
            if waiting > 0 {
                format!("Queue · {waiting}")
            } else {
                "Queue".into()
            }
        }),
        about: about_on,
    }
}

/// The chat's settings as chips above the messages.
pub fn chat_modes(model: &ChatModel) -> Vec<String> {
    let s = Some(&model.settings);
    let setting = |k: &str| s.and_then(|s| s.get(k));
    let mut modes = Vec::new();
    if !truthy(setting("enabled")) {
        modes.push("Chat off".to_owned());
    }
    if greater(setting("slowMode"), Some(&Json::Num(0.0))) {
        modes.push(format!("Slow mode {} s", tpl(setting("slowMode"))));
    }
    for (key, label) in [
        ("friendsOnly", "Friends only"),
        ("supportersOnly", "Supporters only"),
        ("emoteOnly", "Emotes only"),
    ] {
        if truthy(setting(key)) {
            modes.push(label.to_owned());
        }
    }
    if !truthy(setting("linksAllowed")) {
        modes.push("No links".to_owned());
    }
    modes
}

#[derive(Clone, Debug, PartialEq)]
pub struct PinnedView {
    /// "name: " before the text.
    pub user: String,
    pub pieces: Vec<Piece>,
    pub unpin: bool,
}

pub fn pinned_view(model: &ChatModel) -> Option<PinnedView> {
    let p = model.pinned.as_ref()?;
    Some(PinnedView {
        user: present(Some(&p.raw), "user")
            .map_or_else(String::new, |u| format!("{}: ", tpl(u.get("name")))),
        pieces: pieces(p, model),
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

pub fn message_row(m: &ChatMessage, model: &ChatModel) -> MessageRow {
    let me = model.you_raw.as_ref();
    let you = model.you.as_ref();
    let user = present(Some(&m.raw), "user");
    let reply_to_you = replies_to_you(m, you);
    let mention = !reply_to_you && mentions_you(m, you);
    let reply = present(Some(&m.raw), "replyTo").map(|r| {
        (
            reply_to_you,
            format!("{}: {}", tpl(r.get("userName")), tpl(r.get("text"))),
        )
    });
    let badge = Badge::of(user.and_then(|u| u.get("role")));
    let writer = user.map_or_else(|| ChatUser::of(&Json::Obj(Vec::new())), ChatUser::of);
    let user_id = user.and_then(|u| u.get("id"));
    let me_id = me.and_then(|m| m.get("id"));
    let outranked = you.is_some_and(|y| y.outranks(&writer));
    let moderator = you.is_some_and(You::can_moderate);
    MessageRow {
        id: m.id.clone(),
        mine: me.is_some() && user.is_some() && strict_eq(user_id, me_id),
        reply_to_you,
        mention,
        bot: m.bot,
        mention_tag: reply.is_none() && mention,
        reply,
        time: m.song_time.map(|s| clock_text(s * 1000.0)),
        badge,
        supporter: list(user.unwrap_or(&Json::Null), "badges")
            .iter()
            .any(|b| b.as_str().is_some_and(|b| SUPPORTER_BADGES.contains(&b))),
        name: match present(user, "name") {
            Some(name) => name.to_js_string(),
            None => dom_text(user_id),
        },
        name_class: if m.bot {
            "bot"
        } else {
            badge.map_or("viewer", Badge::class)
        },
        pieces: pieces(m, model),
        actions: MessageActions {
            reply: truthy(me_id) && truthy(me.and_then(|m| m.get("canChat"))),
            pin: moderator,
            delete: moderator && (strict_eq(user_id, me_id) || outranked),
            punish: moderator && outranked && !m.bot,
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
    let s = if pending == 1 { "" } else { "s" };
    MessageList {
        rows: visible.list[skip..]
            .iter()
            .map(|m| message_row(m, model))
            .collect(),
        empty: if back.is_some() {
            "No messages at this point of the map."
        } else {
            "No messages yet. Say hi!"
        },
        new_bar: (pending > 0).then(|| {
            if back.is_some() {
                format!("{pending} newer message{s} · Go live")
            } else {
                format!("{pending} new message{s}")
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
    let n = if hidden { unread } else { 0 };
    match n {
        0 => None,
        n if n > 99 => Some("99+".into()),
        n => Some(n.to_string()),
    }
}

/// The timeline's chat marks: % along a map of `duration` s.
pub fn mark_lefts(marks: &[f64], duration: f64) -> Vec<f64> {
    marks
        .iter()
        .map(|t| js_min(100.0, js_max(0.0, 100.0 * t / duration)))
        .collect()
}

/// The panel redraws every second for a countdown: a running poll, a refusal shown, a timeout.
pub fn ticks(model: &ChatModel, error_shown: bool) -> bool {
    let active = model
        .poll
        .as_ref()
        .and_then(|p| p.get("status"))
        .and_then(Json::as_str)
        == Some("active");
    active || error_shown || truthy(present(model.you_raw.as_ref(), "timeoutUntil"))
}

/// A vote for `option` of the poll that runs; None: the viewer can't (no poll, it ended, voted already).
pub fn vote_command(model: &ChatModel, option: &Json) -> Option<ChannelCommand> {
    let p = model.poll.as_ref().filter(|p| p.truthy())?;
    let active = p.get("status").and_then(Json::as_str) == Some("active");
    if !active || p.get("myVote") != Some(&Json::Null) {
        return None;
    }
    Some(ChannelCommand::new(
        "vote",
        vec![
            ("pollId", p.get("id").cloned()),
            ("option", Some(option.clone())),
        ],
    ))
}

/// The moderators' and VIPs' list changes after these.
pub fn refreshes_mod_list(action: &str) -> bool {
    matches!(
        action,
        "ban" | "unban" | "timeout" | "untimeout" | "setRole"
    )
}

/// A refusal under the composer; `until`: the wait it names is over then.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownError {
    pub error: ChatError,
    pub text: String,
    pub at: f64,
    pub until: Option<f64>,
}

pub fn shown_error(e: &Json, name: &str, now: f64) -> ShownError {
    let error = ChatError::of(e);
    ShownError {
        text: error_text(&error, name),
        until: present(Some(e), "retryAfter").map(|s| now + number(Some(s)) * 1000.0),
        error,
        at: now,
    }
}

/// The line while it shows (a wait counts down); None once over.
pub fn error_line(e: &ShownError, name: &str, now: f64) -> Option<String> {
    match e.until {
        Some(until) if now > until => None,
        Some(until) => {
            let left = ((until - now) / 1000.0).ceil().max(0.0);
            let error = ChatError {
                retry_after: (left > 0.0).then_some(left),
                ..e.error.clone()
            };
            Some(error_text(&error, name))
        }
        None if now - e.at > ERROR_MS => None,
        None => Some(e.text.clone()),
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
    let replied = reply_to.filter(|r| r.truthy());
    let writer = replied.map(|r| tpl(r.get("user").and_then(|u| u.get("name"))));
    let placeholder = match (&blocked, &writer) {
        (Some(b), _) if !guest => b.clone(),
        (_, Some(w)) => format!("Reply to {w}"),
        _ => "Send a message".into(),
    };
    ComposerView {
        guest,
        disabled: blocked.is_some() || sending,
        placeholder,
        reply: replied.zip(writer).map(|(r, w)| {
            format!(
                "↳ Replying to {w}: {}",
                utf16_slice(&tpl(r.get("text")), 80)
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
    format!("{value}{space}@{} ", tpl(name))
}

#[derive(Clone, Debug, PartialEq)]
pub enum UserAction {
    Mention,
    Reply,
    Profile(String),
    Command(ChannelCommand),
}

#[derive(Clone, Debug, PartialEq)]
pub struct UserMenu {
    pub head: String,
    pub items: Vec<MenuItem<UserAction>>,
}

fn user_id_field(user: &Json) -> (&'static str, Option<Json>) {
    ("userId", user.get("id").cloned())
}

/// A name's menu in the chat.
pub fn user_menu(user: &Json, model: &ChatModel) -> UserMenu {
    let me = model.you_raw.as_ref();
    let you = model.you.as_ref();
    let role = user.get("role");
    let role_text = role
        .filter(|r| r.truthy() && r.as_str() != Some("viewer"))
        .map_or_else(String::new, |r| format!(" · {}", r.to_js_string()));
    let mut items = Vec::new();
    let mut item = |label: String, warn: bool, action: UserAction| {
        items.push(MenuItem {
            label,
            warn,
            action,
        })
    };
    item("Mention".into(), false, UserAction::Mention);
    if truthy(present(me, "canChat")) {
        item("Reply".into(), false, UserAction::Reply);
    }
    item(
        "Profile".into(),
        false,
        UserAction::Profile(format!(
            "https://beatleader.com/u/{}",
            encode_component(&tpl(user.get("id")))
        )),
    );
    let target = ChatUser::of(user);
    if you.is_some_and(|y| y.can_moderate() && y.outranks(&target)) {
        for (s, label) in &TIMEOUTS[..3] {
            item(
                format!("Time out {label}"),
                true,
                UserAction::Command(ChannelCommand::new(
                    "timeout",
                    vec![user_id_field(user), ("duration", Some(Json::Num(*s)))],
                )),
            );
        }
        item(
            "Ban from this chat".into(),
            true,
            UserAction::Command(ChannelCommand::new("ban", vec![user_id_field(user)])),
        );
    }
    let broadcaster = role.and_then(Json::as_str) == Some("broadcaster");
    if you.is_some_and(You::can_set_roles) && !broadcaster {
        for (r, label) in [
            ("moderator", "Make a moderator"),
            ("vip", "Make a VIP"),
            ("viewer", "Make a viewer"),
        ] {
            if role.and_then(Json::as_str) != Some(r) {
                item(
                    label.into(),
                    false,
                    UserAction::Command(ChannelCommand::new(
                        "setRole",
                        vec![user_id_field(user), ("role", Some(Json::str(r)))],
                    )),
                );
            }
        }
    }
    UserMenu {
        head: format!("{}{role_text}", tpl(user.get("name"))),
        items,
    }
}

/// A message's "Timeout ▾" menu.
pub fn timeout_menu(user: &Json) -> UserMenu {
    UserMenu {
        head: format!("Time out {}", tpl(user.get("name"))),
        items: TIMEOUTS
            .iter()
            .map(|(s, label)| MenuItem {
                label: (*label).into(),
                warn: false,
                action: UserAction::Command(ChannelCommand::new(
                    "timeout",
                    vec![user_id_field(user), ("duration", Some(Json::Num(*s)))],
                )),
            })
            .collect(),
    }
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
    let Some(ctx) = compose_context(text, caret) else {
        return (None, DropAsk::Close);
    };
    let ask = match ctx.kind {
        ComposeKind::Command if !model.has("commands") => DropAsk::Close,
        ComposeKind::Command => {
            let commands = list(model.info.as_ref().unwrap_or(&Json::Null), "commands");
            let mut found = command_match_indices(commands, model.you.as_ref(), Some(&ctx.query));
            found.truncate(MAX_DROP_COMMANDS);
            DropAsk::Commands(found)
        }
        ComposeKind::Mention if !model.has("mentions") => DropAsk::Close,
        ComposeKind::Mention => {
            let query = js_trim(&ctx.query);
            let mut fields = Vec::new();
            if !ctx.query.is_empty() {
                fields.push(("query".to_owned(), Json::str(query)));
            }
            fields.push(("limit".to_owned(), Json::Num(CHATTERS_LIMIT)));
            DropAsk::Chatters {
                fields,
                delay_ms: if ctx.query.is_empty() {
                    0.0
                } else {
                    CHATTERS_DELAY_MS
                },
            }
        }
    };
    (Some(ctx), ask)
}

/// The chatters answer's people but the viewer.
pub fn chatters(reply: &Json, model: &ChatModel) -> Vec<Json> {
    let me = model.you_raw.as_ref();
    list(reply, "chatters")
        .iter()
        .filter(|u| me.is_none() || !strict_eq(u.get("id"), me.and_then(|m| m.get("id"))))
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
pub fn command_item(c: &Json, alias: Option<&str>) -> CommandItem {
    let name = c.get("name");
    let label = alias.map_or_else(|| dom_text(name), str::to_owned);
    let usage = present(Some(c), "usage")
        .filter(|u| !strict_eq(Some(u), name))
        .map_or_else(String::new, |u| {
            let u = u.to_js_string();
            let word = u.find(is_js_whitespace).unwrap_or(u.len());
            if word == 0 {
                return u;
            }
            u[word..].trim_start_matches(is_js_whitespace).to_owned()
        });
    let kind = c.get("kind").and_then(Json::as_str);
    let description = match present(Some(c), "description") {
        Some(d) => d.to_js_string(),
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
pub fn chatter_item(u: &Json) -> ChatterItem {
    ChatterItem {
        avatar: present(Some(u), "avatar").map_or_else(String::new, Json::to_js_string),
        badge: Badge::of(u.get("role")),
        name: dom_text(u.get("name")),
        online: truthy(u.get("online")),
    }
}

/// What a dropdown entry puts at the caret: a command's name, `@` and a person's name.
pub fn drop_insert(c_or_u: &Json, command: bool) -> String {
    if command {
        tpl(c_or_u.get("name"))
    } else {
        format!("@{}", tpl(c_or_u.get("name")))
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
    let codes: Vec<Option<&Json>> = channel.iter().map(|e| e.get("code")).collect();
    Some(EmotePicker {
        channel_title: format!("{name}'s emotes"),
        channel: channel.iter().map(Emote::of).collect(),
        global: global
            .iter()
            .filter(|g| !codes.iter().any(|c| strict_eq(*c, g.get("code"))))
            .map(Emote::of)
            .collect(),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct AboutView {
    pub description: Vec<LinkPart>,
    /// "No description yet." instead.
    pub empty: bool,
    /// Title and address.
    pub links: Vec<(String, String)>,
    pub can_edit: bool,
}

/// PROTOCOL 2.9: plain text, its URLs linked.
pub fn about_view(model: &ChatModel) -> AboutView {
    let about = info_field(model, "about").filter(|a| a.truthy());
    let description = present(about, "description");
    AboutView {
        description: description.map_or_else(Vec::new, |d| link_parts(&d.to_js_string())),
        empty: description.is_none(),
        links: present(about, "links")
            .and_then(Json::as_array)
            .unwrap_or(&[])
            .iter()
            .map(|l| (dom_text(l.get("title")), tpl(l.get("url"))))
            .collect(),
        can_edit: model.you.as_ref().is_some_and(You::can_edit_about),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PollOption {
    pub id: Json,
    pub text: String,
    /// "votes · pct%" ("" while a quiz hides them).
    pub count: String,
    /// The bar's width in %.
    pub fill: f64,
    pub mine: bool,
    pub win: bool,
    pub right: bool,
    pub wrong: bool,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoardRow {
    pub rank: String,
    pub name: String,
    pub what: String,
    pub me: bool,
}

/// The quiz leaderboard.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardView {
    /// None: loading.
    pub rows: Option<Vec<BoardRow>>,
    /// The viewer's place when not among the rows.
    pub you: Option<String>,
    pub reset: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PollView {
    pub id: Json,
    pub quiz: bool,
    pub question: String,
    /// The head's time left or state, with the collapse arrow.
    pub sub: String,
    pub collapsed: bool,
    /// The collapsed card's one line.
    pub line: Option<String>,
    pub options: Vec<PollOption>,
    pub foot: String,
    /// A revealed quiz's first right guessers.
    pub winners: Option<String>,
    /// The viewer's result once revealed, and whether right.
    pub result: Option<(String, bool)>,
    pub end_now: bool,
    pub close_voting: bool,
    pub reveal: bool,
    pub cancel: bool,
    /// The leaderboard's link (a quiz).
    pub board_link: Option<&'static str>,
    pub board: Option<BoardView>,
}

fn plural(total: &Json, one: &str, many: &str) -> String {
    let n = if *total == Json::Num(1.0) { one } else { many };
    format!("{}{n}", total.to_js_string())
}

fn find_option<'a>(options: &'a [Json], id: Option<&Json>) -> Option<&'a Json> {
    options.iter().find(|o| strict_eq(o.get("id"), id))
}

fn percent(votes: f64, total: &Json) -> f64 {
    if total.truthy() {
        js_round(100.0 * votes / number(Some(total)))
    } else {
        0.0
    }
}

/// The poll or quiz card (PROTOCOL 2.3, 2.4); `server_now` for the time left.
pub fn poll_view(model: &ChatModel, state: &PanelState, server_now: f64) -> Option<PollView> {
    let p = model.poll.as_ref().filter(|p| p.truthy())?;
    let me = model.you_raw.as_ref();
    let you = model.you.as_ref();
    let moderator = you.is_some_and(You::can_moderate);
    let quiz = p.get("kind").and_then(Json::as_str) == Some("quiz");
    let status = p.get("status").and_then(Json::as_str);
    let options = list(p, "options");
    let total = present(Some(p), "totalVotes")
        .cloned()
        .unwrap_or(Json::Num(0.0));
    let my_vote = p.get("myVote");
    let voted = my_vote != Some(&Json::Null);
    let can_vote = truthy(present(me, "id")) && !truthy(me.and_then(|m| m.get("banned")));
    let left = || {
        let ends = present(Some(p), "endsAt").map_or(0.0, |e| number(Some(e)));
        format!("{} left", clock_text(ends - server_now))
    };
    let arrow = if state.poll_collapsed { " ▾" } else { " ▴" };
    let mine_option = find_option(options, my_vote);
    if !quiz {
        let active = status == Some("active");
        let sub = if active {
            left()
        } else if status == Some("cancelled") {
            "Cancelled".into()
        } else {
            "Ended".into()
        };
        let mut view = PollView {
            id: p.get("id").cloned().unwrap_or(Json::Null),
            quiz,
            question: dom_text(p.get("question")),
            sub: format!("{sub}{arrow}"),
            collapsed: state.poll_collapsed,
            line: None,
            options: Vec::new(),
            foot: String::new(),
            winners: None,
            result: None,
            end_now: false,
            close_voting: false,
            reveal: false,
            cancel: false,
            board_link: None,
            board: None,
        };
        if state.poll_collapsed {
            let lead = options.iter().fold(None::<&Json>, |a, o| match a {
                Some(a) if !greater(o.get("votes"), a.get("votes")) => Some(a),
                _ => Some(o),
            });
            let winner = p.get("winner").filter(|w| **w != Json::Null);
            view.line = Some(if let Some(mine) = mine_option {
                format!("You voted {}", tpl(mine.get("text")))
            } else if let (false, Some(w)) = (active, winner) {
                format!(
                    "Winner: {}",
                    tpl(find_option(options, Some(w)).and_then(|o| o.get("text")))
                )
            } else if let (Some(lead), true) = (lead, total.truthy()) {
                format!(
                    "Leading: {} · {} votes",
                    tpl(lead.get("text")),
                    total.to_js_string()
                )
            } else if active {
                "Tap to vote".into()
            } else {
                format!("{} votes", total.to_js_string())
            });
            return Some(view);
        }
        view.options = options
            .iter()
            .map(|o| {
                let pct = percent(number(o.get("votes")), &total);
                let mine = strict_eq(my_vote, o.get("id"));
                let win = !active && strict_eq(p.get("winner"), o.get("id"));
                PollOption {
                    id: o.get("id").cloned().unwrap_or(Json::Null),
                    text: format!(
                        "{}{}{}",
                        tpl(o.get("text")),
                        if mine { " ✓" } else { "" },
                        if win { " \u{1F3C6}" } else { "" }
                    ),
                    count: format!("{} · {}%", tpl(o.get("votes")), js_number(pct)),
                    fill: pct,
                    mine,
                    win,
                    right: false,
                    wrong: false,
                    enabled: active && !voted && can_vote,
                }
            })
            .collect();
        let state_text = if !active {
            ""
        } else if voted {
            " · your vote is final"
        } else if truthy(present(me, "id")) {
            ""
        } else {
            " · log in to vote"
        };
        view.foot = format!("{}{state_text}", plural(&total, " vote", " votes"));
        view.end_now = active && moderator;
        view.cancel = active && moderator;
        return Some(view);
    }
    let phase = quiz_phase(Some(p));
    let voting = phase == QuizPhase::Voting;
    let revealed = phase == QuizPhase::Revealed;
    let correct = p.get("correct");
    let result = model.quiz_result_of(p.get("id").unwrap_or(&Json::Null));
    let guessed = my_vote.is_some_and(|v| *v != Json::Null);
    let result_line = revealed
        .then(|| match result {
            Some(r) => {
                let points = r.get("points");
                let pts = format!(
                    "{} point{}",
                    tpl(points),
                    if points == Some(&Json::Num(1.0)) {
                        ""
                    } else {
                        "s"
                    }
                );
                let rank = tpl(r.get("rank"));
                Some(if truthy(r.get("correct")) {
                    format!("You got it! {pts} · #{rank}")
                } else {
                    format!("Not this time · {pts} · #{rank}")
                })
            }
            None if guessed => Some(
                if strict_eq(my_vote, correct) {
                    "You got it!"
                } else {
                    "Not this time."
                }
                .into(),
            ),
            None => None,
        })
        .flatten();
    let sub = match phase {
        QuizPhase::Voting => left(),
        QuizPhase::Closed => "Voting closed".into(),
        QuizPhase::Revealed => "Answer".into(),
        _ => "Cancelled".into(),
    };
    let mut view = PollView {
        id: p.get("id").cloned().unwrap_or(Json::Null),
        quiz,
        question: tpl(p.get("question")),
        sub: format!("{sub}{arrow}"),
        collapsed: state.poll_collapsed,
        line: None,
        options: Vec::new(),
        foot: String::new(),
        winners: None,
        result: None,
        end_now: false,
        close_voting: false,
        reveal: false,
        cancel: false,
        board_link: None,
        board: None,
    };
    if state.poll_collapsed {
        let right = revealed.then(|| find_option(options, correct)).flatten();
        view.line = Some(if revealed {
            format!(
                "Answer: {}{}",
                right.map_or_else(|| "?".into(), |o| tpl(o.get("text"))),
                result_line
                    .as_ref()
                    .map_or_else(String::new, |r| format!(" · {r}"))
            )
        } else if let Some(mine) = mine_option {
            format!("Your guess: {}", tpl(mine.get("text")))
        } else if voting {
            "Tap to guess".into()
        } else {
            format!("{} guesses", total.to_js_string())
        });
        return Some(view);
    }
    let counts = !(voting && truthy(p.get("hideVotes"))) && phase != QuizPhase::Cancelled;
    view.options = options
        .iter()
        .map(|o| {
            let votes = o.get("votes").and_then(Json::as_f64);
            let pct = match votes {
                Some(v) if counts => percent(v, &total),
                _ => 0.0,
            };
            let mine = strict_eq(my_vote, o.get("id"));
            let right = revealed && strict_eq(correct, o.get("id"));
            PollOption {
                id: o.get("id").cloned().unwrap_or(Json::Null),
                text: format!(
                    "{}{}{}",
                    if right { "✓ " } else { "" },
                    tpl(o.get("text")),
                    if mine { " · your guess" } else { "" }
                ),
                count: match votes {
                    Some(v) if counts => format!("{} · {}%", js_number(v), js_number(pct)),
                    _ => String::new(),
                },
                fill: if counts { pct } else { 0.0 },
                mine,
                win: false,
                right,
                wrong: revealed && mine && !right,
                enabled: voting && !voted && can_vote,
            }
        })
        .collect();
    let guesses = plural(&total, " guess", " guesses");
    view.foot = match phase {
        QuizPhase::Voting => format!(
            "{guesses}{}{}",
            if truthy(p.get("hideVotes")) {
                " · the votes show when voting closes"
            } else {
                ""
            },
            if guessed {
                " · your guess is final"
            } else if truthy(present(me, "id")) {
                ""
            } else {
                " · log in to guess"
            }
        ),
        QuizPhase::Closed => format!("{guesses} · waiting for the answer"),
        QuizPhase::Revealed => format!(
            "{} of {} got it",
            present(Some(p), "correctVotes").map_or_else(|| "0".into(), Json::to_js_string),
            total.to_js_string()
        ),
        _ => "This quiz was cancelled.".into(),
    };
    if revealed {
        let winners = present(Some(p), "winners")
            .and_then(Json::as_array)
            .unwrap_or(&[]);
        if !winners.is_empty() {
            let names: Vec<String> = winners
                .iter()
                .take(WINNERS_SHOWN)
                .map(|u| match u.get("name") {
                    None | Some(Json::Null) => String::new(),
                    Some(n) => n.to_js_string(),
                })
                .collect();
            let more = winners
                .len()
                .checked_sub(WINNERS_SHOWN)
                .filter(|n| *n > 0)
                .map_or_else(String::new, |n| format!(" +{n}"));
            view.winners = Some(format!("{}{more}", names.join(", ")));
        }
        view.result = result_line.map(|line| {
            let right = match result {
                Some(r) => truthy(r.get("correct")),
                None => strict_eq(my_vote, correct),
            };
            (line, right)
        });
    }
    let open = moderator && matches!(phase, QuizPhase::Voting | QuizPhase::Closed);
    view.close_voting = open && voting;
    view.reveal = open;
    view.cancel = open;
    view.board_link = (!state.board_refused).then_some(if state.show_board {
        "Hide the leaderboard"
    } else {
        "Leaderboard"
    });
    view.board = state.show_board.then(|| board_view(model));
    Some(view)
}

/// The quiz's reveal menu: each option's id and text.
pub fn reveal_options(model: &ChatModel) -> Vec<(Json, String)> {
    let Some(p) = model.poll.as_ref() else {
        return Vec::new();
    };
    list(p, "options")
        .iter()
        .map(|o| {
            (
                o.get("id").cloned().unwrap_or(Json::Null),
                dom_text(o.get("text")),
            )
        })
        .collect()
}

pub fn board_view(model: &ChatModel) -> BoardView {
    let me = model.you_raw.as_ref();
    let is_me = |e: &Json| {
        me.is_some()
            && present(Some(e), "user")
                .is_some_and(|u| strict_eq(u.get("id"), me.and_then(|m| m.get("id"))))
    };
    let reset = model.you.as_ref().is_some_and(You::can_edit_about);
    let Some(lb) = model.leaderboard.as_ref() else {
        return BoardView {
            rows: None,
            you: None,
            reset,
        };
    };
    let entries = list(lb, "entries");
    let rows = entries
        .iter()
        .enumerate()
        .map(|(k, e)| BoardRow {
            rank: (k + 1).to_string(),
            name: present(Some(e), "user").map_or_else(|| "?".into(), |u| dom_text(u.get("name"))),
            what: format!(
                "{} pt · {}/{}",
                tpl(e.get("points")),
                tpl(e.get("correct")),
                tpl(e.get("answered"))
            ),
            me: is_me(e),
        })
        .collect();
    let you = present(Some(lb), "you")
        .filter(|_| !entries.iter().any(is_me))
        .map(|y| format!("You: #{} · {} pt", tpl(y.get("rank")), tpl(y.get("points"))));
    BoardView {
        rows: Some(rows),
        you,
        reset,
    }
}

/// The poll form as filled in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PollForm {
    pub quiz: bool,
    pub question: String,
    /// Each option's text and whether it is the right answer.
    pub options: Vec<(String, bool)>,
    pub duration: String,
    pub hide_votes: bool,
    /// s after voting closes, -1 by hand.
    pub reveal: String,
}

/// createPoll's fields: PROTOCOL 2.4's automatic reveal (revealAt, server ms) needs the answer.
pub fn poll_fields(form: &PollForm, server_now: f64) -> Vec<(String, Json)> {
    let filled: Vec<&(String, bool)> = form
        .options
        .iter()
        .filter(|(t, _)| !js_trim(t).is_empty())
        .collect();
    let duration = bsr_shell_core::number::js_string_to_number(&form.duration);
    let mut fields = vec![
        ("question".to_owned(), Json::str(js_trim(&form.question))),
        (
            "options".to_owned(),
            Json::Arr(filled.iter().map(|(t, _)| Json::str(js_trim(t))).collect()),
        ),
        ("duration".to_owned(), Json::Num(duration)),
    ];
    if form.quiz {
        let pick = filled.iter().position(|(_, right)| *right);
        fields.push(("kind".into(), Json::str("quiz")));
        fields.push(("hideVotes".into(), Json::Bool(form.hide_votes)));
        if let Some(pick) = pick {
            fields.push(("correct".into(), Json::Num(pick as f64)));
            let after = bsr_shell_core::number::js_string_to_number(&form.reveal);
            if after >= 0.0 {
                fields.push((
                    "revealAt".into(),
                    Json::Num(js_round(server_now + (duration + after) * 1000.0)),
                ));
            }
        }
    }
    fields
}

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub name: String,
    pub what: String,
    pub action: Option<(&'static str, ChannelCommand)>,
}

/// The moderators and VIPs, then the timeouts and bans (`modList`'s answer).
#[derive(Clone, Debug, PartialEq)]
pub struct People {
    pub team: Vec<Person>,
    pub punished: Vec<Person>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModDrawer {
    /// The chat settings' switches: label, key, on.
    pub toggles: Vec<(&'static str, &'static str, bool)>,
    /// The slow mode's slider value and label.
    pub slow: (String, String),
    pub poll_label: &'static str,
    pub poll_enabled: bool,
    pub people: Option<People>,
    pub log: Vec<String>,
}

/// The slow mode slider's label for its value.
pub fn slow_label(value: &str) -> String {
    if value == "0" {
        "off".into()
    } else {
        format!("{value} s")
    }
}

fn person_name(user: Option<&Json>) -> String {
    match user.filter(|u| u.truthy()) {
        Some(u) => dom_text(u.get("name")),
        None => "?".into(),
    }
}

/// `server_now` for the timeouts left and the log's ages.
pub fn mod_drawer(
    model: &ChatModel,
    mod_list: Option<&Json>,
    mod_log: &[Json],
    server_now: f64,
) -> ModDrawer {
    let s = &model.settings;
    let on = |k: &str| truthy(s.get(k));
    let mut toggles = vec![
        ("Chat on", "enabled", on("enabled")),
        ("Friends only", "friendsOnly", on("friendsOnly")),
        ("Supporters only", "supportersOnly", on("supportersOnly")),
        ("Links allowed", "linksAllowed", on("linksAllowed")),
    ];
    if model.has("emotes") {
        toggles.push(("Emotes only", "emoteOnly", on("emoteOnly")));
    }
    let slow = present(Some(s), "slowMode");
    let roles = model.you.as_ref().is_some_and(You::can_set_roles);
    let people = mod_list.filter(|m| m.truthy()).map(|ml| {
        let team = list(ml, "moderators")
            .iter()
            .chain(list(ml, "vips"))
            .map(|u| Person {
                name: person_name(Some(u)),
                what: if u.get("role").and_then(Json::as_str) == Some("vip") {
                    "VIP"
                } else {
                    "Moderator"
                }
                .into(),
                action: roles.then(|| {
                    (
                        "Remove",
                        ChannelCommand::new(
                            "setRole",
                            vec![user_id_field(u), ("role", Some(Json::str("viewer")))],
                        ),
                    )
                }),
            })
            .collect();
        let reason = |e: &Json| {
            present(Some(e), "reason")
                .map_or_else(String::new, |r| format!(" · {}", r.to_js_string()))
        };
        let lift = |action: &'static str, e: &Json| {
            ChannelCommand::new(
                action,
                vec![("userId", e.get("user").and_then(|u| u.get("id")).cloned())],
            )
        };
        let punished = list(ml, "timeouts")
            .iter()
            .map(|t| Person {
                name: person_name(t.get("user")),
                what: format!(
                    "Timed out {}{}",
                    clock_text(number(t.get("until")) - server_now),
                    reason(t)
                ),
                action: Some(("Lift", lift("untimeout", t))),
            })
            .chain(list(ml, "bans").iter().map(|b| Person {
                name: person_name(b.get("user")),
                what: format!("Banned{}", reason(b)),
                action: Some(("Unban", lift("unban", b))),
            }))
            .collect();
        People { team, punished }
    });
    let poll_active = model
        .poll
        .as_ref()
        .and_then(|p| p.get("status"))
        .and_then(Json::as_str)
        == Some("active");
    ModDrawer {
        toggles,
        slow: (
            slow.map_or_else(|| "0".into(), Json::to_js_string),
            slow.map_or_else(|| "off".into(), |v| format!("{} s", v.to_js_string())),
        ),
        poll_label: if model.has("quiz") {
            "New poll / quiz"
        } else {
            "New poll"
        },
        poll_enabled: !poll_active,
        people,
        log: mod_log
            .iter()
            .take(MOD_LOG_SHOWN)
            .map(|e| log_text(e, server_now))
            .collect(),
    }
}

/// A modLog event's entry first, the log kept to its length.
pub fn mod_log_push(log: &mut Vec<Json>, entry: Json) {
    log.insert(0, entry);
    log.truncate(MOD_LOG_KEPT);
}
