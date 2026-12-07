//! Live streaming as a wasm module (site/src/app/pkg-live) the page loads when it opens a live view: the protocol's
//! sections and recording copy, the socket client's decisions (the WebSocket and the timers stay the page's), the chat
//! model and the panel's views, the queue, the tools, Up next, the view's texts and its timeline. Values cross as JSON
//! text in the page's shapes, bytes as Uint8Array: a lone surrogate in a text comes back as U+FFFD.
//!
//! Build: `wasm-pack build crates/bsr-live-web --target web --out-dir ../../site/src/app/pkg-live --release`.
#![cfg(target_arch = "wasm32")]

mod chat;
mod live;
mod panel;
mod protocol;
mod queue;
mod socket;

use bsr_shell_core::json::{self, Json, Object};
use bsr_shell_live::chat::panel::ChannelCommand;

pub(crate) fn parse(text: &str) -> Json {
    json::parse(text).unwrap_or(Json::Null)
}

/// A value JavaScript reads as present (not null, false, 0, "", undefined).
pub(crate) fn present(value: Json) -> Option<Json> {
    value.truthy().then_some(value)
}

pub(crate) fn object<const N: usize>(entries: [(&str, Json); N]) -> Json {
    Json::Obj(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

pub(crate) fn text(value: &str) -> Json {
    Json::str(value)
}

pub(crate) fn optional_text(value: Option<&str>) -> Json {
    value.map_or(Json::Null, Json::str)
}

pub(crate) fn optional_number(value: Option<f64>) -> Json {
    value.map_or(Json::Null, Json::Num)
}

pub(crate) fn texts<S: AsRef<str>>(items: &[S]) -> Json {
    Json::Arr(items.iter().map(|s| Json::str(s.as_ref())).collect())
}

pub(crate) fn fields(fields: Vec<(String, Json)>) -> Json {
    Json::Obj(Object::from(fields))
}

/// `{action, fields}`.
pub(crate) fn command(c: &ChannelCommand) -> Json {
    object([
        ("action", text(c.action)),
        ("fields", fields(c.fields.clone())),
    ])
}

/// `{label, warn, ...}` of a menu entry.
pub(crate) fn menu_item(label: &str, warn: bool, rest: Vec<(&str, Json)>) -> Json {
    let mut out: Object = vec![
        ("label".into(), text(label)),
        ("warn".into(), Json::Bool(warn)),
    ];
    out.extend(rest.into_iter().map(|(k, v)| (k.to_owned(), v)));
    Json::Obj(out)
}

pub(crate) fn flag(value: &Json, key: &str) -> bool {
    value.get(key).is_some_and(Json::truthy)
}

pub(crate) fn number_of(value: &Json, key: &str) -> Option<f64> {
    value.get(key).and_then(Json::as_f64)
}

pub(crate) fn string_of(value: &Json, key: &str) -> Option<String> {
    value.get(key).and_then(Json::as_str).map(str::to_owned)
}
