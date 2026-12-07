use bsr_shell_core::json::Json;
use bsr_shell_hud::hsvedit::{self as hsvedit};
use wasm_bindgen::prelude::*;

use crate::{item_of, items_json, items_of, style_of, style_value, token_set};

#[wasm_bindgen]
pub fn parse(text: &str, tokens: &str) -> String {
    items_json(&hsvedit::parse(text, token_set(tokens)))
}

#[wasm_bindgen]
pub fn serialize(items: &str, tokens: &str) -> String {
    hsvedit::serialize(&items_of(items), token_set(tokens))
}

#[wasm_bindgen]
pub fn labels(items: &str) -> Vec<String> {
    items_of(items).iter().map(hsvedit::label).collect()
}

#[wasm_bindgen]
pub fn tag_info(raw: &str) -> String {
    let info = hsvedit::tag_info(raw);
    Json::object([
        ("name", Json::Str(info.name)),
        ("value", info.value.map_or(Json::Null, Json::Str)),
        ("close", Json::Bool(info.close)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn partner(items: &str, i: usize) -> i32 {
    let items = items_of(items);
    if i >= items.len() {
        return -1;
    }
    hsvedit::partner(&items, i).map_or(-1, |k| k as i32)
}

#[wasm_bindgen]
pub fn apply_style(items: &str, from: usize, to: usize, style: &str, value: &JsValue) -> String {
    let items = items_of(items);
    match style_of(style) {
        Some(style) if from <= to && to < items.len() => items_json(&hsvedit::apply_style(
            &items,
            from,
            to,
            style,
            &style_value(value),
        )),
        _ => items_json(&items),
    }
}

#[wasm_bindgen]
pub fn wrapped_by(items: &str, from: usize, to: usize, style: &str) -> bool {
    style_of(style).is_some_and(|style| hsvedit::wrapped_by(&items_of(items), from, to, style))
}

#[wasm_bindgen]
pub fn size_at(items: &str, i: usize) -> Option<String> {
    hsvedit::size_at(&items_of(items), i)
}

#[wasm_bindgen]
pub fn remove_item(items: &str, i: usize) -> String {
    let items = items_of(items);
    if i >= items.len() {
        return items_json(&items);
    }
    items_json(&hsvedit::remove_item(&items, i))
}

#[wasm_bindgen]
pub fn insert_item(items: &str, at: usize, kind: &str, value: String) -> String {
    items_json(&hsvedit::insert_item(
        &items_of(items),
        at,
        item_of(kind, value),
    ))
}

#[wasm_bindgen]
pub fn opacity_of(text: &str) -> f64 {
    hsvedit::opacity_of(text)
}

#[wasm_bindgen]
pub fn with_opacity(text: &str, opacity: u32) -> String {
    hsvedit::with_opacity(text, opacity)
}
