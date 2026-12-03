//! web/map-view.js's pure parts: the two seek precision boxes (values 1..64), the wheel's beat steps along the map's
//! BPM regions (a step lands on its region's grid and never steps over a region start), wheel events into steps, the
//! bookmarks' lookups and the timeline's label rows.

use crate::json::{self, Json};

pub const PRECISION_MIN: u32 = 1;
pub const PRECISION_MAX: u32 = 64;
/// Box 1 = 1 / 4 beat (the wheel), box 2 = 4 / 64 (Ctrl + wheel).
pub const DEFAULT_PRECISION: [[u32; 2]; 2] = [[1, 4], [4, 64]];
/// The page's localStorage key.
pub const STORAGE_KEY: &str = "bsr.seekPrecision";

/// JS Math.round: halves up, -0.5 to -0.
pub fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// Rounded and clamped to 1..64; None when not finite.
pub fn clamp_value(v: f64) -> Option<u32> {
    let n = js_round(v);
    if !n.is_finite() {
        return None;
    }
    Some(n.clamp(PRECISION_MIN as f64, PRECISION_MAX as f64) as u32)
}

/// A typed value; empty is None.
pub fn clamp_text(text: &str) -> Option<u32> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    // The field takes digits only; anything else is NaN.
    let n: f64 = if t.bytes().all(|c| c.is_ascii_digit() || c == b'.') { t.parse().ok()? } else { return None };
    clamp_value(n)
}

/// Doubled or halved (rounded: 3 -> 2, 1 stays 1).
pub fn scale_value(v: u32, up: bool) -> u32 {
    let v = v as f64;
    clamp_value(if up { v * 2.0 } else { 1f64.max(js_round(v / 2.0)) }).unwrap_or(PRECISION_MIN)
}

pub fn nudge_value(v: u32, up: bool) -> u32 {
    clamp_value(v as f64 + if up { 1.0 } else { -1.0 }).unwrap_or(PRECISION_MIN)
}

/// The stored boxes ([[n, d], [n, d]], every value a whole number in 1..64), else the defaults.
pub fn parse_precision(text: Option<&str>) -> [[u32; 2]; 2] {
    let parsed = text.and_then(|t| json::parse(t).ok());
    let read = |v: &Json| -> Option<[[u32; 2]; 2]> {
        let boxes = v.as_array()?;
        if boxes.len() != 2 {
            return None;
        }
        let mut out = [[0u32; 2]; 2];
        for (b, slot) in boxes.iter().zip(out.iter_mut()) {
            let parts = b.as_array()?;
            if parts.len() != 2 {
                return None;
            }
            for (p, s) in parts.iter().zip(slot.iter_mut()) {
                let Json::Num(x) = p else { return None };
                if clamp_value(*x).map(|c| c as f64) != Some(*x) {
                    return None;
                }
                *s = *x as u32;
            }
        }
        Some(out)
    };
    parsed.as_ref().and_then(read).unwrap_or(DEFAULT_PRECISION)
}

pub fn precision_text(values: &[[u32; 2]; 2]) -> String {
    format!("[[{},{}],[{},{}]]", values[0][0], values[0][1], values[1][0], values[1][1])
}

/// The box's label: "n" for a whole beat count over 1, else "n/d".
pub fn fraction(v: [u32; 2]) -> String {
    if v[1] == 1 { v[0].to_string() } else { format!("{}/{}", v[0], v[1]) }
}

/// One wheel step of `step` beats (`dir` +1 later / -1 earlier) on the grid of the BPM region holding `beat`
/// (`origins`: the regions' first beats, ascending, the first 0). Never before beat 0.
pub fn step_beat(beat: f64, step: f64, dir: i32, origins: &[f64]) -> f64 {
    if !(step > 0.0) {
        return beat;
    }
    let origins = if origins.is_empty() { &[0.0][..] } else { origins };
    let eps = 1e-3;
    let mut i = 0;
    while i + 1 < origins.len() && origins[i + 1] <= beat + eps {
        i += 1;
    }
    let o = origins[i];
    let k = (beat - o) / step;
    let ke = eps / step;
    if dir > 0 {
        let mut target = o + ((k + ke).floor() + 1.0) * step;
        if i + 1 < origins.len() && origins[i + 1] < target - eps {
            target = origins[i + 1];
        }
        return target;
    }
    let target = o + ((k - ke).ceil() - 1.0) * step;
    if target < o - eps {
        if i == 0 {
            return 0f64.max(target);
        }
        let p = origins[i - 1];
        let back = p + (((o - p) / step - ke).ceil() - 1.0) * step;
        return p.max(back);
    }
    target
}

/// A WheelEvent: deltas in px, lines or pages by `mode` 0 / 1 / 2.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wheel {
    pub delta_y: f64,
    pub delta_x: f64,
    pub shift: bool,
    pub mode: u32,
}

/// A mouse notch (|delta| >= 50 px) is one step; small deltas (a touchpad) add up to 100 px per step, forgotten after
/// 400 ms of quiet. Wheel up = later in the song.
#[derive(Clone, Debug)]
pub struct WheelSteps {
    acc: f64,
    at: f64,
}

