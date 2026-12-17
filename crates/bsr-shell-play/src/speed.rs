//! The replay speed: the user's base speed, the replay's own speed, and the speed the song runs at, slowed around the
//! chosen mistakes ("Slow-mo on mistakes"). At a modifier's speed (SS / FS / SF) the bar's button shows its name.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_max, js_min, js_number, js_parse_float, js_round};

use crate::timeline::{Marker, MarkerKind};

const SPEED_PRESETS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedModifier {
    SlowerSong,
    FasterSong,
    SuperFastSong,
}

impl SpeedModifier {
    pub const ALL: [SpeedModifier; 3] = [
        SpeedModifier::SlowerSong,
        SpeedModifier::FasterSong,
        SpeedModifier::SuperFastSong,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            SpeedModifier::SlowerSong => "SS",
            SpeedModifier::FasterSong => "FS",
            SpeedModifier::SuperFastSong => "SF",
        }
    }

    pub const fn speed(self) -> f64 {
        match self {
            SpeedModifier::SlowerSong => 0.85,
            SpeedModifier::FasterSong => 1.2,
            SpeedModifier::SuperFastSong => 1.5,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            SpeedModifier::SlowerSong => "Slower Song",
            SpeedModifier::FasterSong => "Faster Song",
            SpeedModifier::SuperFastSong => "Super Fast Song",
        }
    }

    /// The modifier at that speed.
    pub fn at(speed: f64) -> Option<SpeedModifier> {
        SpeedModifier::ALL
            .into_iter()
            .find(|m| (speed - m.speed()).abs() < 1e-4)
    }
}

/// The recorded practice speed, else the SS / FS / SF modifier's (the last one listed of the three), else 1; with the
/// modifier whose speed it is.
pub fn replay_speed(speed: Option<f64>, modifiers: &str) -> (f64, Option<SpeedModifier>) {
    if let Some(speed) = speed.filter(|s| *s > 0.0001) {
        return (speed, None);
    }
    let listed: Vec<&str> = modifiers.split(',').collect();
    let mut found = (1.0, None);
    for m in SpeedModifier::ALL {
        if listed.contains(&m.code()) {
            found = (m.speed(), Some(m));
        }
    }
    found
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub label: String,
    pub value: f64,
    /// The replay's own modifier.
    pub modifier: bool,
}

impl Preset {
    pub fn title(&self) -> String {
        if self.modifier {
            format!(
                "The replay's {} modifier ({})",
                self.label,
                x_label(self.value)
            )
        } else {
            x_label(self.value)
        }
    }
}

fn x_label(speed: f64) -> String {
    format!("{}x", js_number(speed))
}

/// The speed control's texts at a base speed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpeedTexts {
    /// The bar's button: the modifier's code at its speed.
    pub button: String,
    /// The popover's and the Player tab's: "1.5x (SF)".
    pub label: String,
    pub title: String,
}

pub fn speed_texts(base: f64) -> SpeedTexts {
    let modifier = SpeedModifier::at(base);
    SpeedTexts {
        button: modifier.map_or_else(|| x_label(base), |m| m.code().into()),
        label: x_label(base) + &modifier.map_or_else(String::new, |m| format!(" ({})", m.code())),
        title: format!(
            "Replay speed: {}{}x (- / +)",
            modifier.map_or_else(String::new, |m| format!("{}, ", m.name())),
            js_number(base)
        ),
    }
}

/// The presets, with the replay's own modifier among them, by speed.
pub fn presets(replay_modifier: Option<SpeedModifier>) -> Vec<Preset> {
    let mut presets: Vec<Preset> = SPEED_PRESETS
        .iter()
        .map(|&value| Preset {
            label: x_label(value),
            value,
            modifier: false,
        })
        .collect();
    if let Some(m) = replay_modifier {
        presets.push(Preset {
            label: m.code().into(),
            value: m.speed(),
            modifier: true,
        });
    }
    presets.sort_by(|a, b| a.value.total_cmp(&b.value));
    presets
}

/// A base speed as set: 4 decimals.
pub fn rounded(speed: f64) -> f64 {
    js_round(speed * 10000.0) / 10000.0
}

/// The wheel over a slider (0.01) or the bar's button (0.05).
pub fn wheeled(from: f64, up: bool, step: f64) -> f64 {
    js_max(0.0, js_min(2.0, from + if up { step } else { -step }))
}

/// The - / + keys: 0.1 (Shift: 0.01), within 0..2.
pub fn stepped(base: f64, up: bool, fine: bool) -> f64 {
    let change = if fine { 0.01 } else { 0.1 };
    if up {
        js_min(base + change, 2.0)
    } else {
        js_max(base - change, 0.0)
    }
}

/// The Slow-mo on mistakes settings, as the page reads them.
#[derive(Clone, Debug, PartialEq)]
pub struct SlowMo {
    pub on: bool,
    /// offsetSlowBeginning / offsetSlowEnding: from the mistake, s.
    pub begin: f64,
    pub end: f64,
    pub on_miss: bool,
    pub on_bad_cut: bool,
    pub on_bomb: bool,
    /// speedSlow: the multiplier, at least 0.01.
    pub slow: f64,
}

