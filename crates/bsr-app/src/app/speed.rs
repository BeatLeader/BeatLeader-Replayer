//! The replay's speed: the user's base speed, the replay's own speed at its session, and the effective speed: the
//! base, or slowed to speedSlow around the chosen mistakes ("Slow motion on mistakes").

use serde_json::json;

use super::App;
use crate::app::setting_keys as keys;

pub const MODIFIER_SPEEDS: [(&str, f64, &str); 3] = [
    ("SS", 0.85, "Slower Song"),
    ("FS", 1.2, "Faster Song"),
    ("SF", 1.5, "Super Fast Song"),
];

pub fn speed_modifier(speed: f64) -> Option<(&'static str, &'static str)> {
    MODIFIER_SPEEDS
        .iter()
        .find(|m| (speed - m.1).abs() < 1e-4)
        .map(|m| (m.0, m.2))
}

pub(super) struct Speed {
    pub(super) base: f64,
    /// The replay's modifier preset: (name, speed).
    pub(super) modifier: Option<(&'static str, f64)>,
    /// ?speed= gave the speed: the replays keep it.
    pub(super) from_url: bool,
    /// The mistakes' merged slow windows, and the (load, settings) they were made for.
    windows: Vec<[f64; 2]>,
    windows_for: Option<(u32, String)>,
    last_effective: f64,
    /// In a slow window now: the bar's "→ 0.2x".
    pub(super) slowed: Option<f64>,
}

impl Default for Speed {
    fn default() -> Speed {
        Speed {
            base: 1.0,
            modifier: None,
            from_url: false,
            windows: Vec::new(),
            windows_for: None,
            last_effective: f64::NAN,
            slowed: None,
        }
    }
}

impl App {
    /// The base, rounded to 4 decimals; the song runs at the effective speed.
    pub fn set_speed(&mut self, rate: f64) {
        self.speed.base = (rate * 10000.0).round() / 10000.0;
        let t = self.ui_time;
        let effective = self.effective_speed(t);
        self.speed.last_effective = effective;
        self.audio.set_speed(effective);
        self.event("speed", json!({"rate": self.speed.base, "effective": effective, "modifier": speed_modifier(self.speed.base).map(|m| m.0)}));
    }

    /// The replay's practice speed, else its SS / FS / SF modifier, else 1.
    pub(super) fn speed_on_session(&mut self) {
        self.speed.modifier = None;
        if self.speed.from_url {
            return;
        }
        let info = self
            .load
            .as_ref()
            .and_then(|l| l.loader.replay_info.clone())
            .unwrap_or(serde_json::Value::Null);
        let mut speed = 1.0;
        if let Some(s) = info["speed"].as_f64().filter(|s| *s > 0.0001) {
            speed = s;
        } else {
            let mods = info["modifiers"].as_str().unwrap_or("");
            for (m, v, _) in MODIFIER_SPEEDS {
                if mods.split(',').any(|x| x == m) {
                    speed = v;
                    self.speed.modifier = Some((m, v));
                }
            }
        }
        self.set_speed(speed);
    }

