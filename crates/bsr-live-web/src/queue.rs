//! The Queue tab (web/live-queue-ui.js) and the moderators' tools (web/live-chat-tools.js).

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::queue::{self as q, QueueAction, QueueItem, RequestBox};
use bsr_shell_live::chat::tools::{self as t, RequestRow};
use wasm_bindgen::prelude::*;

use crate::chat::{emote_json, LiveChat};
use crate::{command, fields, flag, menu_item, number_of, object, optional_text, parse, text};

fn item_json(it: &QueueItem) -> Json {
    object([
        ("id", it.id.clone()),
        (
            "position",
            it.position.map_or(Json::Null, |p| Json::Num(p as f64)),
        ),
        ("playing", Json::Bool(it.playing)),
        ("past", Json::Bool(it.past)),
        ("next", Json::Bool(it.next)),
        ("cover", Json::str(&it.cover)),
        ("song", Json::str(&it.song)),
        ("link", Json::str(&it.link)),
        ("sub", optional_text(it.sub.as_deref())),
        (
            "chips",
            Json::Arr(
                it.chips
                    .iter()
                    .map(|(t, kind)| object([("text", Json::str(t)), ("kind", text(kind))]))
                    .collect(),
            ),
        ),
        ("by", Json::str(&it.by)),
        (
            "requester",
            it.requester.as_ref().map_or(Json::Null, |(name, avatar)| {
                object([("name", Json::str(name)), ("avatar", Json::str(avatar))])
            }),
        ),
        ("note", optional_text(it.note.as_deref())),
        ("more", Json::Bool(it.more)),
        ("oops", Json::Bool(it.oops)),
    ])
}

fn row_json(r: &RequestRow) -> Json {
    match r {
        RequestRow::Toggle { label, key, on } => object([
            ("kind", text("toggle")),
            ("label", text(label)),
            ("key", text(key)),
            ("on", Json::Bool(*on)),
        ]),
        RequestRow::Number {
            label,
            key,
            min,
            max,
            unit,
            value,
        } => object([
            ("kind", text("number")),
            ("label", text(label)),
            ("key", text(key)),
            ("min", Json::Num(*min)),
            ("max", Json::Num(*max)),
            ("unit", text(unit)),
            ("value", Json::str(value)),
        ]),
        RequestRow::Length { options, value } => object([
            ("kind", text("length")),
            (
                "options",
                Json::Arr(
                    options
                        .iter()
                        .map(|(v, l)| Json::Arr(vec![Json::str(v), Json::str(l)]))
                        .collect(),
                ),
            ),
            ("value", Json::str(value)),
        ]),
        RequestRow::StandardOnly { on } => {
            object([("kind", text("standardOnly")), ("on", Json::Bool(*on))])
        }
        RequestRow::MinRole { value } => {
            object([("kind", text("minRole")), ("value", Json::str(value))])
        }
    }
}

fn form_json(f: &t::CommandForm) -> Json {
    object([
        ("name", Json::str(&f.name)),
        ("kind", Json::str(&f.kind)),
        ("response", Json::str(&f.response)),
        ("description", Json::str(&f.description)),
        ("usage", Json::str(&f.usage)),
        ("minRole", Json::str(&f.min_role)),
        ("cooldown", Json::str(&f.cooldown)),
        ("aliases", Json::str(&f.aliases)),
    ])
}

/// `{fields}` or `{error}`.
fn result_json(r: Result<Vec<(String, Json)>, &str>) -> Json {
    match r {
        Ok(f) => object([("fields", fields(f))]),
        Err(e) => object([("error", text(e))]),
    }
}

#[wasm_bindgen]
pub fn request_fields(input: &str, difficulty: &str) -> String {
    result_json(q::request_fields(input, difficulty)).stringify()
}

#[wasm_bindgen]
pub fn difficulty_option(difficulty: &str) -> String {
    q::difficulty_option(difficulty).to_owned()
}

/// A request's row; `place`: {moderator, position, playing, past, oops}.
#[wasm_bindgen]
pub fn queue_item(item: &str, place: &str) -> String {
    let p = parse(place);
    let place = q::ItemPlace {
        moderator: flag(&p, "moderator"),
        position: number_of(&p, "position").map(|n| n as usize),
        playing: flag(&p, "playing"),
        past: flag(&p, "past"),
        oops: flag(&p, "oops"),
    };
    item_json(&q::queue_item(&parse(item), place)).stringify()
}

