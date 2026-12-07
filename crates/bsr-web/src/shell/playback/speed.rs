use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_parse_float;
use bsr_shell_play::speed::{self, SlowMo, Speed};
use wasm_bindgen::prelude::*;

use super::timeline::TimelineGraphData;

fn settings_of(json: &str) -> Json {
    bsr_shell_core::json::parse(json).unwrap_or(Json::Null)
}

#[wasm_bindgen]
pub struct SpeedState {
    speed: Speed,
    effective: String,
}

fn slow_mo(settings: &str) -> SlowMo {
    let values = settings_of(settings);
    SlowMo::read(|key| values.get(key).cloned())
}

#[wasm_bindgen]
impl SpeedState {
    #[wasm_bindgen(constructor)]
    pub fn new() -> SpeedState {
        SpeedState {
            speed: Speed::new(SlowMo::read(|_| None)),
            effective: String::new(),
        }
    }

    pub fn setting_keys(&self) -> Vec<String> {
        speed::SLOW_MO_KEYS
            .iter()
            .map(|k| (*k).to_owned())
            .collect()
    }

    #[wasm_bindgen(getter)]
    pub fn base(&self) -> f64 {
        self.speed.base
    }

    #[wasm_bindgen(getter)]
    pub fn effective(&self) -> String {
        self.effective.clone()
    }

    pub fn set(&mut self, speed: &str, now: f64) -> f64 {
        self.speed.set(js_parse_float(speed), now)
    }

    pub fn wheeled(&self, from: f64, up: bool, step: f64) -> f64 {
        speed::wheeled(from, up, step)
    }

    pub fn reset(&mut self) {
        self.speed.reset();
    }

    pub fn replay(&mut self, speed: Option<f64>, modifiers: &str, from_url: bool) -> Option<f64> {
        self.speed.replay(speed, modifiers, from_url)
    }

    pub fn view(&self) -> String {
        let texts = self.speed.texts();
        let presets = self
            .speed
            .presets()
            .into_iter()
            .map(|p| {
                Json::Obj(vec![
                    ("title".into(), Json::Str(p.title())),
                    ("active".into(), Json::Bool(self.speed.is_preset(p.value))),
                    ("label".into(), Json::Str(p.label)),
                    ("value".into(), Json::Num(p.value)),
                    ("modifier".into(), Json::Bool(p.modifier)),
                ])
            })
            .collect();
        Json::Obj(vec![
            ("presets".into(), Json::Arr(presets)),
            ("button".into(), Json::Str(texts.button)),
            ("label".into(), Json::Str(texts.label)),
            ("title".into(), Json::Str(texts.title)),
        ])
        .stringify()
    }

    pub fn set_settings(&mut self, settings: &str) {
        self.speed.set_slow_mo(slow_mo(settings));
    }

    pub fn set_markers(&mut self, data: &TimelineGraphData) {
        self.speed.set_markers(Some(&data.0.markers));
    }

    pub fn clear_markers(&mut self) {
        self.speed.set_markers(None);
    }

    pub fn effective_speed(&self, now: f64) -> f64 {
        self.speed.effective_speed(now)
    }

    pub fn update(&mut self, t: f64, now: f64) -> Option<f64> {
        let update = self.speed.update(t, now);
        self.effective = update.effective;
        update.set_speed
    }
}

#[wasm_bindgen]
pub fn replay_speed(speed: Option<f64>, modifiers: &str) -> f64 {
    speed::replay_speed(speed, modifiers).0
}
