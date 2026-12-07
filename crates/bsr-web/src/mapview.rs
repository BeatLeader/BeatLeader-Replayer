//! site/src/app/map-view.ts's map view tools: bsr-shell-play's mapview (the seek steps, the wheel, the bookmarks, the
//! bar's beat readout and centred time, the environment effects button).

use bsr_shell_core::json::Json;
use bsr_shell_play::mapview::{self, BarWidths, EnvironmentEffects, BAR_GAP};
use wasm_bindgen::prelude::*;

/// The stored seek steps (null: none) as [n0, d0, n1, d1], else the defaults.
#[wasm_bindgen]
pub fn seek_steps_read(stored: Option<String>) -> Vec<u32> {
    mapview::parse_precision(stored.as_deref())
        .iter()
        .flatten()
        .copied()
        .collect()
}

/// [n0, d0, n1, d1] as stored.
#[wasm_bindgen]
pub fn seek_steps_text(values: &[u32]) -> String {
    let at = |i: usize| values.get(i).copied().unwrap_or(mapview::PRECISION_MIN);
    mapview::precision_text(&[[at(0), at(1)], [at(2), at(3)]])
}

/// A typed value as a step part (1..64), undefined when there is none.
#[wasm_bindgen]
pub fn seek_step_value(text: &str) -> Option<u32> {
    mapview::clamp_text(text)
}

/// Doubled or halved.
#[wasm_bindgen]
pub fn seek_step_scaled(value: u32, up: bool) -> u32 {
    mapview::scale_value(value, up)
}

/// One more or less.
#[wasm_bindgen]
pub fn seek_step_nudged(value: u32, up: bool) -> u32 {
    mapview::nudge_value(value, up)
}

/// "n/d", "n" for a whole number.
#[wasm_bindgen]
pub fn seek_step_label(numerator: u32, denominator: u32) -> String {
    mapview::fraction([numerator, denominator])
}

/// One step of `step` beats (`direction` +1 / -1) onto the grid of the BPM region holding the beat; `origins`: the
/// regions' first beats, ascending.
#[wasm_bindgen]
pub fn step_beat(beat: f64, step: f64, direction: i32, origins: &[f64]) -> f64 {
    mapview::step_beat(beat, step, direction, origins)
}

/// The wheel's steps: a mouse notch is one, touchpad deltas add up.
#[wasm_bindgen]
pub struct WheelSteps(mapview::WheelSteps);

#[wasm_bindgen]
impl WheelSteps {
    #[wasm_bindgen(constructor)]
    pub fn new() -> WheelSteps {
        WheelSteps(mapview::WheelSteps::default())
    }

    /// A wheel event's steps (+1: later in the song); `mode`: its deltaMode; `now`: ms.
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

/// The first bookmark after `time` (index into `times`).
#[wasm_bindgen]
pub fn bookmark_after(times: &[f64], time: f64) -> Option<u32> {
    mapview::bookmark_after(times, time).map(|i| i as u32)
}

/// The last bookmark before `time`; `tolerance`: how far a playing song moved on since a jump.
#[wasm_bindgen]
pub fn bookmark_before(times: &[f64], time: f64, tolerance: f64) -> Option<u32> {
    mapview::bookmark_before(times, time, tolerance).map(|i| i as u32)
}

/// The names' places on two rows: [row (-1: left out), left, width] per bookmark; `xs` ascending, `min_width` infinite:
/// whole names only.
#[wasm_bindgen]
pub fn bookmark_places(xs: &[f64], widths: &[f64], track_width: f64, min_width: f64) -> Vec<f64> {
    let items: Vec<(f64, f64)> = xs.iter().copied().zip(widths.iter().copied()).collect();
    mapview::place_labels(&items, track_width, 4.0, min_width)
        .iter()
        .flat_map(|placed| [placed.row as f64, placed.left, placed.width])
        .collect()
}

/// A bookmark's [r, g, b, a] 0..1 (none: the plain grey) as {background: CSS, dark: dark text reads on it}.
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

/// Whether the bar's middle (`mid` px wide) goes in the centre of its row.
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

/// The setting beatTime: whether the bar shows the current beat.
#[wasm_bindgen]
pub fn beats_shown(mode: Option<String>, map_view: bool) -> bool {
    mapview::beats_shown(mode.as_deref(), map_view)
}

/// A beat with three decimals; empty when not finite.
#[wasm_bindgen]
pub fn format_beat(beat: f64) -> String {
    mapview::format_beat(beat)
}

/// The bar's environment effects button: a click turns effects off, and on again to what they were.
#[wasm_bindgen]
pub struct EffectsButton(mapview::EffectsButton);

#[wasm_bindgen]
impl EffectsButton {
    #[wasm_bindgen(constructor)]
    pub fn new() -> EffectsButton {
        EffectsButton(mapview::EffectsButton::default())
    }

    /// The button for the setting's value (`held`: a map's settings request holds it) as {on, label, next (null: the
    /// button opens the settings), title}.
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
