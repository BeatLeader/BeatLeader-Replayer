//! bsr_shell_core's volume: the levels the song and the hit sounds play at, the hotkeys' steps, mute, the bar's icon
//! and the popover's labels (the chrome's volume state, the hit sounds' output; the compositor's before the engine).

use bsr_shell_core::json::{obj_get, Json};
use bsr_shell_core::settings;
use bsr_shell_core::volume::{self, Mute, VolumeLevels};
use wasm_bindgen::prelude::*;

use crate::{object, parse_object};

/// `values`: the settings' volume, musicMix and hitSoundMix as JSON. {master, music, hits, song, hit}
#[wasm_bindgen]
pub fn volume_levels(values: &str) -> String {
    let values = parse_object(values);
    let l = VolumeLevels::of(|key| settings::number(obj_get(&values, key.setting())));
    object([
        ("master", Json::Num(l.master)),
        ("music", Json::Num(l.music)),
        ("hits", Json::Num(l.hits)),
        ("song", Json::Num(l.song)),
        ("hit", Json::Num(l.hit)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn step_volume(volume: f64, up: bool, fine: bool) -> f64 {
    volume::step_volume(volume, up, fine)
}

/// A level as the settings keep it.
#[wasm_bindgen]
pub fn stored_volume(level: f64) -> String {
    volume::stored_volume(level)
}

/// "30%".
#[wasm_bindgen]
pub fn volume_label(level: f64) -> String {
    volume::volume_label(level)
}

/// "0.13s".
#[wasm_bindgen]
pub fn delay_label(delay: f64) -> String {
    volume::delay_label(delay)
}

/// The bar's icon for the master: volume-mute, volume-down or volume-up.
#[wasm_bindgen]
pub fn volume_icon(master: f64) -> String {
    volume::volume_icon(master).name().to_owned()
}

/// M: muting saves the master, unmuting gives it back.
#[wasm_bindgen]
#[derive(Default)]
pub struct VolumeMute(Mute);

#[wasm_bindgen]
impl VolumeMute {
    #[wasm_bindgen(constructor)]
    pub fn new() -> VolumeMute {
        VolumeMute::default()
    }

    /// The master's new level.
    pub fn toggle(&mut self, master: f64) -> f64 {
        self.0.toggle(master)
    }

    #[wasm_bindgen(getter)]
    pub fn muted(&self) -> bool {
        self.0.muted()
    }
}
