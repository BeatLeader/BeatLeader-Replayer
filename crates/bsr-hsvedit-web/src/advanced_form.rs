use bsr_shell_core::json::{parse_or_null, Json};
use bsr_shell_hud::hsvedit::advanced::{self, FormList};
use wasm_bindgen::prelude::*;

fn form_list(key: &str) -> Option<&'static FormList> {
    advanced::LISTS.iter().find(|list| list.key == key)
}

fn edited(config: &str, edit: impl FnOnce(&mut Json)) -> String {
    let mut config = parse_or_null(config);
    edit(&mut config);
    config.stringify()
}

#[wasm_bindgen]
pub fn new_item(key: &str) -> Option<String> {
    form_list(key).map(|list| advanced::new_item(list.kind).stringify())
}

#[wasm_bindgen]
pub fn new_chain_link() -> String {
    advanced::new_chain_link().stringify()
}

#[wasm_bindgen]
pub fn form_number(text: &str, integer: bool, default: f64) -> f64 {
    advanced::number(text, integer, default)
}

/// JS Number(text) || 0.
#[wasm_bindgen]
pub fn number_or_zero(text: &str) -> f64 {
    advanced::number_or_zero(text)
}

#[wasm_bindgen]
pub fn display_mode(config: &str) -> i32 {
    advanced::display_mode(&parse_or_null(config)).map_or(-1, |i| i as i32)
}

#[wasm_bindgen]
pub fn vector(config: &str, key: &str) -> Option<Vec<f64>> {
    advanced::vector(&parse_or_null(config), key).map(|v| v.to_vec())
}

#[wasm_bindgen]
pub fn vector_toggle(config: &str, key: &str, on: bool) -> String {
    edited(config, |config| advanced::vector_toggle(config, key, on))
}

#[wasm_bindgen]
pub fn vector_set(config: &str, key: &str, axis: usize, value: f64) -> String {
    edited(config, |config| {
        advanced::vector_set(config, key, axis, value)
    })
}

#[wasm_bindgen]
pub fn color_rgb(item: &str, hex: &str) -> String {
    edited(item, |item| advanced::color_rgb(item, hex))
}

#[wasm_bindgen]
pub fn color_alpha(item: &str, text: &str) -> String {
    edited(item, |item| advanced::color_alpha(item, text))
}

#[wasm_bindgen]
pub fn list_up(config: &str, key: &str, i: usize) -> String {
    edited(config, |config| advanced::list_up(config, key, i))
}

#[wasm_bindgen]
pub fn list_remove(config: &str, key: &str, i: usize) -> String {
    edited(config, |config| advanced::list_remove(config, key, i))
}

#[wasm_bindgen]
pub fn list_add(config: &str, key: &str) -> String {
    edited(config, |config| {
        if let Some(list) = form_list(key) {
            advanced::list_add(config, key, list.kind);
        }
    })
}

#[wasm_bindgen]
pub fn list_enable(config: &str, key: &str, on: bool) -> String {
    edited(config, |config| advanced::list_enable(config, key, on))
}
