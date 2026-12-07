use bsr_shell_core::json::Json;
use bsr_shell_live::chat::compose::{self, ComposeKind};
use bsr_shell_live::chat::parts::{self, EmoteIndex, LinkPart, Part};
use bsr_shell_live::chat::texts::{self, ChatError};
use bsr_shell_live::chat::tools::{self, CommandForm};
use bsr_shell_live::chat::{
    mentions_you as message_mentions_you, replies_to_you as message_replies_to_you, ChatMessage,
    ChatModel, ChatUser, Emote, Reader, You, MAX_MESSAGES, MAX_TEXT,
};
use wasm_bindgen::prelude::*;

use crate::{fields, object, optional_number, optional_text, parse, present, text};

pub(crate) fn you_of(you: &Json) -> Option<You> {
    you.truthy().then(|| You::of(you))
}

pub(crate) fn emote_json(emote: &Emote) -> Json {
    emote.raw.clone()
}

pub(crate) fn part_json(part: &Part) -> Json {
    match part {
        Part::Text(t) => object([("text", Json::str(t))]),
        Part::Mention { user_id, name, me } => object([
            (
                "mention",
                object([
                    ("userId", optional_text(user_id.as_deref())),
                    ("name", Json::str(name)),
                ]),
            ),
            ("me", Json::Bool(*me)),
        ]),
        Part::Emote(e) => object([("emote", emote_json(e))]),
    }
}

pub(crate) fn link_part_json(part: &LinkPart) -> Json {
    match part {
        LinkPart::Text(t) => object([("text", Json::str(t))]),
        LinkPart::Link(l) => object([("link", Json::str(l))]),
    }
}

