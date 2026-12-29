use bsr_shell_core::json::{obj_get, Json};
use bsr_shell_core::settings::trails;
use wasm_bindgen::prelude::*;

use crate::parse_object;

fn getter(values: &str) -> impl Fn(&str) -> Option<Json> {
    let values = parse_object(values);
    move |key| obj_get(&values, key).cloned()
}

fn pairs(pairs: &[(&str, &str)]) -> Json {
    Json::Arr(
        pairs
            .iter()
            .map(|(a, b)| Json::Arr(vec![Json::str(a), Json::str(b)]))
            .collect(),
    )
}

#[wasm_bindgen]
pub fn trail_rows(values: &str) -> String {
    let rows = trails::trail_rows(&getter(values));
    Json::object([
        ("bright", Json::Bool(rows.bright)),
        ("styled", Json::Bool(rows.styled)),
        ("any", Json::Bool(rows.any)),
        ("timeDependence", Json::Bool(rows.time_dependence)),
        ("customSabers", Json::Bool(rows.custom_sabers)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn trail_type_row(values: &str) -> String {
    let row = trails::trail_type_row(&getter(values));
    Json::object([
        ("options", pairs(&row.options)),
        ("value", Json::str(&row.value)),
        (
            "keys",
            Json::Arr(row.keys.iter().map(|k| Json::str(k)).collect()),
        ),
        ("reset", row.reset.map_or(Json::Null, Json::str)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn trail_type_pick(values: &str, value: &str) -> String {
    Json::Arr(
        trails::trail_type_pick(&getter(values), value)
            .into_iter()
            .map(|(key, value)| Json::Arr(vec![Json::str(key), value]))
            .collect(),
    )
    .stringify()
}

#[wasm_bindgen]
pub fn trail_keys() -> Vec<String> {
    [trails::TRAIL_TYPE, trails::CUSTOM_SABERS]
        .into_iter()
        .chain(trails::HAND_KEYS)
        .map(str::to_owned)
        .collect()
}