pub const SLOW_MO_KEYS: [&str; 7] = [
    "autoSpeedControls",
    "offsetSlowBeginning",
    "offsetSlowEnding",
    "slowOnMiss",
    "slowOnBadCut",
    "slowOnBomb",
    "speedSlow",
];

impl SlowMo {
    /// `get`: a setting's value (None: undefined).
    pub fn read(get: impl Fn(&str) -> Option<Json>) -> SlowMo {
        let truthy = |key: &str| get(key).is_some_and(|v| v.truthy());
        // parseFloat(String(value || fallback))
        let number = |key: &str, fallback: f64| {
            get(key)
                .filter(Json::truthy)
                .map_or(fallback, |v| js_parse_float(&v.to_js_string()))
        };
        SlowMo {
            on: truthy("autoSpeedControls"),
            begin: number("offsetSlowBeginning", 0.0),
            end: number("offsetSlowEnding", 0.0),
            on_miss: truthy("slowOnMiss"),
            on_bad_cut: truthy("slowOnBadCut"),
            on_bomb: truthy("slowOnBomb"),
            slow: js_max(0.01, number("speedSlow", 0.2)),
        }
    }

    fn slows(&self, kind: MarkerKind) -> bool {
        match kind {
            MarkerKind::Miss => self.on_miss,
            MarkerKind::BadCut => self.on_bad_cut,
            MarkerKind::Bomb => self.on_bomb,
            _ => false,
        }
    }

    /// [mistake + begin, mistake + end] around the chosen mistakes, merged.
    pub fn windows(&self, markers: &[Marker]) -> Vec<[f64; 2]> {
        if !self.on {
            return Vec::new();
        }
        let mut windows: Vec<[f64; 2]> = markers
            .iter()
            .filter(|marker| self.slows(marker.kind))
            .map(|marker| {
                let start = js_max(0.0, marker.time + self.begin);
                [start, js_max(start, marker.time + self.end)]
            })
            .collect();
        windows.sort_by(|a, b| js_sort_order(a[0] - b[0]));
        let mut merged: Vec<[f64; 2]> = Vec::new();
        for window in windows {
            match merged.last_mut() {
                Some(current) if window[0] <= current[1] => {
                    current[1] = js_max(current[1], window[1])
                }
                _ => merged.push(window),
            }
        }
        merged
    }
}

