//! The live chat's state (PROTOCOL 2): messages in seq order, pinned message, settings, poll, viewer, queue.

pub mod compose;
mod message;
pub mod panel;
pub mod parts;
pub mod queue;
pub mod texts;
pub mod tools;

use bsr_shell_core::json::{self, Json};

use message::{list, number};
pub use message::{
    mentions_you, replies_to_you, CantChat, ChatMessage, ChatUser, Emote, EmoteRange, MentionRange,
    ReplyTo, Role, You,
};
pub use parts::{link_parts, message_parts, text_parts, EmoteIndex, LinkPart, Part, Reader};

pub const MAX_MESSAGES: usize = 500;
pub const MAX_TEXT: usize = 500;
const FIRST_HISTORY: f64 = 50.0;
const CATCH_UP_HISTORY: f64 = 100.0;

#[derive(Clone, Debug, PartialEq)]
pub enum HistoryRequest {
    First { limit: f64 },
    After { after_seq: f64, limit: f64 },
}

impl HistoryRequest {
    /// The command's fields.
    pub fn fields(&self) -> Vec<(String, Json)> {
        match *self {
            HistoryRequest::First { limit } => vec![("limit".into(), Json::Num(limit))],
            HistoryRequest::After { after_seq, limit } => vec![
                ("afterSeq".into(), Json::Num(after_seq)),
                ("limit".into(), Json::Num(limit)),
            ],
        }
    }
}

/// Watching back a recording: its messages up to the song time, and how many came later.
pub struct Visible<'a> {
    pub list: Vec<&'a ChatMessage>,
    pub later: usize,
}

#[derive(Clone, Debug)]
pub struct ChatModel {
    pub messages: Vec<ChatMessage>,
    pub settings: Json,
    pub pinned: Option<ChatMessage>,
    pub poll: Option<Json>,
    pub you: Option<You>,
    /// The viewer as the server sent them.
    pub you_raw: Option<Json>,
    pub has_more: bool,
    pub last_seq: f64,
    /// Bumped on every change.
    pub version: u64,
    pub features: Vec<String>,
    /// The channel's info: about, commands, emotes, globalEmotes, requests (None until fetched).
    pub info: Option<Json>,
    pub info_version: Option<f64>,
    pub emotes: EmoteIndex,
    /// The request queue: enabled, open, current, items, history, totalDuration.
    pub queue: Option<Json>,
    /// The viewer's own quiz results by poll id, in the order they came.
    pub quiz_results: Vec<(Json, Json)>,
    pub leaderboard: Option<Json>,
}

impl Default for ChatModel {
    fn default() -> ChatModel {
        let settings = Json::Obj(vec![
            ("enabled".into(), Json::Bool(true)),
            ("slowMode".into(), Json::Num(0.0)),
            ("friendsOnly".into(), Json::Bool(false)),
            ("supportersOnly".into(), Json::Bool(false)),
            ("linksAllowed".into(), Json::Bool(false)),
        ]);
        ChatModel {
            messages: Vec::new(),
            settings,
            pinned: None,
            poll: None,
            you: None,
            you_raw: None,
            has_more: false,
            last_seq: 0.0,
            version: 0,
            features: Vec::new(),
            info: None,
            info_version: None,
            emotes: EmoteIndex::default(),
            queue: None,
            quiz_results: Vec::new(),
            leaderboard: None,
        }
    }
}

/// `value[key]` when JavaScript reads it as present, else `fallback`.
fn truthy_or(value: &Json, key: &str, fallback: Json) -> Json {
    value
        .get(key)
        .filter(|v| v.truthy())
        .cloned()
        .unwrap_or(fallback)
}

fn merge(into: &mut Json, from: Option<&Json>) {
    let (Json::Obj(target), Some(Json::Obj(source))) = (into, from) else {
        return;
    };
    for (k, v) in source {
        json::obj_set(target, k, v.clone());
    }
}

impl ChatModel {
    /// The join's state. `fresh`: another server epoch (the history is gone). True when the channel's info must be
    /// fetched (its version differs from the copy held: PROTOCOL 2.9).
    pub fn state(&mut self, msg: &Json, fresh: bool) -> bool {
        if fresh {
            self.messages.clear();
            self.last_seq = 0.0;
        }
        let chat = msg.get("chat").filter(|c| c.truthy());
        merge(
            &mut self.settings,
            chat.and_then(|c| c.get("settings")).filter(|s| s.truthy()),
        );
        self.pinned = chat
            .and_then(|c| c.get("pinned"))
            .filter(|p| p.truthy())
            .map(ChatMessage::of);
        self.poll = chat
            .and_then(|c| c.get("poll"))
            .filter(|p| p.truthy())
            .cloned();
        self.you_raw = msg.get("you").filter(|y| y.truthy()).cloned();
        self.you = self.you_raw.as_ref().map(You::of);
        self.features = list(msg, "features")
            .iter()
            .filter_map(|f| f.as_str().map(str::to_owned))
            .collect();
        self.version += 1;
        let channel_info_version = msg
            .get("channel")
            .filter(|channel| channel.truthy())
            .and_then(|channel| number(channel, "infoVersion"));
        channel_info_version.is_some_and(|version| Some(version) != self.info_version)
    }

