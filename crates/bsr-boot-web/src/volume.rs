use bsr_shell_core::json::{obj_get, Json};
use bsr_shell_core::settings;
use bsr_shell_core::volume::{self, Mute, VolumeLevels};
use wasm_bindgen::prelude::*;

use crate::parse_object;

#[wasm_bindgen]
pub fn volume_levels(values: &str) -> String {
    let values = parse_object(values);
    let levels = VolumeLevels::of(|key| settings::number(obj_get(&values, key.setting())));
    Json::object([
        ("master", Json::Num(levels.master)),
        ("music", Json::Num(levels.music)),
        ("hits", Json::Num(levels.hits)),
        ("song", Json::Num(levels.song)),
        ("hit", Json::Num(levels.hit)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn step_volume(volume: f64, up: bool, fine: bool) -> f64 {
    volume::step_volume(volume, up, fine)
}

#[wasm_bindgen]
pub fn stored_volume(level: f64) -> String {
    volume::stored_volume(level)
}

#[wasm_bindgen]
pub fn volume_label(level: f64) -> String {
    volume::volume_label(level)
}

#[wasm_bindgen]
pub fn delay_label(delay: f64) -> String {
    volume::delay_label(delay)
}

#[wasm_bindgen]
pub fn volume_icon(master: f64) -> String {
    volume::volume_icon(master).name().to_owned()
}

#[wasm_bindgen]
#[derive(Default)]
pub struct VolumeMute(Mute);

#[wasm_bindgen]
impl VolumeMute {
    #[wasm_bindgen(constructor)]
    pub fn new() -> VolumeMute {
        VolumeMute::default()
    }

    pub fn toggle(&mut self, master: f64) -> f64 {
        self.0.toggle(master)
    }

    #[wasm_bindgen(getter)]
    pub fn muted(&self) -> bool {
        self.0.muted()
    }
}