/// Array.prototype.sort's comparator result: NaN as equal.
fn js_sort_order(difference: f64) -> std::cmp::Ordering {
    if difference < 0.0 {
        std::cmp::Ordering::Less
    } else if difference > 0.0 {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
}

/// What a frame's update changed.
#[derive(Clone, Debug, PartialEq)]
pub struct SpeedUpdate {
    /// The song's new speed.
    pub set_speed: Option<f64>,
    /// The bar's effective speed in a mistake's window ("0.2x"), else "".
    pub effective: String,
}

/// The speed's state: the base, the replay's own modifier offered among the presets, the mistakes' slow windows.
#[derive(Clone, Debug)]
pub struct Speed {
    pub base: f64,
    pub replay_modifier: Option<SpeedModifier>,
    slow_mo: SlowMo,
    windows: Vec<[f64; 2]>,
    last_effective: Option<f64>,
}

impl Speed {
    pub fn new(slow_mo: SlowMo) -> Speed {
        Speed {
            base: 1.0,
            replay_modifier: None,
            slow_mo,
            windows: Vec::new(),
            last_effective: None,
        }
    }

    /// The base (4 decimals); the song's speed at `song_time` to set.
    pub fn set(&mut self, speed: f64, song_time: f64) -> f64 {
        self.base = rounded(speed);
        self.effective_speed(song_time)
    }

    /// A new load: no replay modifier, no windows.
    pub fn reset(&mut self) {
        self.replay_modifier = None;
        self.windows.clear();
    }

    /// Without ?speed (`from_url`): the replay's own speed (see [`replay_speed`]), marked among the presets; the speed to
    /// [`Speed::set`].
    pub fn replay(&mut self, speed: Option<f64>, modifiers: &str, from_url: bool) -> Option<f64> {
        if from_url {
            return None;
        }
        let (speed, modifier) = replay_speed(speed, modifiers);
        if modifier.is_some() {
            self.replay_modifier = modifier;
        }
        Some(speed)
    }

    pub fn presets(&self) -> Vec<Preset> {
        presets(self.replay_modifier)
    }

    pub fn texts(&self) -> SpeedTexts {
        speed_texts(self.base)
    }

    pub fn is_preset(&self, value: f64) -> bool {
        (value - self.base).abs() < 1e-4
    }

    /// The settings changed; the windows are made again by [`Speed::set_markers`].
    pub fn set_slow_mo(&mut self, slow_mo: SlowMo) {
        self.slow_mo = slow_mo;
    }

    /// The timeline's markers (None: no timeline yet) as the slow windows.
    pub fn set_markers(&mut self, markers: Option<&[Marker]>) {
        self.windows = markers.map_or_else(Vec::new, |markers| self.slow_mo.windows(markers));
    }

    pub fn windows(&self) -> &[[f64; 2]] {
        &self.windows
    }

    /// How far into a slow window.
    fn window_offset(&self, time: f64) -> Option<f64> {
        self.windows
            .iter()
            .find(|window| time >= window[0] && time <= window[1])
            .map(|window| time - window[0])
    }

    /// The base times the slow multiplier, ramped in over |offsetSlowBeginning| / 3.
    pub fn effective_speed(&self, song_time: f64) -> f64 {
        let slow_mo = &self.slow_mo;
        if !slow_mo.on {
            return self.base;
        }
        let Some(into) = self.window_offset(song_time) else {
            return self.base;
        };
        let ramp = slow_mo.begin.abs() / 3.0;
        let multiplier = if into < ramp {
            (into / ramp) * slow_mo.slow + (1.0 - into / ramp)
        } else {
            slow_mo.slow
        };
        self.base * multiplier
    }

    /// How long the song from `from` to `to` plays: each moment at its effective speed.
    pub fn video_seconds(&self, from: f64, to: f64) -> f64 {
        if !(to > from) {
            return 0.0;
        }
        let mut seconds = to - from;
        if self.slow_mo.on {
            let ramp = self.slow_mo.begin.abs() / 3.0;
            for window in &self.windows {
                let (a, b) = (window[0].max(from), window[1].min(to));
                if b > a {
                    seconds +=
                        slowed(a - window[0], b - window[0], ramp, self.slow_mo.slow) - (b - a);
                }
            }
        }
        seconds / self.base.max(0.01)
    }

    pub fn update(&mut self, frame_time: f64, song_time: f64) -> SpeedUpdate {
        let effective = self.effective_speed(song_time);
        let set_speed = (self.last_effective != Some(effective)).then(|| {
            self.last_effective = Some(effective);
            effective
        });
        let label = if self.window_offset(frame_time).is_some() {
            format!("{}x", js_number(js_round(effective * 100.0) / 100.0))
        } else {
            String::new()
        };
        SpeedUpdate {
            set_speed,
            effective: label,
        }
    }
}

/// The time a window's stretch from `u0` to `u1` (into it) plays for at base speed 1: the multiplier ramps from 1 to
/// `slow` over `ramp`, then holds.
fn slowed(u0: f64, u1: f64, ramp: f64, slow: f64) -> f64 {
    let mut seconds = 0.0;
    if u0 < ramp {
        let (lo, hi) = (u0, u1.min(ramp));
        let k = (slow - 1.0) / ramp;
        seconds += if k.abs() < 1e-12 {
            hi - lo
        } else {
            ((1.0 + k * hi).ln() - (1.0 + k * lo).ln()) / k
        };
    }
    if u1 > ramp {
        seconds += (u1 - u0.max(ramp)) / slow;
    }
    seconds
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speed(base: f64, slow_mo: bool, windows: Vec<[f64; 2]>) -> Speed {
        let mut speed = Speed::new(SlowMo {
            on: slow_mo,
            begin: -0.4,
            end: 1.0,
            on_miss: true,
            on_bad_cut: true,
            on_bomb: true,
            slow: 0.2,
        });
        speed.base = base;
        speed.windows = windows;
        speed
    }

    fn integrated(speed: &Speed, from: f64, to: f64) -> f64 {
        let steps = 400_000;
        let h = (to - from) / steps as f64;
        (0..steps)
            .map(|i| h / speed.effective_speed(from + (i as f64 + 0.5) * h))
            .sum()
    }

    #[test]
    fn video_seconds_without_slow_windows() {
        assert!(
            (speed(1.5, false, vec![[10.0, 11.4]]).video_seconds(2.0, 92.0) - 60.0).abs() < 1e-9
        );
        assert!((speed(1.0, true, Vec::new()).video_seconds(0.0, 30.0) - 30.0).abs() < 1e-9);
        assert_eq!(speed(1.0, false, Vec::new()).video_seconds(5.0, 5.0), 0.0);
    }

    #[test]
    fn video_seconds_matches_the_effective_speed() {
        let s = speed(1.2, true, vec![[10.0, 11.4], [20.0, 20.05], [39.9, 42.0]]);
        for (from, to) in [(0.0, 40.0), (10.05, 20.02), (10.2, 10.3), (0.0, 50.0)] {
            let (exact, sum) = (s.video_seconds(from, to), integrated(&s, from, to));
            // the midpoint sum's error at a window's end, where the speed jumps
            assert!(
                (exact - sum).abs() < 5e-4,
                "{from}..{to}: {exact} against {sum}"
            );
        }
    }
}
