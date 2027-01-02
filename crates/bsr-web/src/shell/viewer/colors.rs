use bsr_shell_core::json::{parse_or_null, texts, Json};
use bsr_shell_play::environment::{environment_label, environment_name};
use bsr_shell_play::settings_apply::{
    brighten, colors_reset_values, gradient_css_stops, gradient_name, has_profile_role,
    parse_stops, preset_of, profile_unset_shows, GRADIENT_PRESETS, MAX_GRADIENT_STOPS,
    MIN_GRADIENT_STOPS, PROFILE_KEYS, SCHEME_KEYS, SIDE_VIEWS,
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn environment_names(scene: Option<String>) -> String {
    let scene = scene.as_deref().filter(|scene| !scene.is_empty());
    let label = environment_label(scene);
    Json::Obj(vec![
        (
            "name".into(),
            scene
                .and_then(environment_name)
                .map_or(Json::Null, Json::Str),
        ),
        ("option".into(), Json::Str(label.option)),
        ("title".into(), Json::Str(label.title)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn side_views() -> String {
    texts(&SIDE_VIEWS).stringify()
}

#[wasm_bindgen]
pub fn profile_keys() -> String {
    texts(&PROFILE_KEYS).stringify()
}

#[wasm_bindgen]
pub fn profile_unset_color(index: usize) -> String {
    profile_unset_shows(index).to_owned()
}

#[wasm_bindgen]
pub fn profile_role(role: &str) -> bool {
    has_profile_role(role)
}

#[wasm_bindgen]
pub fn scheme_keys() -> String {
    texts(&SCHEME_KEYS).stringify()
}

#[wasm_bindgen]
pub fn colors_reset() -> String {
    Json::Obj(
        colors_reset_values()
            .into_iter()
            .map(|(key, value)| (key.to_owned(), Json::str(value)))
            .collect(),
    )
    .stringify()
}

#[wasm_bindgen]
pub fn bright_color(hex: &str) -> String {
    brighten(hex)
}

#[wasm_bindgen]
pub fn gradient_presets() -> String {
    Json::Arr(
        GRADIENT_PRESETS
            .iter()
            .map(|(id, name, stops)| {
                Json::Arr(vec![Json::str(id), Json::str(name), Json::str(stops)])
            })
            .collect(),
    )
    .stringify()
}

#[wasm_bindgen]
pub fn gradient_stop_limits() -> Vec<u32> {
    vec![MIN_GRADIENT_STOPS as u32, MAX_GRADIENT_STOPS as u32]
}

#[wasm_bindgen]
pub fn gradient_stops(text: Option<String>) -> String {
    texts(&parse_stops(text.map(Json::Str).as_ref())).stringify()
}

#[wasm_bindgen]
pub fn gradient_preset(stops: &str) -> String {
    preset_of(&stop_list(stops)).to_owned()
}

#[wasm_bindgen]
pub fn gradient_label(text: Option<String>) -> String {
    gradient_name(text.map(Json::Str).as_ref()).to_owned()
}

#[wasm_bindgen]
pub fn gradient_css(stops: &str) -> String {
    let parts: Vec<String> = gradient_css_stops(&stop_list(stops))
        .into_iter()
        .map(|(color, percent)| format!("{color} {percent}%"))
        .collect();
    format!("linear-gradient(90deg, {})", parts.join(", "))
}

fn stop_list(stops: &str) -> Vec<String> {
    parse_or_null(stops)
        .as_array()
        .map(|stops| stops.iter().map(Json::to_js_string).collect())
        .unwrap_or_default()
}