#[wasm_bindgen]
pub fn chat_tables() -> String {
    object([
        ("MAX_MESSAGES", Json::Num(MAX_MESSAGES as f64)),
        ("MAX_TEXT", Json::Num(MAX_TEXT as f64)),
        ("EMOTE_TYPES", crate::texts(&tools::EMOTE_TYPES)),
        ("MAX_EMOTE_BYTES", Json::Num(tools::MAX_EMOTE_BYTES as f64)),
        (
            "ROLES",
            Json::Arr(
                tools::ROLES
                    .iter()
                    .map(|(v, l)| crate::texts(&[v, l]))
                    .collect(),
            ),
        ),
        (
            "MAX_DURATIONS",
            Json::Arr(
                tools::MAX_DURATIONS
                    .iter()
                    .map(|(v, l)| Json::Arr(vec![Json::Num(*v), text(l)]))
                    .collect(),
            ),
        ),
        ("MAX_ABOUT_LINKS", Json::Num(tools::MAX_ABOUT_LINKS as f64)),
        ("CODE_RULE", text(tools::CODE_RULE)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn rank_of(user: &str) -> u8 {
    present(parse(user)).map_or(0, |u| ChatUser::of(&u).rank())
}

#[wasm_bindgen]
pub fn you_rank(you: &str) -> u8 {
    you_of(&parse(you)).map_or(0, |y| y.rank())
}

#[wasm_bindgen]
pub fn may_use(you: &str, min_role: Option<String>) -> bool {
    you_of(&parse(you))
        .unwrap_or_default()
        .may_use(min_role.as_deref())
}

#[wasm_bindgen]
pub fn can_moderate(you: &str) -> bool {
    you_of(&parse(you)).is_some_and(|y| y.can_moderate())
}

#[wasm_bindgen]
pub fn can_set_roles(you: &str) -> bool {
    you_of(&parse(you)).is_some_and(|y| y.can_set_roles())
}

#[wasm_bindgen]
pub fn can_edit_about(you: &str) -> bool {
    you_of(&parse(you)).is_some_and(|y| y.can_edit_about())
}

#[wasm_bindgen]
pub fn outranks(you: &str, target: &str) -> bool {
    let target = parse(target);
    match (you_of(&parse(you)), target.truthy()) {
        (Some(y), true) => y.outranks(&ChatUser::of(&target)),
        _ => false,
    }
}

#[wasm_bindgen]
pub fn command_matches(commands: &str, you: &str, prefix: Option<String>) -> String {
    let commands = parse(commands);
    let you = you_of(&parse(you));
    let found = compose::command_match_indices(
        commands.as_array().unwrap_or(&[]),
        you.as_ref(),
        prefix.as_deref(),
    );
    Json::Arr(
        found
            .into_iter()
            .map(|(k, alias)| Json::Arr(vec![Json::Num(k as f64), optional_text(alias.as_deref())]))
            .collect(),
    )
    .stringify()
}

pub(crate) fn context_json(context: Option<compose::ComposeContext>) -> Json {
    context.map_or(Json::Null, |context| {
        object([
            (
                "kind",
                text(match context.kind {
                    ComposeKind::Command => "command",
                    ComposeKind::Mention => "mention",
                }),
            ),
            ("query", Json::Str(context.query)),
            ("start", Json::Num(context.start as f64)),
            ("end", Json::Num(context.end as f64)),
        ])
    })
}

/// `caret`: a UTF-16 offset.
#[wasm_bindgen]
pub fn compose_context(text: &str, caret: u32) -> String {
    context_json(compose::compose_context(text, caret as usize)).stringify()
}

#[wasm_bindgen]
pub fn insert_at(text_in: &str, start: u32, end: u32, insert: &str) -> String {
    let (out, caret) = compose::insert_at(text_in, start as usize, end as usize, insert);
    object([("text", Json::Str(out)), ("caret", Json::Num(caret as f64))]).stringify()
}

#[wasm_bindgen]
pub fn send_fields(input: &str, reply_to: &str, picked: &str) -> String {
    let reply_to = present(parse(reply_to));
    let picked: Vec<compose::Picked> = parse(picked)
        .as_array()
        .unwrap_or(&[])
        .iter()
        .map(|p| compose::Picked {
            id: p.get("id").map_or_else(String::new, Json::to_js_string),
            name: p.get("name").map_or_else(String::new, Json::to_js_string),
        })
        .collect();
    compose::send_fields(input, reply_to.as_ref(), &picked)
        .map_or(Json::Null, fields)
        .stringify()
}

#[wasm_bindgen]
pub fn count_text(text: &str) -> String {
    compose::count_text(text)
}

/// A channel emote wins over a global one of the same code (PROTOCOL 2.7).
#[wasm_bindgen]
pub struct LiveEmoteIndex(pub(crate) EmoteIndex);

#[wasm_bindgen]
impl LiveEmoteIndex {
    #[wasm_bindgen(constructor)]
    pub fn new(info: &str) -> LiveEmoteIndex {
        let info = parse(info);
        let list = |k: &str| -> Vec<Emote> {
            info.get(k)
                .and_then(Json::as_array)
                .unwrap_or(&[])
                .iter()
                .map(Emote::of)
                .collect()
        };
        LiveEmoteIndex(EmoteIndex::new(&list("globalEmotes"), &list("emotes")))
    }

    pub fn by_code(&self, code: &str) -> Option<String> {
        self.0.by_code(code).map(|e| e.raw.stringify())
    }

    pub fn by_id(&self, id: &str) -> Option<String> {
        self.0.by_id(&parse(id)).map(|e| e.raw.stringify())
    }

    pub fn message_parts(
        &self,
        message: &str,
        you_id: Option<String>,
        you_name: Option<String>,
    ) -> String {
        parts_of(message, you_id, you_name, Some(&self.0))
    }
}

fn parts_of(
    message: &str,
    you_id: Option<String>,
    you_name: Option<String>,
    emotes: Option<&EmoteIndex>,
) -> String {
    let chat_message = ChatMessage::of(&parse(message));
    let reader = Reader {
        you_id: you_id.as_deref(),
        you_name: you_name.as_deref(),
        emotes,
    };
    Json::Arr(
        parts::message_parts(&chat_message, reader)
            .iter()
            .map(part_json)
            .collect(),
    )
    .stringify()
}

/// The server's ranges are UTF-16 offsets.
#[wasm_bindgen]
pub fn message_parts(message: &str, you_id: Option<String>, you_name: Option<String>) -> String {
    parts_of(message, you_id, you_name, None)
}

#[wasm_bindgen]
pub fn mentions_you(message: &str, you: &str) -> bool {
    let message_json = parse(message);
    message_json.truthy()
        && message_mentions_you(
            &ChatMessage::of(&message_json),
            you_of(&parse(you)).as_ref(),
        )
}

#[wasm_bindgen]
pub fn replies_to_you(message: &str, you: &str) -> bool {
    let message_json = parse(message);
    message_json.truthy()
        && message_replies_to_you(
            &ChatMessage::of(&message_json),
            you_of(&parse(you)).as_ref(),
        )
}

#[wasm_bindgen]
pub fn link_parts(text: &str) -> String {
    Json::Arr(parts::link_parts(text).iter().map(link_part_json).collect()).stringify()
}

#[wasm_bindgen]
pub fn text_parts(text: &str, me: Option<String>) -> String {
    let found = parts::text_parts(text, me.as_deref());
    Json::Arr(
        found
            .iter()
            .map(|p| match p {
                Part::Mention { name, me, .. } => {
                    object([("mention", Json::str(name)), ("me", Json::Bool(*me))])
                }
                p => part_json(p),
            })
            .collect(),
    )
    .stringify()
}

#[wasm_bindgen]
pub fn mentions(text: &str, me: Option<String>) -> bool {
    parts::mentions_name(text, me.as_deref())
}

#[wasm_bindgen]
pub fn difficulty_label(difficulty: Option<String>) -> String {
    texts::difficulty_label(difficulty.as_deref())
}

#[wasm_bindgen]
pub fn length_text(seconds: &str) -> String {
    texts::length_text(&parse(seconds))
}

#[wasm_bindgen]
pub fn request_key(input: &str) -> Option<String> {
    texts::request_key(input)
}

#[wasm_bindgen]
pub fn quiz_phase(poll: &str) -> String {
    texts::quiz_phase(present(parse(poll)).as_ref())
        .as_str()
        .to_owned()
}

#[wasm_bindgen]
pub fn error_text(error: &str, name: &str) -> String {
    texts::error_text(&ChatError::of(&parse(error)), name)
}

#[wasm_bindgen]
pub fn cant_chat_text(you: &str, name: &str, now: f64) -> Option<String> {
    texts::cant_chat_text(you_of(&parse(you)).as_ref(), name, now)
}

#[wasm_bindgen]
pub fn log_text(entry: &str, now: f64) -> String {
    texts::log_text(&parse(entry), now)
}

#[wasm_bindgen]
pub fn queue_rules(settings: &str) -> String {
    texts::queue_rules(&parse(settings))
}

#[wasm_bindgen]
pub fn emote_upload_url(socket_url: &str, owner: &str, code: &str) -> Option<String> {
    tools::emote_upload_url(socket_url, owner, code)
}

#[wasm_bindgen]
pub fn upload_error_text(status: f64, body: &str) -> String {
    tools::upload_error_text(status as u16, &parse(body))
}

#[wasm_bindgen]
pub fn emote_code_ok(code: &str) -> bool {
    tools::emote_code_ok(code)
}

#[wasm_bindgen]
pub fn command_fields(form: &str) -> String {
    let form_json = parse(form);
    let field = |k: &str| {
        form_json
            .get(k)
            .map_or_else(String::new, Json::to_js_string)
    };
    let form = CommandForm {
        name: field("name"),
        kind: field("kind"),
        response: field("response"),
        description: field("description"),
        usage: field("usage"),
        min_role: field("minRole"),
        cooldown: field("cooldown"),
        aliases: field("aliases"),
    };
    match tools::command_fields(&form) {
        Ok(form_json) => object([("fields", fields(form_json))]),
        Err(e) => object([("error", text(e))]),
    }
    .stringify()
}

#[wasm_bindgen]
pub struct LiveChat {
    pub(crate) model: ChatModel,
    /// Bumped by every change (the model's version is not by all).
    rev: u32,
}

fn arg(text: &str) -> Option<Json> {
    present(parse(text))
}

#[wasm_bindgen]
impl LiveChat {
    #[wasm_bindgen(constructor)]
    pub fn new() -> LiveChat {
        LiveChat {
            model: ChatModel::default(),
            rev: 0,
        }
    }

    fn model(&mut self) -> &mut ChatModel {
        self.rev += 1;
        &mut self.model
    }

    #[wasm_bindgen(getter)]
    pub fn revision(&self) -> u32 {
        self.rev
    }

    pub fn reset(&mut self) {
        *self.model() = ChatModel::default();
    }

    pub fn state(&mut self, msg: &str, fresh: bool) -> bool {
        self.model().state(&parse(msg), fresh)
    }

    pub fn has(&self, feature: &str) -> bool {
        self.model.has(feature)
    }

    pub fn set_info(&mut self, info: &str) {
        self.model().set_info(&parse(info));
    }

    pub fn set_queue(&mut self, queue: &str) {
        self.model().set_queue(arg(queue).as_ref());
    }

    pub fn quiz_result(&mut self, result: &str) {
        self.model().quiz_result(&parse(result));
    }

    pub fn set_leaderboard(&mut self, leaderboard: &str) {
        self.model().set_leaderboard(arg(leaderboard).as_ref());
    }

    pub fn my_requests(&self) -> Vec<u32> {
        let Some(items) = self
            .model
            .queue
            .as_ref()
            .and_then(|q| q.get("items"))
            .and_then(Json::as_array)
        else {
            return Vec::new();
        };
        let mine = self.model.my_requests();
        items
            .iter()
            .enumerate()
            .filter(|(_, it)| mine.iter().any(|m| std::ptr::eq(*m, *it)))
            .map(|(k, _)| k as u32)
            .collect()
    }

    pub fn history_request(&self) -> String {
        fields(self.model.history_request().fields()).stringify()
    }

    pub fn history(&mut self, msg: &str) {
        self.model().history(&parse(msg));
    }

    pub fn add(&mut self, message: &str) -> bool {
        let message = parse(message);
        message.truthy() && self.model().add(&message)
    }

    pub fn deleted(&mut self, message_id: &str) -> u32 {
        self.model().deleted(&parse(message_id)) as u32
    }

    pub fn user_cleared(&mut self, user_id: &str) -> u32 {
        self.model().user_cleared(&parse(user_id)) as u32
    }

    pub fn cleared(&mut self) -> u32 {
        self.model().cleared() as u32
    }

    pub fn set_pinned(&mut self, message: &str) {
        self.model().set_pinned(arg(message).as_ref());
    }

    pub fn set_settings(&mut self, settings: &str) {
        self.model().set_settings(arg(settings).as_ref());
    }

    pub fn set_you(&mut self, you: &str) {
        self.model().set_you(arg(you).as_ref());
    }

    pub fn set_poll(&mut self, poll: &str) {
        self.model().set_poll(arg(poll).as_ref());
    }

    pub fn voted(&mut self, poll_id: &str, option: &str) {
        self.model().voted(&parse(poll_id), &parse(option));
    }

    pub fn visible(&self, back: &str) -> String {
        let back = parse(back);
        let at = back.truthy().then(|| {
            (
                back.get("recordingId").cloned().unwrap_or(Json::Null),
                crate::protocol::number_or(&back, "t", 0.0),
            )
        });
        let in_view = self.model.visible(at.as_ref().map(|(id, t)| (id, *t)));
        // the list keeps the messages' order: one walk finds them all
        let mut shown = in_view.list.iter().peekable();
        let mut list = Vec::new();
        for (k, m) in self.model.messages.iter().enumerate() {
            if shown.peek().is_some_and(|s| std::ptr::eq(**s, m)) {
                shown.next();
                list.push(Json::Num(k as f64));
            }
        }
        object([
            ("list", Json::Arr(list)),
            ("later", Json::Num(in_view.later as f64)),
        ])
        .stringify()
    }

    pub fn marks(&self, recording_id: &str) -> Vec<f64> {
        self.model.marks(&parse(recording_id))
    }

    pub fn snapshot(&self) -> String {
        let model = &self.model;
        object([
            (
                "messages",
                Json::Arr(model.messages.iter().map(|x| x.raw.clone()).collect()),
            ),
            ("settings", model.settings.clone()),
            (
                "pinned",
                model.pinned.as_ref().map_or(Json::Null, |p| p.raw.clone()),
            ),
            ("poll", model.poll.clone().unwrap_or(Json::Null)),
            ("you", model.you_raw.clone().unwrap_or(Json::Null)),
            ("hasMore", Json::Bool(model.has_more)),
            ("lastSeq", Json::Num(model.last_seq)),
            ("version", Json::Num(model.version as f64)),
            ("features", crate::texts(&model.features)),
            ("info", model.info.clone().unwrap_or(Json::Null)),
            ("infoVersion", optional_number(model.info_version)),
            ("queue", model.queue.clone().unwrap_or(Json::Null)),
            (
                "quizResults",
                Json::Arr(
                    model
                        .quiz_results
                        .iter()
                        .map(|(id, r)| Json::Arr(vec![id.clone(), r.clone()]))
                        .collect(),
                ),
            ),
            (
                "leaderboard",
                model.leaderboard.clone().unwrap_or(Json::Null),
            ),
        ])
        .stringify()
    }

    #[wasm_bindgen(getter)]
    pub fn version(&self) -> f64 {
        self.model.version as f64
    }

    pub fn emote_index(&self) -> LiveEmoteIndex {
        LiveEmoteIndex(self.model.emotes.clone())
    }
}

impl Default for LiveChat {
    fn default() -> LiveChat {
        LiveChat::new()
    }
}
