//! The chat panel's Queue tab (PROTOCOL 2.6, the `!bsr` request queue): its rows, menus and request box.

use bsr_shell_core::json::{js_text, Json};
use bsr_shell_core::sources::encode_component;

use super::message::list;
use super::panel::{ChannelCommand, MenuItem, NOTE_MS};
use super::texts::{length_text, queue_rules, request_key};
use super::{ChatModel, You};
use crate::js::{dom_text, present, strict_eq, truthy, utf16_slice};

/// The request box's difficulties ("" the streamer's pick).
pub const DIFFICULTIES: [&str; 6] = ["", "Easy", "Normal", "Hard", "Expert", "ExpertPlus"];
pub const REQUESTED: &str = "Requested: it joins the queue.";
const MAX_NOTE: usize = 200;

/// The request box's labels: "Any", "Expert+", the rest as named.
pub fn difficulty_option(difficulty: &str) -> &str {
    match difficulty {
        "" => "Any",
        "ExpertPlus" => "Expert+",
        named => named,
    }
}

/// A request's difficulty as its chip says it.
fn difficulty_chip(value: Option<&Json>) -> String {
    match value.filter(|value| value.truthy()) {
        None => "Any".into(),
        Some(Json::Str(name)) if name == "ExpertPlus" => "Expert+".into(),
        Some(value) => value.to_js_string(),
    }
}

/// The request's fields from the box (a BeatSaver key or link, a difficulty or ""), or what is wrong.
pub fn request_fields(input: &str, difficulty: &str) -> Result<Vec<(String, Json)>, &'static str> {
    let key =
        request_key(input).ok_or("Paste a BeatSaver key (like 25f) or a beatsaver.com link.")?;
    let mut fields = vec![("key".to_owned(), Json::Str(key))];
    if !difficulty.is_empty() {
        fields.push(("difficulty".into(), Json::str(difficulty)));
    }
    Ok(fields)
}

