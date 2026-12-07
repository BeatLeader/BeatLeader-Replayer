use bsr_shell_core::json::Json;
use bsr_shell_play::mapview::{self, BarWidths, EnvironmentEffects, BAR_GAP};
use wasm_bindgen::prelude::*;

/// [n0, d0, n1, d1]; the defaults without stored steps.
#[wasm_bindgen]
pub fn seek_steps_read(stored: Option<String>) -> Vec<u32> {
    mapview::parse_precision(stored.as_deref())
        .iter()
        .flatten()
        .copied()
        .collect()
}

#[wasm_bindgen]
pub fn seek_steps_text(values: &[u32]) -> String {
    let at = |i: usize| values.get(i).copied().unwrap_or(mapview::PRECISION_MIN);
    mapview::precision_text(&[[at(0), at(1)], [at(2), at(3)]])
}

#[wasm_bindgen]
pub fn seek_step_value(text: &str) -> Option<u32> {
    mapview::clamp_text(text)
}

#[wasm_bindgen]
pub fn seek_step_scaled(value: u32, up: bool) -> u32 {
    mapview::scale_value(value, up)
}

#[wasm_bindgen]
pub fn seek_step_nudged(value: u32, up: bool) -> u32 {
    mapview::nudge_value(value, up)
}

#[wasm_bindgen]
pub fn seek_step_label(numerator: u32, denominator: u32) -> String {
    mapview::fraction([numerator, denominator])
}

#[wasm_bindgen]
pub fn step_beat(beat: f64, step: f64, direction: i32, origins: &[f64]) -> f64 {
    mapview::step_beat(beat, step, direction, origins)
}

#[wasm_bindgen]
pub struct WheelSteps(mapview::WheelSteps);

#[wasm_bindgen]
impl WheelSteps {
    #[wasm_bindgen(constructor)]
    pub fn new() -> WheelSteps {
        WheelSteps(mapview::WheelSteps::default())
    }

    pub fn take(&mut self, delta_y: f64, delta_x: f64, shift: bool, mode: u32, now: f64) -> i32 {
        let wheel = mapview::Wheel {
            delta_y,
            delta_x,
            shift,
            mode,
        };
        self.0.take(wheel, now)
    }
}

impl Default for WheelSteps {
    fn default() -> WheelSteps {
        WheelSteps::new()
    }
}

#[wasm_bindgen]
pub fn bookmark_after(times: &[f64], time: f64) -> Option<u32> {
    mapview::bookmark_after(times, time).map(|i| i as u32)
}

#[wasm_bindgen]
pub fn bookmark_before(times: &[f64], time: f64, tolerance: f64) -> Option<u32> {
    mapview::bookmark_before(times, time, tolerance).map(|i| i as u32)
}

/// [row (-1: left out), left, width] per bookmark.
#[wasm_bindgen]
pub fn bookmark_places(xs: &[f64], widths: &[f64], track_width: f64, min_width: f64) -> Vec<f64> {
    let items: Vec<(f64, f64)> = xs.iter().copied().zip(widths.iter().copied()).collect();
    mapview::place_labels(&items, track_width, 4.0, min_width)
        .iter()
        .flat_map(|placed| [placed.row as f64, placed.left, placed.width])
        .collect()
}

#[wasm_bindgen]
pub fn bookmark_look(color: Option<Vec<f64>>) -> String {
    let color = color
        .filter(|c| c.len() >= 3)
        .map(|c| [c[0], c[1], c[2], c.get(3).copied().unwrap_or(1.0)]);
    let ([r, g, b], dark) = mapview::bookmark_color(color);
    Json::Obj(vec![
        (
            "background".into(),
            Json::str(&format!("rgb({r}, {g}, {b})")),
        ),
        ("dark".into(), Json::Bool(dark)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn bar_centered(on: bool, row: f64, mid: f64, right: f64, left: f64) -> bool {
    mapview::center_layout(
        on,
        BarWidths {
            row,
            mid,
            right,
            left,
            gap: BAR_GAP,
        },
    )
}

#[wasm_bindgen]
pub fn beats_shown(mode: Option<String>, map_view: bool) -> bool {
    mapview::beats_shown(mode.as_deref(), map_view)
}

#[wasm_bindgen]
pub fn format_beat(beat: f64) -> String {
    mapview::format_beat(beat)
}

#[wasm_bindgen]
pub struct EffectsButton(mapview::EffectsButton);

#[wasm_bindgen]
impl EffectsButton {
    #[wasm_bindgen(constructor)]
    pub fn new() -> EffectsButton {
        EffectsButton(mapview::EffectsButton::default())
    }

    pub fn state(&mut self, value: Option<String>, held: bool) -> String {
        let value = value.and_then(|value| value.parse::<EnvironmentEffects>().ok());
        let toggle = self.0.state(value, held);
        Json::Obj(vec![
            ("on".into(), Json::Bool(toggle.on)),
            ("label".into(), Json::str(toggle.label)),
            (
                "next".into(),
                toggle
                    .next
                    .map_or(Json::Null, |next| Json::str(next.as_str())),
            ),
            ("title".into(), Json::str(&toggle.title())),
        ])
        .stringify()
    }
}

impl Default for EffectsButton {
    fn default() -> EffectsButton {
        EffectsButton::new()
    }
}