    /// A v2.1 feature: "quiz", "requests", "commands", "emotes", "about", "upNext", "mentions".
    pub fn has(&self, feature: &str) -> bool {
        self.features.iter().any(|f| f == feature)
    }

    /// A `channelInfo` reply or event.
    pub fn set_info(&mut self, info: &Json) {
        if !info.truthy() {
            return;
        }
        let about = Json::Obj(vec![
            ("description".into(), Json::str("")),
            ("links".into(), Json::Arr(Vec::new())),
        ]);
        let normalized = Json::Obj(vec![
            ("about".into(), truthy_or(info, "about", about)),
            (
                "commands".into(),
                truthy_or(info, "commands", Json::Arr(Vec::new())),
            ),
            (
                "emotes".into(),
                truthy_or(info, "emotes", Json::Arr(Vec::new())),
            ),
            (
                "globalEmotes".into(),
                truthy_or(info, "globalEmotes", Json::Arr(Vec::new())),
            ),
            ("requests".into(), truthy_or(info, "requests", Json::Null)),
        ]);
        let emotes =
            |key: &str| -> Vec<Emote> { list(&normalized, key).iter().map(Emote::of).collect() };
        self.emotes = EmoteIndex::new(&emotes("globalEmotes"), &emotes("emotes"));
        self.info = Some(normalized);
        if let Some(version) = number(info, "version") {
            self.info_version = Some(version);
        }
        self.version += 1;
    }

    /// A `queue` reply or event.
    pub fn set_queue(&mut self, queue: Option<&Json>) {
        self.queue = queue.filter(|queue| queue.truthy()).map(|queue| {
            let flag = |key: &str| Json::Bool(queue.get(key).is_some_and(Json::truthy));
            Json::Obj(vec![
                ("enabled".into(), flag("enabled")),
                ("open".into(), flag("open")),
                ("current".into(), truthy_or(queue, "current", Json::Null)),
                (
                    "items".into(),
                    truthy_or(queue, "items", Json::Arr(Vec::new())),
                ),
                (
                    "history".into(),
                    truthy_or(queue, "history", Json::Arr(Vec::new())),
                ),
                (
                    "totalDuration".into(),
                    truthy_or(queue, "totalDuration", Json::Num(0.0)),
                ),
            ])
        });
        self.version += 1;
    }

    /// The viewer's own, on a reveal.
    pub fn quiz_result(&mut self, result: &Json) {
        let Some(poll_id) = result.get("pollId").filter(|p| p.truthy()) else {
            return;
        };
        match self.quiz_results.iter_mut().find(|(id, _)| id == poll_id) {
            Some(entry) => entry.1 = result.clone(),
            None => self.quiz_results.push((poll_id.clone(), result.clone())),
        }
        self.version += 1;
    }

    pub fn quiz_result_of(&self, poll_id: &Json) -> Option<&Json> {
        self.quiz_results
            .iter()
            .find(|(id, _)| id == poll_id)
            .map(|(_, r)| r)
    }

    pub fn set_leaderboard(&mut self, leaderboard: Option<&Json>) {
        self.leaderboard =
            leaderboard
                .filter(|leaderboard| leaderboard.truthy())
                .map(|leaderboard| {
                    Json::Obj(vec![
                        (
                            "entries".into(),
                            truthy_or(leaderboard, "entries", Json::Arr(Vec::new())),
                        ),
                        ("you".into(), truthy_or(leaderboard, "you", Json::Null)),
                    ])
                });
        self.version += 1;
    }

    /// The viewer's requests waiting in the queue.
    pub fn my_requests(&self) -> Vec<&Json> {
        let (Some(queue), Some(id)) =
            (&self.queue, self.you.as_ref().and_then(|y| y.id.as_deref()))
        else {
            return Vec::new();
        };
        list(queue, "items")
            .iter()
            .filter(|item| {
                item.get("requestedBy")
                    .filter(|requester| requester.truthy())
                    .and_then(|requester| requester.get("id"))
                    .and_then(Json::as_str)
                    == Some(id)
            })
            .collect()
    }

    /// The last page on a first join, what came after last_seq on a reconnect.
    pub fn history_request(&self) -> HistoryRequest {
        if self.last_seq > 0.0 {
            HistoryRequest::After {
                after_seq: self.last_seq,
                limit: CATCH_UP_HISTORY,
            }
        } else {
            HistoryRequest::First {
                limit: FIRST_HISTORY,
            }
        }
    }

