//! The chat panel as the UI draws it: its head and tabs, the chat's modes, the pinned message, the messages (names,
//! badges, mentions, emotes, links, what the viewer may do with each), the composer's state and its lists.

use std::sync::Arc;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{is_js_whitespace, js_number};
use bsr_shell_live::chat::texts::{cant_chat_text, error_text, ChatError};
use bsr_shell_live::chat::{
    link_parts, mentions_you, message_parts, replies_to_you, ChatMessage, ChatUser, Emote,
    LinkPart, Part, Reader, Role, You,
};
use bsr_shell_live::view::clock_text;

use super::actions::ChatTab;
use super::panel_drawer::ModDrawer;
use super::panel_poll::PollCard;
use super::panel_tabs::{AboutTab, QueueTab};
use super::{wall_ms, LiveKind};
use crate::app::App;

const MAX_DRAWN_MESSAGES: usize = 200;
const SUPPORTER_BADGES: [&str; 4] = ["tipper", "supporter", "sponsor", "booster"];

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Piece {
    Text(String),
    Link(String),
    Mention {
        name: String,
        me: bool,
    },
    Emote {
        code: String,
        url: String,
    },
    /// A command's word (PROTOCOL 2.5).
    Command(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NameColor {
    Viewer,
    Caster,
    Moderator,
    Vip,
    Bot,
}

/// What the viewer may do with a message.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct MessageActions {
    pub(crate) reply: bool,
    pub(crate) pin: bool,
    pub(crate) delete: bool,
    /// Time out and ban its writer.
    pub(crate) punish: bool,
}

impl MessageActions {
    pub(crate) fn any(self) -> bool {
        self.reply || self.pin || self.delete || self.punish
    }
}

#[derive(Clone, Debug)]
pub(crate) struct MessageLine {
    pub(crate) id: Json,
    /// The reply's line ("↩ to you" first when to the viewer), or "@ mentions you".
    pub(crate) above: Option<(Option<&'static str>, String)>,
    pub(crate) time: Option<String>,
    pub(crate) bot: bool,
    pub(crate) badge: Option<(&'static str, NameColor)>,
    pub(crate) supporter: bool,
    pub(crate) name: String,
    pub(crate) color: NameColor,
    pub(crate) pieces: Vec<Piece>,
    pub(crate) mine: bool,
    pub(crate) mention: bool,
    pub(crate) reply_to_you: bool,
    pub(crate) user: ChatUser,
    pub(crate) text: String,
    pub(crate) actions: MessageActions,
}

#[derive(Clone, Debug)]
pub(crate) struct Pinned {
    pub(crate) user: String,
    pub(crate) pieces: Vec<Piece>,
    pub(crate) unpin: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Composer {
    /// Guests read: the login line instead.
    pub(crate) guest: bool,
    /// Why the viewer can't chat (the input's placeholder, disabled).
    pub(crate) blocked: Option<String>,
    pub(crate) sending: bool,
    pub(crate) error: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct Chatter {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) avatar: String,
    pub(crate) badge: Option<(&'static str, NameColor)>,
    pub(crate) online: bool,
}

/// The emote picker: the channel's emotes, then the global ones a channel emote doesn't hide.
#[derive(Clone, Debug)]
pub(crate) struct EmotePicker {
    pub(crate) channel_title: String,
    pub(crate) channel: Vec<Emote>,
    pub(crate) global: Vec<Emote>,
}

#[derive(Clone, Debug)]
pub(crate) struct ChatPanel {
    pub(crate) name: String,
    pub(crate) avatar: String,
    pub(crate) sub: String,
    pub(crate) moderator: bool,
    pub(crate) mod_open: bool,
    pub(crate) tab: ChatTab,
    /// The Queue tab's label while requests are on.
    pub(crate) queue_tab: Option<String>,
    pub(crate) about_tab: bool,
    pub(crate) modes: Vec<String>,
    pub(crate) pinned: Option<Pinned>,
    pub(crate) poll: Option<PollCard>,
    pub(crate) messages: Vec<MessageLine>,
    pub(crate) empty: &'static str,
    pub(crate) new_bar: Option<String>,
    pub(crate) following: bool,
    pub(crate) composer: Composer,
    /// The channel's commands for the `!` dropdown.
    pub(crate) commands: Option<Arc<Vec<Json>>>,
    pub(crate) mentions: bool,
    pub(crate) chatters: Vec<Chatter>,
    pub(crate) emotes: Option<EmotePicker>,
    pub(crate) you: Option<You>,
    pub(crate) outcomes: Vec<(u64, Result<(), ChatError>)>,
    pub(crate) queue: Option<QueueTab>,
    pub(crate) about: Option<AboutTab>,
    pub(crate) drawer: Option<ModDrawer>,
    pub(crate) server_now: f64,
}

pub(super) fn linked(text: &str, out: &mut Vec<Piece>) {
    for p in link_parts(text) {
        out.push(match p {
            LinkPart::Text(t) => Piece::Text(t),
            LinkPart::Link(l) => Piece::Link(l),
        });
    }
}

/// Mentions, emotes, a command's word marked and http(s) links as links.
fn pieces(m: &ChatMessage, reader: Reader) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut first = m.command;
    for part in message_parts(m, reader) {
        match part {
            Part::Mention { name, me, .. } => out.push(Piece::Mention { name, me }),
            Part::Emote(e) => out.push(Piece::Emote {
                code: e.code,
                url: e.url,
            }),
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

pub(crate) fn role_badge(role: Option<Role>) -> Option<(&'static str, NameColor)> {
    match role? {
        Role::Broadcaster => Some(("★", NameColor::Caster)),
        Role::Moderator => Some(("MOD", NameColor::Moderator)),
        Role::Vip => Some(("VIP", NameColor::Vip)),
        _ => None,
    }
}

fn message_line(m: &ChatMessage, reader: Reader, you: Option<&You>) -> MessageLine {
    let reply_to_you = replies_to_you(m, you);
    let mention = !reply_to_you && mentions_you(m, you);
    let above = match &m.reply_to {
        Some(r) => Some((
            reply_to_you.then_some("↩ to you"),
            format!("{}: {}", r.user_name, r.text),
        )),
        None if mention => Some((None, "@ mentions you".into())),
        None => None,
    };
    let user = m.user.clone().unwrap_or(ChatUser {
        id: String::new(),
        name: String::new(),
        avatar: String::new(),
        role: None,
        admin: false,
        badges: Vec::new(),
    });
    let badge = role_badge(user.role);
    let color = if m.bot {
        NameColor::Bot
    } else {
        badge.map_or(NameColor::Viewer, |b| b.1)
    };
    let you_id = you.and_then(|y| y.id.as_deref());
    let moderator = you.is_some_and(You::can_moderate);
    let outranked = you.is_some_and(|y| y.outranks(&user));
    let actions = MessageActions {
        reply: you.is_some_and(|y| y.id.is_some() && y.can_chat),
        pin: moderator,
        delete: moderator && (you_id == Some(user.id.as_str()) || outranked),
        punish: moderator && outranked && !m.bot,
    };
    MessageLine {
        id: m.id.clone(),
        above,
        time: m.song_time.map(|s| clock_text(s * 1000.0)),
        bot: m.bot,
        badge,
        supporter: user
            .badges
            .iter()
            .any(|b| SUPPORTER_BADGES.contains(&b.as_str())),
        name: user.label().to_owned(),
        color,
        pieces: pieces(m, reader),
        mine: you_id.is_some_and(|id| id == user.id),
        mention,
        reply_to_you,
        text: m.text.clone(),
        user,
        actions,
    }
}

impl App {
    /// `t`: the song's time.
    pub(super) fn live_chat_panel(&self, t: f64) -> Option<ChatPanel> {
        let now = wall_ms();
        let live = self.live.as_ref()?;
        let l = self.live_load(false);
        let back = l.filter(|l| l.kind == LiveKind::Map && !live.following);
        let chat = &live.chat;
        let model = &chat.model;
        let you = model.you.as_ref();
        let you_id = you.and_then(|y| y.id.as_deref());
        let reader = Reader {
            you_id,
            you_name: you.and_then(|y| y.name.as_deref()),
            emotes: Some(&model.emotes),
        };
        let name = live.name();
        let moderator = you.is_some_and(You::can_moderate);
        let viewers = live
            .channel
            .as_ref()
            .and_then(|c| c.get("viewers"))
            .and_then(Json::as_f64)
            .map_or(String::new(), |v| format!(" · {} watching", js_number(v)));
        let sub = if back.is_some() {
            format!("Chat at {} of this map", clock_text(t * 1000.0))
        } else if moderator {
            format!("You moderate this chat{viewers}")
        } else {
            let doing = match live.activity().as_deref() {
                Some("map") => "Playing",
                Some("menu") => "In the menu",
                _ => "Offline",
            };
            format!("{doing}{viewers}")
        };
        let info = model.info.as_ref();
        let queue = model.queue.as_ref();
        let requests_enabled = info
            .and_then(|i| i.get("requests"))
            .and_then(|r| r.get("enabled"))
            .is_some_and(Json::truthy)
            || queue
                .and_then(|q| q.get("enabled"))
                .is_some_and(Json::truthy);
        let queue_on = model.has("requests") && !chat.queue_refused && requests_enabled;
        let about = info.and_then(|i| i.get("about"));
        let described = about.is_some_and(|a| {
            a.get("description").is_some_and(Json::truthy)
                || a.get("links")
                    .and_then(Json::as_array)
                    .is_some_and(|l| !l.is_empty())
        });
        let can_edit_about = you.is_some_and(You::can_edit_about);
        let about_on = model.has("about") && (described || can_edit_about);
        let tab = match chat.tab {
            ChatTab::Queue if !queue_on => ChatTab::Chat,
            ChatTab::About if !about_on => ChatTab::Chat,
            tab => tab,
        };
        let waiting = queue
            .and_then(|q| q.get("items"))
            .and_then(Json::as_array)
            .map_or(0, <[Json]>::len);
        let queue_tab = queue_on.then(|| {
            if waiting > 0 {
                format!("Queue · {waiting}")
            } else {
                "Queue".into()
            }
        });
        let setting = |k: &str| model.setting(k).cloned().unwrap_or(Json::Null);
        let mut modes = Vec::new();
        if !setting("enabled").truthy() {
            modes.push("Chat off".to_owned());
        }
        let slow = setting("slowMode").as_f64().unwrap_or(0.0);
        if slow > 0.0 {
            modes.push(format!("Slow mode {} s", js_number(slow)));
        }
        for (key, label) in [
            ("friendsOnly", "Friends only"),
            ("supportersOnly", "Supporters only"),
            ("emoteOnly", "Emotes only"),
        ] {
            if setting(key).truthy() {
                modes.push(label.to_owned());
            }
        }
        if !setting("linksAllowed").truthy() {
            modes.push("No links".to_owned());
        }
        let visible = model.visible(back.map(|l| (&l.recording_id, t)));
        let skip = visible.list.len().saturating_sub(MAX_DRAWN_MESSAGES);
        let messages: Vec<MessageLine> = visible.list[skip..]
            .iter()
            .map(|m| message_line(m, reader, you))
            .collect();
        let pending = if back.is_some() {
            visible.later
        } else {
            chat.unread
        };
        let plural =
            |n: usize, one: &'static str, many: &'static str| if n == 1 { one } else { many };
        let new_bar = (pending > 0).then(|| {
            if back.is_some() {
                format!(
                    "{pending} {} · Go live",
                    plural(pending, "newer message", "newer messages")
                )
            } else {
                format!(
                    "{pending} {}",
                    plural(pending, "new message", "new messages")
                )
            }
        });
        let composer = Composer {
            guest: you_id.is_none(),
            blocked: cant_chat_text(you, &name, now),
            sending: chat.sending,
            error: chat.live_error(now).map(|shown| match shown.until {
                Some(until) => {
                    let left = ((until - now) / 1000.0).ceil().max(0.0);
                    let e = ChatError {
                        retry_after: (left > 0.0).then_some(left),
                        ..shown.error.clone()
                    };
                    error_text(&e, &name)
                }
                None => error_text(&shown.error, &name),
            }),
        };
        let emotes = info
            .filter(|_| model.has("emotes"))
            .map(|i| {
                let list = |k: &str| -> Vec<Emote> {
                    i.get(k)
                        .and_then(Json::as_array)
                        .unwrap_or(&[])
                        .iter()
                        .map(Emote::of)
                        .collect()
                };
                let channel = list("emotes");
                let global = list("globalEmotes")
                    .into_iter()
                    .filter(|g| !channel.iter().any(|c| c.code == g.code))
                    .collect();
                EmotePicker {
                    channel_title: format!("{name}'s emotes"),
                    channel,
                    global,
                }
            })
            .filter(|p| !p.channel.is_empty() || !p.global.is_empty());
        let chatters = chat
            .mentions
            .items
            .iter()
            .map(|u| {
                let user = ChatUser::of(u);
                Chatter {
                    badge: role_badge(user.role),
                    online: u.get("online").is_some_and(Json::truthy),
                    id: user.id,
                    name: user.name,
                    avatar: user.avatar,
                }
            })
            .collect();
        Some(ChatPanel {
            avatar: live
                .channel_text("avatar")
                .or_else(|| live.profile.avatar.clone())
                .unwrap_or_default(),
            sub,
            moderator,
            mod_open: chat.mod_open && moderator,
            tab,
            queue_tab,
            about_tab: about_on,
            modes,
            pinned: model.pinned.as_ref().map(|p| Pinned {
                user: p
                    .user
                    .as_ref()
                    .map_or(String::new(), |u| format!("{}: ", u.name)),
                pieces: pieces(p, reader),
                unpin: moderator,
            }),
            poll: self.live_poll_card(),
            empty: if back.is_some() {
                "No messages at this point of the map."
            } else {
                "No messages yet. Say hi!"
            },
            messages,
            new_bar,
            following: live.following,
            composer,
            commands: info
                .filter(|_| model.has("commands"))
                .and_then(|i| i.get("commands"))
                .and_then(Json::as_array)
                .map(|c| Arc::new(c.to_vec())),
            mentions: model.has("mentions"),
            chatters,
            emotes,
            you: you.cloned(),
            outcomes: chat.outcomes.iter().cloned().collect(),
            queue: (tab == ChatTab::Queue).then(|| self.live_queue_tab()),
            about: (tab == ChatTab::About).then(|| self.live_about_tab()),
            drawer: (chat.mod_open && moderator).then(|| self.live_mod_drawer()),
            server_now: live.server_now(),
            name,
        })
    }
}
