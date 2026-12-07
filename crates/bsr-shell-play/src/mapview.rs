use bsr_shell_core::json::{self, Json};
use bsr_shell_core::number::{js_round, js_string_to_number, js_to_fixed, js_trim};

pub const PRECISION_MIN: u32 = 1;
pub const PRECISION_MAX: u32 = 64;
pub const DEFAULT_PRECISION: [[u32; 2]; 2] = [[1, 4], [4, 64]];
pub const STORAGE_KEY: &str = "bsr.seekPrecision";

const BEAT_EPSILON: f64 = 1e-3;
const DOM_DELTA_LINE: u32 = 1;
const DOM_DELTA_PAGE: u32 = 2;
const LINE_PX: f64 = 40.0;
const PAGE_PX: f64 = 800.0;
const NOTCH_PX: f64 = 50.0;
const STEP_PX: f64 = 100.0;
const QUIET_MS: f64 = 400.0;
const BOOKMARK_AFTER: f64 = 0.01;
const NO_BOOKMARK_COLOR: [f64; 4] = [0.62, 0.62, 0.66, 1.0];
const DARK_TEXT_LUMINANCE: f64 = 0.55;

pub fn clamp_value(value: f64) -> Option<u32> {
    let rounded = js_round(value);
    if !rounded.is_finite() {
        return None;
    }
    Some(rounded.clamp(PRECISION_MIN as f64, PRECISION_MAX as f64) as u32)
}

pub fn clamp_text(text: &str) -> Option<u32> {
    if js_trim(text).is_empty() {
        return None;
    }
    clamp_value(js_string_to_number(text))
}

pub fn scale_value(value: u32, up: bool) -> u32 {
    let value = value as f64;
    let scaled = if up {
        value * 2.0
    } else {
        1f64.max(js_round(value / 2.0))
    };
    clamp_value(scaled).unwrap_or(PRECISION_MIN)
}

pub fn nudge_value(value: u32, up: bool) -> u32 {
    clamp_value(value as f64 + if up { 1.0 } else { -1.0 }).unwrap_or(PRECISION_MIN)
}

fn read_precision(stored: &Json) -> Option<[[u32; 2]; 2]> {
    let boxes = stored.as_array()?;
    if boxes.len() != 2 {
        return None;
    }
    let mut precision = [[0u32; 2]; 2];
    for (stored_box, values) in boxes.iter().zip(precision.iter_mut()) {
        let parts = stored_box.as_array()?;
        if parts.len() != 2 {
            return None;
        }
        for (part, value) in parts.iter().zip(values.iter_mut()) {
            let Json::Num(number) = part else {
                return None;
            };
            if clamp_value(*number).map(f64::from) != Some(*number) {
                return None;
            }
            *value = *number as u32;
        }
    }
    Some(precision)
}

pub fn parse_precision(text: Option<&str>) -> [[u32; 2]; 2] {
    text.and_then(|text| json::parse(text).ok())
        .as_ref()
        .and_then(read_precision)
        .unwrap_or(DEFAULT_PRECISION)
}

pub fn precision_text(values: &[[u32; 2]; 2]) -> String {
    format!(
        "[[{},{}],[{},{}]]",
        values[0][0], values[0][1], values[1][0], values[1][1]
    )
}

pub fn fraction(value: [u32; 2]) -> String {
    let [numerator, denominator] = value;
    if denominator == 1 {
        numerator.to_string()
    } else {
        format!("{numerator}/{denominator}")
    }
}

