//! The live streaming package, loaded when the page opens a live view.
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

/// JavaScript's truthiness.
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

pub(crate) fn command(channel_command: &ChannelCommand) -> Json {
    object([
        ("action", text(channel_command.action)),
        ("fields", fields(channel_command.fields.clone())),
    ])
}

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