    /// [mistake + offsetSlowBeginning, mistake + offsetSlowEnding], merged; redone when the
    /// load's timeline or the settings change.
    fn miss_windows(&mut self) {
        let s = &self.settings;
        let key = [
            keys::AUTO_SPEED_CONTROLS,
            keys::OFFSET_SLOW_BEGINNING,
            keys::OFFSET_SLOW_ENDING,
            keys::SLOW_ON_MISS,
            keys::SLOW_ON_BAD_CUT,
            keys::SLOW_ON_BOMB,
        ]
        .iter()
        .map(|k| s.get(k).map_or_else(String::new, |v| v.to_js_string()))
        .collect::<Vec<_>>()
        .join("|");
        let data = self
            .timeline
            .as_ref()
            .filter(|t| t.0 == self.serial)
            .and_then(|t| t.1.clone());
        let id = (self.serial, format!("{key}|{}", data.is_some()));
        if self.speed.windows_for.as_ref() == Some(&id) {
            return;
        }
        self.speed.windows_for = Some(id);
        self.speed.windows.clear();
        let Some(data) = data.filter(|_| s.truthy(keys::AUTO_SPEED_CONTROLS)) else {
            return;
        };
        let num = |k: &str| {
            let v = s.num(k);
            if v.is_finite() {
                v
            } else {
                0.0
            }
        };
        let (start, end) = (
            num(keys::OFFSET_SLOW_BEGINNING),
            num(keys::OFFSET_SLOW_ENDING),
        );
        let wanted = |kind: usize| match crate::ui::timeline::MARKER_TYPES[kind] {
            "miss" => s.truthy(keys::SLOW_ON_MISS),
            "badCut" => s.truthy(keys::SLOW_ON_BAD_CUT),
            "bomb" => s.truthy(keys::SLOW_ON_BOMB),
            _ => false,
        };
        let mut w: Vec<[f64; 2]> = data
            .markers
            .iter()
            .filter(|m| wanted(m.kind))
            .map(|m| {
                let a = (m.time + start).max(0.0);
                [a, a.max(m.time + end)]
            })
            .collect();
        w.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut merged: Vec<[f64; 2]> = Vec::new();
        for x in w {
            match merged.last_mut() {
                Some(cur) if x[0] <= cur[1] => cur[1] = cur[1].max(x[1]),
                _ => merged.push(x),
            }
        }
        self.speed.windows = merged;
    }

    /// How far into a slow window.
    fn in_miss_window(&self, t: f64) -> Option<f64> {
        self.speed
            .windows
            .iter()
            .find(|w| t >= w[0] && t <= w[1])
            .map(|w| t - w[0])
    }

    /// The slow multiplier ramps in over |offsetSlowBeginning| / 3.
    fn effective_speed(&self, t: f64) -> f64 {
        let s = &self.settings;
        if !s.truthy(keys::AUTO_SPEED_CONTROLS) {
            return self.speed.base;
        }
        // A falsy speedSlow is 0.2; text reads as JS parseFloat reads it.
        let slow = s
            .get(keys::SPEED_SLOW)
            .filter(|v| v.truthy())
            .map_or(0.2, |v| {
                bsr_shell_core::number::js_parse_float(&v.to_js_string())
            })
            .max(0.01);
        let Some(into) = self.in_miss_window(t) else {
            return self.speed.base;
        };
        let begin = s.num(keys::OFFSET_SLOW_BEGINNING);
        let ramp = (if begin.is_finite() { begin } else { 0.0 }).abs() / 3.0;
        let mult = if into < ramp {
            into / ramp * slow + (1.0 - into / ramp)
        } else {
            slow
        };
        self.speed.base * mult
    }

    /// Every frame of a loaded replay.
    pub(super) fn tick_speed(&mut self, t: f64) {
        self.miss_windows();
        let effective = self.effective_speed(t);
        if effective != self.speed.last_effective {
            self.speed.last_effective = effective;
            self.audio.set_speed(effective);
        }
        let slowed = self
            .in_miss_window(t)
            .map(|_| (effective * 100.0).round() / 100.0);
        if slowed.is_some() != self.speed.slowed.is_some() {
            self.event(
                "slowMo",
                json!({"on": slowed.is_some(), "t": t, "effective": effective}),
            );
        }
        self.speed.slowed = slowed;
    }

    /// --ui-script seekslow: 2 s before the first slow window.
    pub fn seek_before_slow(&mut self) {
        self.miss_windows();
        let w = self.speed.windows.first().copied();
        self.event(
            "seekSlow",
            json!({"windows": self.speed.windows.len(), "first": w}),
        );
        if let Some(w) = w {
            self.seek((w[0] - 2.0).max(0.0));
        }
    }
}