    /// chatHistory: merged in by id, in seq order.
    pub fn history(&mut self, msg: &Json) {
        for message in list(msg, "messages") {
            self.insert(ChatMessage::of(message));
        }
        if self.last_seq == 0.0 {
            self.has_more = msg.get("hasMore").is_some_and(Json::truthy);
        }
        self.trim();
        self.version += 1;
    }

    pub fn add(&mut self, message: &Json) -> bool {
        if !message.get("id").is_some_and(Json::truthy) {
            return false;
        }
        let added = self.insert(ChatMessage::of(message));
        self.trim();
        self.version += 1;
        added
    }

    fn insert(&mut self, message: ChatMessage) -> bool {
        if self.messages.iter().any(|held| held.id == message.id) {
            return false;
        }
        let mut k = self.messages.len();
        while k > 0 && self.messages[k - 1].order > message.order {
            k -= 1;
        }
        if let Some(seq) = message.seq {
            self.last_seq = self.last_seq.max(seq);
        }
        self.messages.insert(k, message);
        true
    }

    fn trim(&mut self) {
        let over = self.messages.len().saturating_sub(MAX_MESSAGES);
        self.messages.drain(..over);
    }

    fn remove(&mut self, gone: impl Fn(&ChatMessage) -> bool) -> usize {
        let before = self.messages.len();
        self.messages.retain(|m| !gone(m));
        let removed = before - self.messages.len();
        if removed > 0 {
            self.version += 1;
        }
        removed
    }

    /// A deleted pinned message: the server sends `pinned` null too.
    pub fn deleted(&mut self, message_id: &Json) -> usize {
        self.remove(|m| &m.id == message_id)
    }

    pub fn user_cleared(&mut self, user_id: &Json) -> usize {
        let id = user_id.to_js_string();
        self.remove(|m| m.user.as_ref().is_some_and(|u| u.id == id))
    }

    pub fn cleared(&mut self) -> usize {
        self.pinned = None;
        self.remove(|_| true)
    }

    pub fn set_pinned(&mut self, message: Option<&Json>) {
        self.pinned = message.filter(|m| m.truthy()).map(ChatMessage::of);
        self.version += 1;
    }

    pub fn set_settings(&mut self, settings: Option<&Json>) {
        merge(&mut self.settings, settings);
        self.version += 1;
    }

    pub fn set_you(&mut self, you: Option<&Json>) {
        self.you_raw = you.filter(|y| y.truthy()).cloned();
        self.you = self.you_raw.as_ref().map(You::of);
        self.version += 1;
    }

    /// The viewer's vote is kept for the same poll (a poll of the join's state without one keeps none: undefined).
    pub fn set_poll(&mut self, poll: Option<&Json>) {
        let poll = poll.filter(|p| p.truthy());
        let mine = match (&self.poll, poll) {
            (Some(old), Some(p)) if old.get("id") == p.get("id") => old.get("myVote").cloned(),
            _ => Some(Json::Null),
        };
        self.poll = poll.map(|p| {
            let mut p = p.clone();
            let vote = p.get("myVote").filter(|v| **v != Json::Null).cloned();
            if let Json::Obj(fields) = &mut p {
                match vote.or(mine) {
                    Some(vote) => json::obj_set(fields, "myVote", vote),
                    None => {
                        json::obj_remove(fields, "myVote");
                    }
                }
            }
            p
        });
        self.version += 1;
    }

    pub fn voted(&mut self, poll_id: &Json, option: &Json) {
        if let Some(Json::Obj(fields)) = &mut self.poll {
            if json::obj_get(fields, "id") == Some(poll_id) {
                json::obj_set(fields, "myVote", option.clone());
                self.version += 1;
            }
        }
    }

    /// Live: every message. Watching back `recording_id` at song time `t`: its messages up to t, and how many came
    /// later.
    pub fn visible(&self, back: Option<(&Json, f64)>) -> Visible<'_> {
        let Some((recording_id, song_time)) = back else {
            return Visible {
                list: self.messages.iter().collect(),
                later: 0,
            };
        };
        let recorded: Vec<&ChatMessage> = self
            .messages
            .iter()
            .filter(|m| &m.recording_id == recording_id && m.song_time.is_some())
            .collect();
        let list: Vec<&ChatMessage> = recorded
            .iter()
            .copied()
            .filter(|m| m.song_time.is_some_and(|s| s <= song_time))
            .collect();
        // later: that recording's messages past song_time, and every message after its last one
        let last_seq = recorded.last().map_or(f64::INFINITY, |m| m.order);
        let after = self.messages.iter().filter(|m| m.order > last_seq).count();
        Visible {
            later: recorded.len() - list.len() + after,
            list,
        }
    }

    /// The timeline's chat marks.
    pub fn marks(&self, recording_id: &Json) -> Vec<f64> {
        self.messages
            .iter()
            .filter(|m| &m.recording_id == recording_id)
            .filter_map(|m| m.song_time)
            .collect()
    }

    pub fn setting(&self, key: &str) -> Option<&Json> {
        self.settings.get(key)
    }
}
