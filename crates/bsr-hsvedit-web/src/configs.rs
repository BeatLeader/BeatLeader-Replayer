use bsr_shell_core::json::{parse_or_null, Json};
use bsr_shell_hud::hsvedit::{self as hsvedit};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn explain(config: &str) -> String {
    let problems = hsvedit::explain(&parse_or_null(config))
        .into_iter()
        .map(|problem| {
            Json::object([
                ("list", Json::str(problem.list)),
                ("message", Json::Str(problem.message)),
                ("label", Json::str(problem.label)),
            ])
        });
    Json::Arr(problems.collect()).stringify()
}

#[wasm_bindgen]
pub fn apply_fix(config: &str, index: usize) -> String {
    let mut config = parse_or_null(config);
    if let Some(problem) = hsvedit::explain(&config).get(index) {
        hsvedit::apply_fix(&mut config, &problem.fix);
    }
    config.stringify()
}

#[wasm_bindgen]
pub fn canonical_keys(config: &str) -> String {
    let mut config = parse_or_null(config);
    let renamed = hsvedit::canonical_keys(&mut config);
    Json::object([("config", config), ("renamed", Json::Num(renamed as f64))]).stringify()
}

#[wasm_bindgen]
pub fn start_points(name: Option<String>, config: Option<String>) -> String {
    let current = config.map(|config| parse_or_null(&config));
    let current = name.as_deref().zip(current.as_ref());
    let points = hsvedit::start_points(current).into_iter().map(|point| {
        Json::object([
            ("id", Json::str(point.id)),
            ("name", Json::Str(point.name)),
            ("note", Json::str(point.note)),
            ("json", point.json),
        ])
    });
    Json::Arr(points.collect()).stringify()
}

#[wasm_bindgen]
pub fn config_id_of(text: &str) -> Option<String> {
    hsvedit::config_id_of(text)
}

#[wasm_bindgen]
pub fn to_hex(color: Vec<f64>) -> String {
    hsvedit::to_hex(&color)
}

#[wasm_bindgen]
pub fn from_hex(hex: &str) -> Vec<f64> {
    hsvedit::from_hex(hex).to_vec()
}

#[wasm_bindgen]
pub fn import_text(text: &str, name: &str) -> String {
    match hsvedit::import_text(text, name) {
        Ok(imported) => Json::object([
            ("config", imported.config),
            ("message", Json::Str(imported.message)),
            ("warns", Json::Bool(imported.warns)),
        ]),
        Err(error) => Json::object([("error", Json::Str(error))]),
    }
    .stringify()
}

#[wasm_bindgen]
pub fn export_name(name: &str) -> String {
    hsvedit::export_name(name)
}

#[wasm_bindgen]
pub fn import_name(file: &str) -> String {
    hsvedit::import_name(file)
}
