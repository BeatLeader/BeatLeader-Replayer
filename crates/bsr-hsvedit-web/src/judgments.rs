use bsr_shell_core::json::{parse_or_null, Json};
use bsr_shell_hud::hsvedit::{self as hsvedit, ListSpec, View};
use wasm_bindgen::prelude::*;

use crate::{list_json, list_of};

#[wasm_bindgen]
pub fn regions(list: &str, max: f64) -> String {
    let regions = hsvedit::regions(&list_of(list), max)
        .into_iter()
        .map(|region| {
            Json::object([
                ("index", Json::Num(region.index as f64)),
                ("from", Json::Num(region.from)),
                ("to", Json::Num(region.to)),
            ])
        });
    Json::Arr(regions.collect()).stringify()
}

#[wasm_bindgen]
pub fn region_at(list: &str, value: f64) -> i32 {
    hsvedit::region_at(&list_of(list), value).map_or(-1, |i| i as i32)
}

#[wasm_bindgen]
pub fn split_region(list: &str, index: usize, value: f64) -> String {
    let list = list_of(list);
    if index >= list.len() {
        return list_json(list);
    }
    list_json(hsvedit::split_region(&list, index, value))
}

#[wasm_bindgen]
pub fn move_threshold(list: &str, index: usize, value: f64, step: f64) -> String {
    let list = list_of(list);
    if index >= list.len() {
        return list_json(list);
    }
    list_json(hsvedit::move_threshold(&list, index, value, step))
}

#[wasm_bindgen]
pub fn remove_region(list: &str, index: usize) -> String {
    let list = list_of(list);
    if index >= list.len() {
        return list_json(list);
    }
    list_json(hsvedit::remove_region(&list, index))
}

#[wasm_bindgen]
pub fn coverage(list: &str, min: f64, required: bool) -> Option<String> {
    hsvedit::coverage(Some(&parse_or_null(list)), min, required)
}

#[wasm_bindgen]
pub fn color_at(list: &str, value: f64) -> Vec<f64> {
    hsvedit::color_at(&list_of(list), value)
}

fn spec(key: &str) -> &'static ListSpec {
    hsvedit::list_spec(key)
}

#[wasm_bindgen]
pub fn view_of(key: &str, list: &str, values: Option<Vec<f64>>, zoom: bool) -> String {
    let view = hsvedit::view_of(spec(key), &list_of(list), values.as_deref(), zoom);
    Json::object([
        ("min", Json::Num(view.min)),
        ("max", Json::Num(view.max)),
        ("step", Json::Num(view.step)),
        ("cells", Json::Num(view.cells)),
        ("zoomed", Json::Bool(view.zoomed)),
        ("zoomable", Json::Bool(view.zoomable)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn cell_value(min: f64, step: f64, k: f64) -> f64 {
    let view = View {
        min,
        max: f64::NAN,
        step,
        cells: f64::NAN,
        zoomed: false,
        zoomable: false,
    };
    view.cell_value(k)
}

#[wasm_bindgen]
pub fn format_value(key: &str, value: f64) -> String {
    spec(key).format_value(value)
}

#[wasm_bindgen]
pub fn region_numbers(key: &str, list: &str, i: usize) -> String {
    let numbers = spec(key).region_numbers(&list_of(list), i);
    Json::object([
        ("middle", Json::Num(numbers.middle)),
        ("canSplit", Json::Bool(numbers.can_split)),
        ("upper", Json::Str(numbers.upper)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn new_region(key: &str) -> String {
    spec(key).new_region().stringify()
}