#[derive(Clone, Debug, PartialEq)]
pub enum QueueAction {
    /// The command, and what the box says once it went through.
    Command(ChannelCommand, Option<String>),
    /// The request's note, typed in.
    Note,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QueueItem {
    pub id: Json,
    pub position: Option<usize>,
    pub playing: bool,
    pub past: bool,
    pub next: bool,
    pub cover: String,
    pub song: String,
    pub link: String,
    pub sub: Option<String>,
    /// Each chip's text and its kind: "diff", "next" or "".
    pub chips: Vec<(String, &'static str)>,
    pub by: String,
    /// The requester's name and avatar; None: a moderator added it.
    pub requester: Option<(String, String)>,
    pub note: Option<String>,
    /// The moderators' menu button.
    pub more: bool,
    /// The viewer's latest request: it can go (!oops).
    pub oops: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ItemPlace {
    pub moderator: bool,
    pub position: Option<usize>,
    pub playing: bool,
    pub past: bool,
    pub oops: bool,
}

pub fn queue_item(request: &Json, place: ItemPlace) -> QueueItem {
    let status = request.get("status").and_then(Json::as_str);
    let next = status == Some("next");
    let mut chips = vec![
        (difficulty_chip(request.get("difficulty")), "diff"),
        (
            length_text(request.get("duration").unwrap_or(&Json::Null)),
            "",
        ),
    ];
    if let Some(mode) =
        present(Some(request), "mode").filter(|mode| mode.as_str() != Some("Standard"))
    {
        chips.push((mode.to_js_string(), ""));
    }
    if next {
        chips.push(("Up next".into(), "next"));
    }
    if place.past {
        let done = if status == Some("skipped") {
            "Skipped"
        } else {
            "Played"
        };
        chips.push((done.into(), ""));
    }
    let text = |key: &str| present(Some(request), key).map(Json::to_js_string);
    let more = place.moderator && !place.past;
    QueueItem {
        id: request.get("id").cloned().unwrap_or(Json::Null),
        position: place.position,
        playing: place.playing,
        past: place.past,
        next,
        cover: text("coverUrl").unwrap_or_default(),
        song: text("songName").unwrap_or_else(|| dom_text(request.get("key"))),
        link: format!(
            "https://beatsaver.com/maps/{}",
            encode_component(&js_text(request.get("key")))
        ),
        sub: text("songSubName"),
        chips,
        by: format!(
            "{}{}",
            text("songAuthor").map_or_else(String::new, |author| format!("{author} · ")),
            text("mapper").unwrap_or_default()
        ),
        requester: present(Some(request), "requestedBy").map(|requester| {
            (
                js_text(requester.get("name")),
                present(Some(requester), "avatar").map_or_else(String::new, Json::to_js_string),
            )
        }),
        note: text("message"),
        more,
        oops: !more && place.oops,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct QueueMenu {
    pub head: String,
    pub items: Vec<MenuItem<QueueAction>>,
}

fn song_or_key(request: &Json) -> String {
    present(Some(request), "songName")
        .map_or_else(|| js_text(request.get("key")), Json::to_js_string)
}

/// A request's menu for a moderator; `playing`: the request that plays.
pub fn queue_menu(request: &Json, model: &ChatModel, playing: bool) -> QueueMenu {
    let me = model.you_raw.as_ref();
    let streamer = me.is_some()
        && (me.and_then(|me| me.get("role")).and_then(Json::as_str) == Some("broadcaster")
            || truthy(me.and_then(|me| me.get("admin"))));
    let first = model
        .queue
        .as_ref()
        .and_then(|queue| list(queue, "items").first());
    let next = request.get("status").and_then(Json::as_str) == Some("next");
    let id = || ("id", request.get("id").cloned());
    let mut items = Vec::new();
    let mut item = |label: String, warn: bool, action: QueueAction| {
        items.push(MenuItem {
            label,
            warn,
            action,
        })
    };
    let command = |action, fields, done: Option<String>| {
        QueueAction::Command(ChannelCommand::new(action, fields), done)
    };
    if streamer && first.is_some_and(|first| strict_eq(first.get("id"), request.get("id"))) && !next
    {
        item(
            "Set as Up next".into(),
            false,
            command("queueNext", Vec::new(), None),
        );
    }
    if streamer && (playing || next) {
        item(
            "Mark as played".into(),
            false,
            command("queueDone", vec![id()], None),
        );
        item(
            "Skip it".into(),
            true,
            command(
                "queueDone",
                vec![id(), ("skipped", Some(Json::Bool(true)))],
                None,
            ),
        );
    }
    if !playing && !next {
        item(
            "Move to the top".into(),
            false,
            command(
                "queueMove",
                vec![id(), ("position", Some(Json::Num(0.0)))],
                None,
            ),
        );
    }
    item("Note…".into(), false, QueueAction::Note);
    if !playing {
        item(
            "Remove".into(),
            true,
            command("queueRemove", vec![id()], None),
        );
    }
    item(
        "Block this map".into(),
        true,
        command(
            "queueBlock",
            vec![("key", request.get("key").cloned())],
            Some(format!(
                "{} can't be requested any more.",
                js_text(request.get("songName"))
            )),
        ),
    );
    if let Some(mapper) = present(Some(request), "mapper") {
        let name = mapper.to_js_string();
        item(
            format!("Block maps by {name}"),
            true,
            command(
                "queueBlock",
                vec![("mapper", Some(mapper.clone()))],
                Some(format!("Maps by {name} can't be requested any more.")),
            ),
        );
    }
    let rank = model.you.as_ref().map_or(0, You::rank);
    if let Some(requester) = present(Some(request), "requestedBy").filter(|_| rank > 2) {
        let name = js_text(requester.get("name"));
        item(
            format!("Ban {name} from requesting"),
            true,
            command(
                "requestBan",
                vec![("userId", requester.get("id").cloned())],
                Some(format!("{name} can't request any more.")),
            ),
        );
    }
    QueueMenu {
        head: present(Some(request), "songName")
            .map_or_else(|| dom_text(request.get("key")), Json::to_js_string),
        items,
    }
}

/// The note's prompt: its question and the note it starts with.
pub fn note_prompt(request: &Json) -> (String, String) {
    (
        format!("A note on {} (empty: none)", song_or_key(request)),
        present(Some(request), "message").map_or_else(String::new, Json::to_js_string),
    )
}

/// The note as sent (up to 200 UTF-16 code units).
pub fn note_command(request: &Json, text: &str) -> ChannelCommand {
    ChannelCommand::new(
        "songMessage",
        vec![
            ("id", request.get("id").cloned()),
            ("text", Some(Json::Str(utf16_slice(text, MAX_NOTE)))),
        ],
    )
}

#[derive(Clone, Debug, PartialEq)]
pub enum RequestBox {
    /// A guest: "Log in on BeatLeader to request maps."
    Login,
    /// Why the viewer can't request.
    Closed(String),
    /// The key box, the difficulty and the button.
    Request,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QueueView {
    pub open: bool,
    /// "n waiting · length".
    pub summary: Option<String>,
    pub moderator: bool,
    /// The moderators' Open / Close and its command.
    pub toggle: Option<(&'static str, ChannelCommand)>,
    pub can_clear: bool,
    pub rules: String,
    /// The queue not fetched yet.
    pub loading: bool,
    pub playing: Option<QueueItem>,
    pub items: Vec<QueueItem>,
    /// Nothing waiting.
    pub empty: Option<&'static str>,
    /// The history's button; its rows when open.
    pub history: Option<(String, Vec<QueueItem>)>,
    /// The box's line: the text and whether a refusal.
    pub note: Option<(String, bool)>,
    pub request_box: RequestBox,
}

/// `note`: the box's last line (text, a refusal, ms when said).
pub fn queue_view(
    model: &ChatModel,
    history_open: bool,
    note: Option<(&str, bool, f64)>,
    now: f64,
) -> QueueView {
    let you = model.you.as_ref();
    let me = model.you_raw.as_ref();
    let moderator = you.is_some_and(You::can_moderate);
    let queue = model.queue.as_ref();
    let empty = Json::Obj(Vec::new());
    let settings = present(model.info.as_ref(), "requests").unwrap_or(&empty);
    let open = match queue {
        Some(queue) => truthy(queue.get("open")),
        None => truthy(settings.get("open")),
    };
    let items = queue.map_or(&[][..], |queue| list(queue, "items"));
    let mine = model.my_requests();
    let last = mine.last();
    let min_rank = match present(Some(settings), "minRole").and_then(Json::as_str) {
        Some("vip") => 2,
        Some("moderator") => 3,
        _ => 1,
    };
    let request_box = if !truthy(present(me, "id")) {
        RequestBox::Login
    } else if you.map_or(0, You::rank) < min_rank {
        let who = if settings.get("minRole").and_then(Json::as_str) == Some("vip") {
            "VIPs"
        } else {
            "moderators"
        };
        RequestBox::Closed(format!("Requests are for {who} here."))
    } else if !open && !moderator {
        RequestBox::Closed(
            "The queue is closed: requests open again when the streamer opens it.".into(),
        )
    } else {
        RequestBox::Request
    };
    let history = queue.map_or(&[][..], |queue| list(queue, "history"));
    QueueView {
        open,
        summary: queue.map(|queue| {
            let total = present(Some(queue), "totalDuration")
                .map_or_else(String::new, |duration| {
                    format!(" · {}", length_text(duration))
                });
            format!("{} waiting{total}", items.len())
        }),
        moderator,
        toggle: moderator.then(|| {
            (
                if open { "Close" } else { "Open" },
                ChannelCommand::new("requestSettings", vec![("open", Some(Json::Bool(!open)))]),
            )
        }),
        can_clear: items
            .iter()
            .any(|request| request.get("status").and_then(Json::as_str) != Some("next")),
        rules: queue_rules(settings),
        loading: queue.is_none(),
        playing: present(queue, "current").map(|current| {
            queue_item(
                current,
                ItemPlace {
                    moderator,
                    playing: true,
                    ..ItemPlace::default()
                },
            )
        }),
        items: items
            .iter()
            .enumerate()
            .map(|(k, request)| {
                queue_item(
                    request,
                    ItemPlace {
                        moderator,
                        position: Some(k + 1),
                        oops: last.is_some_and(|last| strict_eq(request.get("id"), last.get("id"))),
                        ..ItemPlace::default()
                    },
                )
            })
            .collect(),
        empty: (queue.is_some() && items.is_empty()).then_some(if open {
            "Nothing waiting. Request a map below."
        } else {
            "Nothing waiting."
        }),
        history: (!history.is_empty()).then(|| {
            (
                format!(
                    "{} Played and skipped ({})",
                    if history_open { "▾" } else { "▸" },
                    history.len()
                ),
                if history_open {
                    history
                        .iter()
                        .map(|request| {
                            queue_item(
                                request,
                                ItemPlace {
                                    past: true,
                                    ..ItemPlace::default()
                                },
                            )
                        })
                        .collect()
                } else {
                    Vec::new()
                },
            )
        }),
        note: note
            .filter(|(_, _, at)| now - at < NOTE_MS)
            .map(|(text, refusal, _)| (text.to_owned(), refusal)),
        request_box,
    }
}
