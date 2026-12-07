use bsr_shell_core::json::Json;
use bsr_shell_library::playlist::picker::{self, ReplayRef, UserPlaylist};
use wasm_bindgen::prelude::*;

use crate::{list, object, parse};

/// An id JSON wrote as null (NaN) matches no item.
fn replay_ref(replay: &str) -> Option<ReplayRef> {
    let replay = parse(replay);
    Some(ReplayRef {
        replay_type: replay.get("replayType")?.as_str()?.parse().ok()?,
        id: replay.get("id").and_then(Json::as_f64).unwrap_or(f64::NAN),
    })
}

fn user_playlists(playlists: &str) -> Vec<UserPlaylist> {
    list(&parse(playlists))
        .iter()
        .map(UserPlaylist::from_json)
        .collect()
}

#[wasm_bindgen]
pub fn editable_playlists(playlists: &str, now_ms: f64) -> Vec<u32> {
    let playlists = parse(playlists);
    let editable = list(&playlists)
        .iter()
        .enumerate()
        .filter(|(_, playlist)| picker::is_editable_replay_playlist(playlist, now_ms))
        .map(|(i, _)| i as u32);
    editable.collect()
}

#[wasm_bindgen]
pub fn entry_index(playlist: &str, replay: &str) -> Option<u32> {
    let replay = replay_ref(replay)?;
    UserPlaylist::from_json(&parse(playlist))
        .entry_index(replay)
        .map(|i| i as u32)
}

#[wasm_bindgen]
pub fn picker_rows(playlists: &str, replay: &str, website: &str) -> String {
    let replay = replay_ref(replay);
    let playlists = parse(playlists);
    let rows = list(&playlists).iter().map(|playlist| {
        let user = UserPlaylist::from_json(playlist);
        let is_in = replay.is_some_and(|replay| user.entry(replay).is_some());
        Json::Obj(object([
            ("title", Json::Str(user.title.clone())),
            (
                "cover",
                Json::Str(picker::playlist_cover_on(playlist, website)),
            ),
            ("details", Json::Str(user.details())),
            ("in", Json::Bool(is_in)),
            ("rowTitle", Json::str(picker::row_title(is_in))),
        ]))
    });
    Json::Arr(rows.collect()).stringify()
}

#[wasm_bindgen]
pub fn picker_note(playlists: &str, replay: &str) -> String {
    let note = match replay_ref(replay) {
        Some(replay) => picker::picker_note(&user_playlists(playlists), replay),
        None => picker::PickerNote {
            value: String::new(),
            placeholder: picker::NOTE_PLACEHOLDER.into(),
        },
    };
    Json::Obj(object([
        ("value", Json::Str(note.value)),
        ("placeholder", Json::Str(note.placeholder)),
    ]))
    .stringify()
}

#[wasm_bindgen]
pub fn note_hint(playlists: &str, replay: &str, saved: bool) -> String {
    let count = replay_ref(replay).map_or(0, |replay| {
        picker::containing_count(&user_playlists(playlists), replay)
    });
    picker::note_hint(count, saved)
}

#[wasm_bindgen]
pub fn note_targets(playlists: &str, replay: &str, note: &str) -> String {
    let Some(replay) = replay_ref(replay) else {
        return "[]".into();
    };
    let description = bsr_shell_core::number::js_trim(note);
    let targets = user_playlists(playlists)
        .iter()
        .enumerate()
        .filter_map(|(i, playlist)| {
            let at = playlist.entry_index(replay)?;
            (playlist.items[at].description != description)
                .then(|| Json::Arr(vec![Json::Num(i as f64), Json::Num(at as f64)]))
        })
        .collect();
    Json::Arr(targets).stringify()
}

#[wasm_bindgen]
pub fn add_body(replay: &str, note: &str) -> String {
    replay_ref(replay)
        .map_or(Json::Null, |replay| Json::Arr(vec![replay.item(note)]))
        .stringify()
}

#[wasm_bindgen]
pub fn create_body(title: &str, replay: &str, note: &str) -> String {
    replay_ref(replay)
        .map_or(Json::Null, |replay| {
            picker::create_body(title, replay, note)
        })
        .stringify()
}