/// `{question, value}` of the note's prompt.
#[wasm_bindgen]
pub fn note_prompt(item: &str) -> String {
    let (question, value) = q::note_prompt(&parse(item));
    object([
        ("question", Json::Str(question)),
        ("value", Json::Str(value)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn note_command(item: &str, note: &str) -> String {
    command(&q::note_command(&parse(item), note)).stringify()
}

/// The request settings' rows ({kind: toggle | number | length | standardOnly | minRole, ...}).
#[wasm_bindgen]
pub fn request_rows(settings: &str) -> String {
    Json::Arr(
        t::request_rows(&parse(settings))
            .iter()
            .map(row_json)
            .collect(),
    )
    .stringify()
}

#[wasm_bindgen]
pub fn request_number(input: &str, min: f64, max: f64) -> Option<f64> {
    t::request_number(input, min, max)
}

/// `[{name, what, command}]`.
#[wasm_bindgen]
pub fn command_rows(commands: &str) -> String {
    let commands = parse(commands);
    let rows = t::command_rows(commands.as_array().unwrap_or(&[]));
    Json::Arr(
        rows.into_iter()
            .map(|r| {
                object([
                    ("name", Json::Str(r.name)),
                    ("what", Json::Str(r.what)),
                    ("command", r.command),
                ])
            })
            .collect(),
    )
    .stringify()
}

#[wasm_bindgen]
pub fn new_command() -> String {
    t::new_command().stringify()
}

/// `{form, locked}`: the editor's texts for a command, its name fixed for an existing one.
#[wasm_bindgen]
pub fn command_form_of(c: &str) -> String {
    let (form, locked) = t::command_form_of(&parse(c));
    object([("form", form_json(&form)), ("locked", Json::Bool(locked))]).stringify()
}

#[wasm_bindgen]
pub fn delete_emote_fields(emote: &str, global: bool) -> String {
    fields(t::delete_emote_fields(&parse(emote), global)).stringify()
}

/// `{question, value}` of the rename prompt.
#[wasm_bindgen]
pub fn rename_prompt(emote: &str) -> String {
    let (question, value) = t::rename_prompt(&parse(emote));
    object([
        ("question", Json::Str(question)),
        ("value", Json::Str(value)),
    ])
    .stringify()
}

/// null (nothing to do), `{error}` or `{fields}`; `code` what the prompt answered (undefined: cancelled).
#[wasm_bindgen]
pub fn rename_fields(emote: &str, global: bool, code: Option<String>) -> String {
    t::rename_fields(&parse(emote), global, code.as_deref())
        .map_or(Json::Null, result_json)
        .stringify()
}

/// What stops an upload (`kind`/`size`: the picked file's, undefined with none), undefined when it can go.
#[wasm_bindgen]
pub fn upload_problem(code: &str, kind: Option<String>, size: Option<f64>) -> Option<String> {
    let file = kind.as_deref().map(|k| (k, size.unwrap_or(0.0)));
    t::upload_problem(code, file).map(str::to_owned)
}

#[wasm_bindgen]
pub fn uploaded_text(body: &str, code: &str) -> String {
    t::uploaded_text(&parse(body), code)
}

/// `{description, links: [[title, url]]}` of the about editor.
#[wasm_bindgen]
pub fn about_form(about: &str) -> String {
    let about = parse(about);
    let (description, links) = t::about_form(Some(&about));
    object([
        ("description", Json::Str(description)),
        (
            "links",
            Json::Arr(
                links
                    .into_iter()
                    .map(|(a, b)| Json::Arr(vec![Json::Str(a), Json::Str(b)]))
                    .collect(),
            ),
        ),
    ])
    .stringify()
}

/// `{fields}` (setAbout's) or `{error}`; `rows`: [[title, url]].
#[wasm_bindgen]
pub fn about_fields(description: &str, rows: &str) -> String {
    let rows: Vec<(String, String)> = parse(rows)
        .as_array()
        .unwrap_or(&[])
        .iter()
        .map(|r| {
            let r = r.as_array().unwrap_or(&[]);
            let at = |k: usize| r.get(k).map_or_else(String::new, Json::to_js_string);
            (at(0), at(1))
        })
        .collect();
    result_json(t::about_fields(description, &rows)).stringify()
}

#[wasm_bindgen]
impl LiveChat {
    /// The Queue tab; `note`: the box's last line {text, bad, at} or null.
    pub fn queue_view(&self, history_open: bool, note: &str, now: f64) -> String {
        let note = parse(note);
        let said = note.get("text").map(|t| {
            (
                t.to_js_string(),
                flag(&note, "bad"),
                number_of(&note, "at").unwrap_or(f64::NAN),
            )
        });
        let v = q::queue_view(
            &self.m,
            history_open,
            said.as_ref().map(|(t, bad, at)| (t.as_str(), *bad, *at)),
            now,
        );
        let request_box = match &v.request_box {
            RequestBox::Login => object([("kind", text("login"))]),
            RequestBox::Closed(why) => object([("kind", text("closed")), ("text", Json::str(why))]),
            RequestBox::Request => object([("kind", text("request"))]),
        };
        object([
            ("open", Json::Bool(v.open)),
            ("summary", optional_text(v.summary.as_deref())),
            ("moderator", Json::Bool(v.moderator)),
            (
                "toggle",
                v.toggle.as_ref().map_or(Json::Null, |(label, c)| {
                    object([("label", text(label)), ("command", command(c))])
                }),
            ),
            ("canClear", Json::Bool(v.can_clear)),
            ("rules", Json::str(&v.rules)),
            ("loading", Json::Bool(v.loading)),
            ("playing", v.playing.as_ref().map_or(Json::Null, item_json)),
            ("items", Json::Arr(v.items.iter().map(item_json).collect())),
            ("empty", optional_text(v.empty)),
            (
                "history",
                v.history.as_ref().map_or(Json::Null, |(label, items)| {
                    object([
                        ("label", Json::str(label)),
                        ("items", Json::Arr(items.iter().map(item_json).collect())),
                    ])
                }),
            ),
            (
                "note",
                v.note.as_ref().map_or(Json::Null, |(t, bad)| {
                    object([("text", Json::str(t)), ("bad", Json::Bool(*bad))])
                }),
            ),
            ("requestBox", request_box),
        ])
        .stringify()
    }

    /// A request's moderator menu: `{head, items: [{label, warn, action: "command" | "note", command, done}]}`.
    pub fn queue_menu(&self, item: &str, playing: bool) -> String {
        let m = q::queue_menu(&parse(item), &self.m, playing);
        let items = m.items.iter().map(|i| {
            let rest = match &i.action {
                QueueAction::Note => vec![("action", text("note"))],
                QueueAction::Command(c, done) => vec![
                    ("action", text("command")),
                    ("command", command(c)),
                    ("done", optional_text(done.as_deref())),
                ],
            };
            menu_item(&i.label, i.warn, rest)
        });
        object([
            ("head", Json::Str(m.head)),
            ("items", Json::Arr(items.collect())),
        ])
        .stringify()
    }

    /// The drawer's tools, null for a viewer who does not moderate; `note`: {text, at} or null.
    pub fn tools_view(&self, note: &str, now: f64, name: &str, busy: bool) -> String {
        let note = parse(note);
        let said = note
            .get("text")
            .map(|t| (t.to_js_string(), number_of(&note, "at").unwrap_or(f64::NAN)));
        let Some(v) = t::tools_view(
            &self.m,
            said.as_ref().map(|(t, at)| (t.as_str(), *at)),
            now,
            name,
            busy,
        ) else {
            return "null".into();
        };
        let emotes = v.emotes.as_ref().map_or(Json::Null, |e| {
            let cells = e.cells.iter().map(|c| {
                object([
                    ("emote", emote_json(&c.emote)),
                    ("global", Json::Bool(c.global)),
                    ("label", Json::str(&c.label)),
                ])
            });
            object([
                ("cells", Json::Arr(cells.collect())),
                ("admin", Json::Bool(e.admin)),
                ("channelLabel", Json::str(&e.channel_label)),
                ("uploadLabel", text(e.upload_label)),
                ("busy", Json::Bool(e.busy)),
            ])
        });
        object([
            ("note", optional_text(v.note.as_deref())),
            (
                "requests",
                v.requests.as_ref().map_or(Json::Null, |rows| {
                    Json::Arr(rows.iter().map(row_json).collect())
                }),
            ),
            (
                "commands",
                v.commands.as_ref().map_or(Json::Null, |rows| {
                    Json::Arr(
                        rows.iter()
                            .map(|r| {
                                object([
                                    ("name", Json::str(&r.name)),
                                    ("what", Json::str(&r.what)),
                                    ("command", r.command.clone()),
                                ])
                            })
                            .collect(),
                    )
                }),
            ),
            ("emotes", emotes),
        ])
        .stringify()
    }
}