/// `origins`: the BPM regions' first beats, ascending; a step never jumps over a region start.
pub fn step_beat(beat: f64, step: f64, direction: i32, origins: &[f64]) -> f64 {
    if !(step > 0.0) {
        return beat;
    }
    let origins = if origins.is_empty() {
        &[0.0][..]
    } else {
        origins
    };
    let mut region = 0;
    while region + 1 < origins.len() && origins[region + 1] <= beat + BEAT_EPSILON {
        region += 1;
    }
    let origin = origins[region];
    let steps_in = (beat - origin) / step;
    let epsilon_steps = BEAT_EPSILON / step;
    if direction > 0 {
        let target = origin + ((steps_in + epsilon_steps).floor() + 1.0) * step;
        return match origins.get(region + 1) {
            Some(&next) if next < target - BEAT_EPSILON => next,
            _ => target,
        };
    }
    let target = origin + ((steps_in - epsilon_steps).ceil() - 1.0) * step;
    if target < origin - BEAT_EPSILON {
        if region == 0 {
            return 0f64.max(target);
        }
        let previous = origins[region - 1];
        let back = previous + (((origin - previous) / step - epsilon_steps).ceil() - 1.0) * step;
        return previous.max(back);
    }
    target
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Wheel {
    pub delta_y: f64,
    pub delta_x: f64,
    pub shift: bool,
    pub mode: u32,
}

#[derive(Clone, Debug)]
pub struct WheelSteps {
    accumulated: f64,
    last_at: f64,
}

impl Default for WheelSteps {
    fn default() -> Self {
        WheelSteps {
            accumulated: 0.0,
            last_at: f64::NEG_INFINITY,
        }
    }
}

impl WheelSteps {
    pub fn take(&mut self, wheel: Wheel, now: f64) -> i32 {
        let mut delta = if wheel.delta_y != 0.0 {
            wheel.delta_y
        } else if wheel.shift {
            wheel.delta_x
        } else {
            0.0
        };
        if wheel.mode == DOM_DELTA_LINE {
            delta *= LINE_PX;
        } else if wheel.mode == DOM_DELTA_PAGE {
            delta *= PAGE_PX;
        }
        if delta == 0.0 || delta.is_nan() {
            return 0;
        }
        if now - self.last_at > QUIET_MS {
            self.accumulated = 0.0;
        }
        self.last_at = now;
        if delta.abs() >= NOTCH_PX {
            self.accumulated = 0.0;
            return if delta < 0.0 { 1 } else { -1 };
        }
        self.accumulated += delta;
        if self.accumulated.abs() < STEP_PX {
            return 0;
        }
        let step = if self.accumulated < 0.0 { 1 } else { -1 };
        self.accumulated = 0.0;
        step
    }
}

pub fn bookmark_after(times: &[f64], time: f64) -> Option<usize> {
    times
        .iter()
        .position(|&bookmark| bookmark > time + BOOKMARK_AFTER)
}

pub fn bookmark_before(times: &[f64], time: f64, tolerance: f64) -> Option<usize> {
    times
        .iter()
        .rposition(|&bookmark| bookmark < time - tolerance)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// 0 lower, 1 upper, -1 left out.
    pub row: i32,
    pub left: f64,
    pub width: f64,
}

/// `items`: (x, width) sorted by x; `min_width` infinite: whole names only.
pub fn place_labels(
    items: &[(f64, f64)],
    track_width: f64,
    gap: f64,
    min_width: f64,
) -> Vec<Placed> {
    let mut placed: Vec<Placed> = items
        .iter()
        .map(|&(x, _)| Placed {
            row: -1,
            left: x,
            width: 0.0,
        })
        .collect();
    let mut last_in_row: [Option<usize>; 2] = [None, None];
    for (i, &(x, full_width)) in items.iter().enumerate() {
        let row_end = |placed: &[Placed], row: usize| {
            last_in_row[row].map_or(f64::NEG_INFINITY, |last| {
                placed[last].left + placed[last].width
            })
        };
        let mut left = x;
        let mut width = full_width;
        if left + width > track_width {
            if x - full_width >= 0.0 {
                left = x - full_width;
            } else {
                width = track_width - x;
            }
        }
        if !(width > 0.0) || (width < full_width && width < min_width) {
            continue;
        }
        let mut row = [0usize, 1]
            .into_iter()
            .find(|&row| left >= row_end(&placed, row) + gap);
        if row.is_none() {
            let kept = [0usize, 1].map(|row| {
                last_in_row[row].map_or(f64::NEG_INFINITY, |last| left - gap - placed[last].left)
            });
            let cut_row = if kept[1] > kept[0] { 1 } else { 0 };
            let Some(last) = last_in_row[cut_row] else {
                continue;
            };
            if !(kept[cut_row] >= min_width) || kept[cut_row] >= placed[last].width {
                continue;
            }
            placed[last].width = kept[cut_row];
            row = Some(cut_row);
        }
        let row = row.unwrap();
        placed[i] = Placed {
            row: row as i32,
            left,
            width,
        };
        last_in_row[row] = Some(i);
    }
    placed
}

/// The bar's widths (px) that decide whether its middle (the time and the map view's steps) goes in the row's centre.
#[derive(Clone, Copy, Debug)]
pub struct BarWidths {
    pub row: f64,
    pub mid: f64,
    pub right: f64,
    /// The left group's least width.
    pub left: f64,
    pub gap: f64,
}

pub const BAR_GAP: f64 = 8.0;

pub fn center_layout(on: bool, widths: BarWidths) -> bool {
    if !on || widths.row.is_nan() || widths.row <= 0.0 {
        return false;
    }
    let half = (widths.row - widths.mid) / 2.0 - widths.gap;
    half >= widths.right && half >= widths.left
}

/// The setting beatTime ("mapView", "always" or "off"): whether the bar shows the current beat.
pub fn beats_shown(mode: Option<&str>, map_view: bool) -> bool {
    mode == Some("always") || (mode == Some("mapView") && map_view)
}

/// Fixed three decimals so the readout keeps its width, rounded to the thousandth first: a step lands on its grid line
/// within f32 error, which must read x.000, never x.999. Empty when not finite.
pub fn format_beat(beat: f64) -> String {
    if !beat.is_finite() {
        return String::new();
    }
    let rounded = js_round(beat * 1000.0) / 1000.0;
    js_to_fixed(if rounded == 0.0 { 0.0 } else { rounded }, 3)
}

/// The setting environmentEffects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvironmentEffects {
    All,
    StrobeFilter,
    Off,
}