impl Default for WheelSteps {
    fn default() -> Self {
        WheelSteps { acc: 0.0, at: f64::NEG_INFINITY }
    }
}

impl WheelSteps {
    /// +1, -1 or 0; `now` in ms.
    pub fn take(&mut self, e: Wheel, now: f64) -> i32 {
        let mut d = if e.delta_y != 0.0 { e.delta_y } else if e.shift { e.delta_x } else { 0.0 };
        if e.mode == 1 {
            d *= 40.0;
        } else if e.mode == 2 {
            d *= 800.0;
        }
        if d == 0.0 || d.is_nan() {
            return 0;
        }
        if now - self.at > 400.0 {
            self.acc = 0.0;
        }
        self.at = now;
        if d.abs() >= 50.0 {
            self.acc = 0.0;
            return if d < 0.0 { 1 } else { -1 };
        }
        self.acc += d;
        if self.acc.abs() < 100.0 {
            return 0;
        }
        let s = if self.acc < 0.0 { 1 } else { -1 };
        self.acc = 0.0;
        s
    }
}

/// The first bookmark more than 10 ms after `t`; `times` ascending.
pub fn bookmark_after(times: &[f64], t: f64) -> Option<usize> {
    times.iter().position(|&b| b > t + 0.01)
}

/// The last bookmark before `t - tolerance` (0.4 s while playing, so "previous" right after a jump goes one further).
pub fn bookmark_before(times: &[f64], t: f64, tolerance: f64) -> Option<usize> {
    times.iter().rposition(|&b| b < t - tolerance)
}

/// Px along the track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// 0 lower, 1 upper, -1 left out.
    pub row: i32,
    pub left: f64,
    pub width: f64,
}

/// Left to right, each label starts at its tick (past the track's end: right-anchored at its tick, else cut at the
/// end) on the lower row if free, else the upper; when neither is, the row whose last name gives way the most is cut
/// back to this tick (keeping at least `min_width` px; infinity: whole names only), else the label is left out.
/// `items`: (x, width) by x.
pub fn place_labels(items: &[(f64, f64)], track_width: f64, gap: f64, min_width: f64) -> Vec<Placed> {
    let mut out: Vec<Placed> = items.iter().map(|&(x, _)| Placed { row: -1, left: x, width: 0.0 }).collect();
    let mut last: [Option<usize>; 2] = [None, None];
    for (i, &(x, w)) in items.iter().enumerate() {
        let end = |out: &[Placed], r: usize| last[r].map_or(f64::NEG_INFINITY, |k| out[k].left + out[k].width);
        let mut left = x;
        let mut width = w;
        if left + width > track_width {
            if x - w >= 0.0 {
                left = x - w;
            } else {
                width = track_width - x;
            }
        }
        if !(width > 0.0) || (width < w && width < min_width) {
            continue;
        }
        let mut row = [0usize, 1].into_iter().find(|&r| left >= end(&out, r) + gap);
        if row.is_none() {
            // The width each row's last name keeps when cut back to this one's start.
            let keep = [0usize, 1].map(|r| last[r].map_or(f64::NEG_INFINITY, |k| left - gap - out[k].left));
            let r = if keep[1] > keep[0] { 1 } else { 0 };
            let Some(prev) = last[r] else { continue };
            if !(keep[r] >= min_width) || keep[r] >= out[prev].width {
                continue;
            }
            out[prev].width = keep[r];
            row = Some(r);
        }
        let r = row.unwrap();
        out[i] = Placed { row: r as i32, left, width };
        last[r] = Some(i);
    }
    out
}

/// A bookmark colour (grey without one) as 8-bit RGB, and whether dark text reads on it.
pub fn bookmark_color(color: Option<[f64; 4]>) -> ([u8; 3], bool) {
    let c = color.unwrap_or([0.62, 0.62, 0.66, 1.0]);
    let to = |v: f64| js_round(v.clamp(0.0, 1.0) * 255.0) as u8;
    let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    ([to(c[0]), to(c[1]), to(c[2])], lum > 0.55)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_on_the_region_grid() {
        // A step never jumps over a region start; back from one: the previous region's last point.
        assert_eq!(step_beat(105.0, 0.25, 1, &[0.0]), 105.25);
        assert_eq!(step_beat(15.9, 0.25, 1, &[0.0, 16.1]), 16.0);
        assert_eq!(step_beat(16.0, 0.25, 1, &[0.0, 16.1]), 16.1);
        assert_eq!(step_beat(16.1, 1.0, -1, &[0.0, 16.1]), 16.0);
    }

    #[test]
    fn reads_the_stored_boxes() {
        assert_eq!(parse_precision(Some("[[2,9],[1,64]]")), [[2, 9], [1, 64]]);
        assert_eq!(parse_precision(Some("[[2,9],[1,65]]")), DEFAULT_PRECISION);
        assert_eq!(parse_precision(Some("[[\"2\",9],[1,6]]")), DEFAULT_PRECISION);
        assert_eq!(parse_precision(None), DEFAULT_PRECISION);
        assert_eq!(precision_text(&[[2, 9], [1, 64]]), "[[2,9],[1,64]]");
    }
}
