//! The playlists and My maps package, loaded with the page's first playlist or My maps.
#![cfg(target_arch = "wasm32")]

mod add_to_playlist;
mod edits;
mod entries;
mod maps_folder;
mod playlist_file;
mod votes;

use bsr_shell_core::json::{self, Json, Object};
use bsr_shell_library::playlist::Board;

fn parse(text: &str) -> Json {
    json::parse(text).unwrap_or(Json::Null)
}

fn object<const N: usize>(entries: [(&str, Json); N]) -> Object {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

fn optional_text(text: Option<&str>) -> Json {
    text.map_or(Json::Null, Json::str)
}

/// JS `String(value)`, undefined for a missing value.
fn js_text(value: Option<&Json>) -> String {
    value.map_or_else(|| "undefined".into(), Json::to_js_string)
}

/// A value set as an element's textContent: null and undefined write nothing.
fn dom_text(value: Option<&Json>) -> String {
    match value {
        None | Some(Json::Null) => String::new(),
        Some(value) => value.to_js_string(),
    }
}

fn list(items: &Json) -> &[Json] {
    items.as_array().unwrap_or(&[])
}

fn boards(text: &str) -> Vec<Board> {
    list(&parse(text)).iter().map(Board::from_json).collect()
}

fn indices(order: Vec<usize>) -> Vec<u32> {
    order.into_iter().map(|i| i as u32).collect()
}

fn status(status: Option<f64>) -> Option<u16> {
    status.map(|status| status as u16)
}