impl EnvironmentEffects {
    pub fn as_str(self) -> &'static str {
        match self {
            EnvironmentEffects::All => "all",
            EnvironmentEffects::StrobeFilter => "strobeFilter",
            EnvironmentEffects::Off => "none",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            EnvironmentEffects::All => "All effects",
            EnvironmentEffects::StrobeFilter => "Strobe filter",
            EnvironmentEffects::Off => "No effects",
        }
    }
}

#[derive(Debug)]
pub struct UnknownEnvironmentEffects;

impl std::str::FromStr for EnvironmentEffects {
    type Err = UnknownEnvironmentEffects;

    fn from_str(value: &str) -> Result<EnvironmentEffects, UnknownEnvironmentEffects> {
        [
            EnvironmentEffects::All,
            EnvironmentEffects::StrobeFilter,
            EnvironmentEffects::Off,
        ]
        .into_iter()
        .find(|effects| effects.as_str() == value)
        .ok_or(UnknownEnvironmentEffects)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectsToggle {
    pub on: bool,
    pub label: &'static str,
    /// None: a map's settings request holds the value; the button opens the settings instead.
    pub next: Option<EnvironmentEffects>,
}

impl EffectsToggle {
    pub fn title(&self) -> String {
        match self.next {
            None => format!(
                "Environment effects: {}, set by this map (Settings: Revert)",
                self.label
            ),
            Some(next) => format!(
                "Environment effects: {} (click: {})",
                self.label,
                next.label()
            ),
        }
    }
}

/// A value that is not one of the three counts as All effects.
pub fn effects_toggle(
    value: Option<EnvironmentEffects>,
    last_on: EnvironmentEffects,
    held: bool,
) -> EffectsToggle {
    let value = value.unwrap_or(EnvironmentEffects::All);
    let on = value != EnvironmentEffects::Off;
    let next = if held {
        None
    } else if on {
        Some(EnvironmentEffects::Off)
    } else if last_on == EnvironmentEffects::StrobeFilter {
        Some(EnvironmentEffects::StrobeFilter)
    } else {
        Some(EnvironmentEffects::All)
    };
    EffectsToggle {
        on,
        label: value.label(),
        next,
    }
}

/// The toggle with the last value that had effects on, which a click from No effects goes back to.
#[derive(Clone, Copy, Debug)]
pub struct EffectsButton {
    last_on: EnvironmentEffects,
}

impl Default for EffectsButton {
    fn default() -> EffectsButton {
        EffectsButton {
            last_on: EnvironmentEffects::All,
        }
    }
}

impl EffectsButton {
    pub fn state(&mut self, value: Option<EnvironmentEffects>, held: bool) -> EffectsToggle {
        if let Some(on @ (EnvironmentEffects::All | EnvironmentEffects::StrobeFilter)) = value {
            self.last_on = on;
        }
        effects_toggle(value, self.last_on, held)
    }
}

pub fn bookmark_color(color: Option<[f64; 4]>) -> ([u8; 3], bool) {
    let [r, g, b, _] = color.unwrap_or(NO_BOOKMARK_COLOR);
    let to_byte = |channel: f64| js_round(channel.clamp(0.0, 1.0) * 255.0) as u8;
    let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    (
        [to_byte(r), to_byte(g), to_byte(b)],
        luminance > DARK_TEXT_LUMINANCE,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beats_as_the_bar_shows_them() {
        let formatted: Vec<String> = [
            0.0,
            12.5,
            1.0 / 3.0,
            12.0625,
            12.999_999_6,
            12.0005,
            1e-9,
            -1e-9,
            -0.25,
            f64::NAN,
            f64::INFINITY,
        ]
        .map(format_beat)
        .into();
        assert_eq!(
            formatted,
            [
                "0.000", "12.500", "0.333", "12.063", "13.000", "12.001", "0.000", "0.000",
                "-0.250", "", ""
            ]
        );
        assert!(beats_shown(Some("always"), false));
        assert!(beats_shown(Some("mapView"), true));
        assert!(!beats_shown(Some("mapView"), false));
        assert!(!beats_shown(Some("off"), true));
        assert!(!beats_shown(None, true));
    }

    #[test]
    fn steps_on_the_region_grid() {
        assert_eq!(step_beat(105.0, 0.25, 1, &[0.0]), 105.25);
        assert_eq!(step_beat(15.9, 0.25, 1, &[0.0, 16.1]), 16.0);
        assert_eq!(step_beat(16.0, 0.25, 1, &[0.0, 16.1]), 16.1);
        assert_eq!(step_beat(16.1, 1.0, -1, &[0.0, 16.1]), 16.0);
    }

    #[test]
    fn reads_the_stored_boxes() {
        assert_eq!(parse_precision(Some("[[2,9],[1,64]]")), [[2, 9], [1, 64]]);
        assert_eq!(parse_precision(Some("[[2,9],[1,65]]")), DEFAULT_PRECISION);
        assert_eq!(
            parse_precision(Some("[[\"2\",9],[1,6]]")),
            DEFAULT_PRECISION
        );
        assert_eq!(parse_precision(None), DEFAULT_PRECISION);
        assert_eq!(precision_text(&[[2, 9], [1, 64]]), "[[2,9],[1,64]]");
    }
}
