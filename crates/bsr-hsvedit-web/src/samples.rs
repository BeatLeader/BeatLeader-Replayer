use bsr_shell_core::json::parse_or_null;
use bsr_shell_hud::hsvedit::{self as hsvedit};
use wasm_bindgen::prelude::*;

use crate::{details_json, gameplay};

#[wasm_bindgen]
pub fn sample_at(total: f64, gameplay_name: &str, time_dependence: f64) -> String {
    details_json(&hsvedit::sample_at(
        total,
        gameplay(gameplay_name),
        time_dependence,
    ))
}

#[wasm_bindgen]
pub fn sample_details(
    before: f64,
    center: f64,
    after: f64,
    gameplay_name: &str,
    time_dependence: f64,
) -> String {
    details_json(&hsvedit::sample_details(
        before,
        center,
        after,
        gameplay(gameplay_name),
        time_dependence,
    ))
}

#[wasm_bindgen]
pub fn time_dependence_preview(text: &str, config: &str) -> String {
    hsvedit::time_dependence_preview(text, &parse_or_null(config))
}

#[wasm_bindgen]
pub fn time_dependence_text(config: &str, time_dependence: f64) -> String {
    hsvedit::time_dependence_text(&parse_or_null(config), time_dependence)
}

#[wasm_bindgen]
pub fn token_set_for(config: &str) -> String {
    hsvedit::token_set_for(&parse_or_null(config))
        .as_str()
        .to_owned()
}
