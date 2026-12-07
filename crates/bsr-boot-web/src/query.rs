//! site/src/app/query.ts's rules: what the start page's fields and the page's URL name.

use bsr_shell_core::json::{obj_get, Json};
use bsr_shell_core::query::{
    self, error_json, DifficultySet, MapSource, MapViewKey, ObjectKind, Params, View, ZenWalls,
    DIFFICULTIES,
};
use wasm_bindgen::prelude::*;

use crate::{object, parse_json, parse_object};

/// {objectKinds: [[?hide= name, settings key, hidden bit]], zenWalls: {name: code}, difficulties}
#[wasm_bindgen]
pub fn query_tables() -> String {
    let kinds = ObjectKind::ALL.map(|kind| {
        Json::Arr(vec![
            Json::str(kind.name()),
            Json::str(kind.setting_key()),
            Json::Num(f64::from(kind.hidden_bit())),
        ])
    });
    let walls = [
        ZenWalls::NoWalls,
        ZenWalls::Decor,
        ZenWalls::All,
        ZenWalls::NonInteractable,
    ]
    .map(|walls| {
        (
            walls.as_str().to_owned(),
            Json::Num(f64::from(walls.code())),
        )
    });
    object([
        ("objectKinds", Json::Arr(kinds.into())),
        ("zenWalls", Json::Obj(walls.into())),
        (
            "difficulties",
            Json::Arr(DIFFICULTIES.map(Json::str).into()),
        ),
    ])
    .stringify()
}

/// The load a URL query names, or null.
#[wasm_bindgen]
pub fn load_of(query: &str) -> String {
    query::load_of(&Params::parse(query))
        .map_or(Json::Null, |load| load.page_json())
        .stringify()
}

#[wasm_bindgen]
pub fn view_of(query: &str) -> String {
    query::view_of(&Params::parse(query))
        .page_json()
        .stringify()
}

/// `view`: view_of's object.
#[wasm_bindgen]
pub fn view_page(view: &str) -> String {
    let view = View::from_page_json(&parse_json(view));
    Json::Obj(query::view_page(&view)).stringify()
}

#[wasm_bindgen]
pub fn integration_page(query: &str) -> String {
    Json::Obj(query::integration_page(&Params::parse(query))).stringify()
}

/// `values`: the settings' values of the object switches and lightshowMode.
#[wasm_bindgen]
pub fn hidden_mask(values: &str) -> u32 {
    let values = parse_object(values);
    query::hidden_mask(&|key| obj_get(&values, key).cloned())
}

#[wasm_bindgen]
pub fn hidden_names(values: &str) -> String {
    let values = parse_object(values);
    let names = query::hidden_names(&|key| obj_get(&values, key).cloned());
    Json::Arr(names.into_iter().map(Json::str).collect()).stringify()
}

#[wasm_bindgen]
pub fn normalize_difficulty(name: &str) -> Option<String> {
    query::normalize_difficulty(name).map(str::to_owned)
}

#[wasm_bindgen]
pub fn parse_playlist_id(text: &str) -> Option<String> {
    query::parse_playlist_id(text)
}

/// {kind, ...} or {error}
#[wasm_bindgen]
pub fn parse_replay_query(text: &str) -> String {
    query::parse_replay_query(text)
        .map_or_else(error_json, |answer| answer.page_json())
        .stringify()
}

/// {kind, ...} or {error}
#[wasm_bindgen]
pub fn parse_map_query(text: &str) -> String {
    query::parse_map_query(text)
        .map_or_else(error_json, |answer| answer.page_json())
        .stringify()
}

/// The first of a key, a hash and a zip that is not empty.
fn map_source(key: Option<String>, hash: Option<String>, zip: Option<String>) -> Option<MapSource> {
    let given = |value: Option<String>| value.filter(|value| !value.is_empty());
    given(key)
        .map(MapSource::Key)
        .or_else(|| given(hash).map(MapSource::Hash))
        .or_else(|| given(zip).map(MapSource::Zip))
}

/// The old JS player's names for a map preview.
#[wasm_bindgen]
pub fn preview_query(
    key: Option<String>,
    hash: Option<String>,
    zip: Option<String>,
    difficulty: Option<String>,
    mode: Option<String>,
) -> String {
    let source = map_source(key, hash, zip).unwrap_or(MapSource::Zip(String::new()));
    query::preview_query(&source, difficulty.as_deref(), mode.as_deref())
}

/// A replay inside the map viewer: the preview's query by the map's key, else its hash, then the score.
#[wasm_bindgen]
pub fn map_score_query(
    key: Option<String>,
    hash: Option<String>,
    difficulty: Option<String>,
    mode: Option<String>,
    score_id: &str,
) -> String {
    let source = map_source(key, hash, None).unwrap_or(MapSource::Zip(String::new()));
    query::map_score_query(&source, difficulty.as_deref(), mode.as_deref(), score_id)
}

/// A map view as JSON [source key, source hash, hash, difficulty, mode].
fn map_view_key(view: &str) -> MapViewKey {
    let parts = parse_json(view);
    let part = |index: usize| {
        parts
            .as_array()
            .and_then(|parts| parts.get(index))
            .and_then(Json::as_str)
            .map(str::to_owned)
    };
    MapViewKey {
        key: part(0),
        source_hash: part(1),
        hash: part(2),
        difficulty: part(3),
        mode: part(4),
    }
}

#[wasm_bindgen]
pub fn same_map_view(a: &str, b: &str) -> bool {
    query::same_map_view(&map_view_key(a), &map_view_key(b))
}

/// `sets`: [{characteristic, difficulties: [{difficulty, rank, label}]}]
fn difficulty_sets(sets: &str) -> Vec<DifficultySet> {
    let sets = parse_json(sets);
    let text = |value: Option<&Json>| value.and_then(Json::as_str).unwrap_or("").to_owned();
    sets.as_array()
        .unwrap_or(&[])
        .iter()
        .map(|set| DifficultySet {
            characteristic: text(set.get("characteristic")),
            difficulties: set
                .get("difficulties")
                .and_then(Json::as_array)
                .unwrap_or(&[])
                .iter()
                .map(|d| query::Difficulty {
                    difficulty: text(d.get("difficulty")),
                    rank: d.get("rank").and_then(Json::as_f64).unwrap_or(0.0) as i32,
                    label: d.get("label").and_then(Json::as_str).map(str::to_owned),
                })
                .collect(),
        })
        .collect()
}

/// {characteristic, difficulty, requested} or null
#[wasm_bindgen]
pub fn pick_difficulty(sets: &str, mode: Option<String>, difficulty: Option<String>) -> String {
    let pick = query::pick_difficulty(
        &difficulty_sets(sets),
        mode.as_deref(),
        difficulty.as_deref(),
    );
    pick.map_or(Json::Null, |pick| {
        object([
            ("characteristic", Json::str(&pick.characteristic)),
            ("difficulty", Json::str(&pick.difficulty)),
            ("requested", Json::Bool(pick.requested)),
        ])
    })
    .stringify()
}
