use bsr_shell_core::json::Json;
use bsr_shell_play::settings_apply::{Call, JumpKind};
use serde_json::json;

use super::App;
use crate::app::setting_keys as keys;

/// The Player tab's jump distance slider; moving it switches "Note jump" to Fixed distance.
#[derive(Default)]
pub(super) struct JumpState {
    pub value: f64,
    pub default: Option<f64>,
    njs_events: bool,
    /// The effective distance while the map's NJS events change it.
    pub varying: Option<f64>,
    varying_at: f64,
    /// The copied link carries a moved slider's value.
    pub changed: bool,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct JumpDistanceView {
    pub value: f64,
    pub default: Option<f64>,
    pub varying_njs: Option<f64>,
    pub label: String,
}

impl App {
    pub(super) fn jump_new_load(&mut self) {
        self.jump = JumpState {
            label: "-".into(),
            value: self.jump.value,
            ..JumpState::default()
        };
    }

    /// From the session on, jump settings apply to it.
    pub(super) fn jump_session(&mut self) {
        self.applier.session = true;
        let info = self.player.jump_info(0.0);
        if info.len() < 4 {
            return;
        }
        self.jump.default = Some(info[1] as f64);
        self.jump.njs_events = info[3] > 0.0;
        self.jump.value = info[0] as f64;
        self.applier.slider_jd = self.jump.value;
        self.jump_label();
    }

    /// The distance set (the recorded one under Recorded), '-' for the map's own.
    fn jump_label(&mut self) {
        let info = self.player.jump_info(0.0);
        if info.len() < 5 {
            return;
        }
        let (distance, recorded, overridden) = (info[0] as f64, info[2] as f64, info[4] as f64);
        let kind = self
            .settings
            .get(keys::NOTE_JUMP_TYPE)
            .and_then(Json::as_str)
            .unwrap_or("replay")
            .to_owned();
        let set = if overridden > 0.0 {
            Some(overridden)
        } else if kind == "replay" {
            (recorded > 0.0).then_some(recorded)
        } else {
            Some(distance)
        };
        self.jump.label =
            set.map_or_else(|| "-".into(), |v| bsr_shell_core::number::js_to_fixed(v, 2));
        if kind != "distance" {
            self.jump.value = distance;
        }
    }

    pub fn jump_distance_input(&mut self, value: f64) {
        self.jump.value = value;
        self.jump.label = bsr_shell_core::number::js_to_fixed(value, 2);
        self.jump.changed = true;
        self.applier.slider_jd = value;
        if !self.settings.is(keys::NOTE_JUMP_TYPE, "distance") {
            // Its listeners apply the slider's distance.
            self.set(keys::NOTE_JUMP_TYPE, Json::str("distance"));
        } else if self.applier.session {
            self.dispatch(vec![Call::SetJump {
                kind: JumpKind::Distance.code(),
                value,
            }]);
        }
        self.jump_label();
        self.event("jd", json!({"value": value, "label": self.jump.label}));
    }

    /// A fixed distance at the map's default.
    pub fn jump_distance_default(&mut self) {
        let Some(default) = self.jump.default else {
            return;
        };
        self.jump_distance_input(default);
        self.jump.changed = false;
    }

    /// Every 100 ms while the map's NJS events change the distance.
    pub(super) fn jump_tick(&mut self, t: f64) {
        let now = self.ms();
        if !self.applier.session || !self.jump.njs_events || now - self.jump.varying_at < 100.0 {
            return;
        }
        self.jump.varying_at = now;
        if let Some(distance) = self.player.jump_info(t as f32).first().map(|j| *j as f64) {
            if self
                .jump
                .varying
                .is_none_or(|v| (distance - v).abs() >= 0.005)
            {
                self.jump.varying = Some(distance);
            }
        }
    }

    /// The slider's once moved, else the URL's.
    pub(super) fn jump_distance_url_param(&self) -> Option<String> {
        if self.jump.changed && self.jump.label != "-" {
            return Some(self.jump.label.clone());
        }
        self.opts.jd.map(bsr_shell_core::number::js_number)
    }

    pub(super) fn jump_view(&self) -> Option<JumpDistanceView> {
        self.applier.session.then(|| JumpDistanceView {
            value: self.jump.value,
            default: self.jump.default,
            varying_njs: self.jump.varying,
            label: self.jump.label.clone(),
        })
    }
}
