//! The replay's speed: bsr-shell-play's speed (the base, the replay's own speed at its session, the effective speed
//! around the chosen mistakes) over the app's audio.

use bsr_shell_core::json::Json;
use bsr_shell_play::speed::{self as rules, SlowMo, SpeedModifier, SLOW_MO_KEYS};
use bsr_shell_play::timeline::Marker;
use serde_json::json;

use super::App;

pub(super) struct Speed {
    pub(super) rules: rules::Speed,
    /// ?speed= gave the speed: the replays keep it.
    pub(super) from_url: bool,
    /// The (load, settings, timeline) the windows were made for.
    windows_for: Option<(u32, String)>,
    /// The bar's effective speed in a slow window ("0.2x"), else "".
    pub(super) slowed: String,
}

impl Default for Speed {
    fn default() -> Speed {
        Speed {
            rules: rules::Speed::new(SlowMo::read(|_| None)),
            from_url: false,
            windows_for: None,
            slowed: String::new(),
        }
    }
}

impl App {
    fn slow_mo(&self) -> SlowMo {
        SlowMo::read(|key| self.settings.get(key).cloned())
    }

    /// The base, rounded to 4 decimals; the song runs at the effective speed.
    pub fn set_speed(&mut self, rate: f64) {
        let t = self.ui_time;
        let effective = self.speed.rules.set(rate, t);
        self.audio.set_speed(effective);
        let base = self.speed.rules.base;
        self.event("speed", json!({"rate": base, "effective": effective, "modifier": SpeedModifier::at(base).map(SpeedModifier::code)}));
    }

    /// The replay's practice speed, else its SS / FS / SF modifier, else 1.
    pub(super) fn speed_on_session(&mut self) {
        self.speed.rules.reset();
        self.speed.windows_for = None;
        let info = self
            .load
            .as_ref()
            .and_then(|l| l.loader.replay_info.clone())
            .unwrap_or(serde_json::Value::Null);
        let modifiers = info["modifiers"].as_str().unwrap_or("");
        if let Some(speed) =
            self.speed
                .rules
                .replay(info["speed"].as_f64(), modifiers, self.speed.from_url)
        {
            self.set_speed(speed);
        }
    }

    /// The slow windows, redone when the load's timeline or the settings change.
    fn miss_windows(&mut self) {
        let key = SLOW_MO_KEYS
            .iter()
            .map(|k| {
                self.settings
                    .get(k)
                    .map_or_else(String::new, Json::to_js_string)
            })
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
        let slow_mo = self.slow_mo();
        self.speed.rules.set_slow_mo(slow_mo);
        let markers: Option<&[Marker]> = data.as_ref().map(|d| d.markers.as_slice());
        self.speed.rules.set_markers(markers);
    }

    /// Every frame of a loaded replay.
    pub(super) fn tick_speed(&mut self, t: f64) {
        self.miss_windows();
        let update = self.speed.rules.update(t, t);
        if let Some(effective) = update.set_speed {
            self.audio.set_speed(effective);
        }
        if update.effective.is_empty() != self.speed.slowed.is_empty() {
            self.event(
                "slowMo",
                json!({"on": !update.effective.is_empty(), "t": t, "effective": self.speed.rules.effective_speed(t)}),
            );
        }
        self.speed.slowed = update.effective;
    }

    /// --ui-script seekslow: 2 s before the first slow window.
    pub fn seek_before_slow(&mut self) {
        self.miss_windows();
        let windows = self.speed.rules.windows();
        let w = windows.first().copied();
        self.event("seekSlow", json!({"windows": windows.len(), "first": w}));
        if let Some(w) = w {
            self.seek((w[0] - 2.0).max(0.0));
        }
    }
}
