//! The Player tab's jump distance slider (web/gameplay.js GameView). Moving it switches "Note jump" to Fixed distance.

use bsr_shell::json::Json;
use bsr_shell::settings_apply::{Call, JUMP_DISTANCE};
use serde_json::json;

use super::App;

#[derive(Default)]
pub(super) struct Jd {
    pub value: f64,
    pub default: Option<f64>,
    njs_events: bool,
    pub vnjs: Option<f64>,
    vnjs_at: f64,
    /// The slider moved: the copied link carries its value.
    pub changed: bool,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct JdView {
    pub value: f64,
    pub default: Option<f64>,
    pub vnjs: Option<f64>,
    pub label: String,
}

impl App {
    /// GameView.reset
    pub(super) fn jd_new_load(&mut self) {
        self.jd = Jd {
            label: "-".into(),
            value: self.jd.value,
            ..Jd::default()
        };
    }

    /// GameView.sessionStarted: jump settings apply to the session from now on.
    pub(super) fn jd_session(&mut self) {
        self.applier.session = true;
        let info = self.player.jump_info(0.0);
        if info.len() < 4 {
            return;
        }
        self.jd.default = Some(info[1] as f64);
        self.jd.njs_events = info[3] > 0.0;
        self.jd.value = info[0] as f64;
        self.applier.slider_jd = self.jd.value;
        self.jd_label();
    }

    /// GameView.showLabel: the JD set (the recorded one under Recorded), '-' for the map's own.
    fn jd_label(&mut self) {
        let info = self.player.jump_info(0.0);
        if info.len() < 5 {
            return;
        }
        let (jd, recorded, over) = (info[0] as f64, info[2] as f64, info[4] as f64);
        let kind = self
            .settings
            .get("noteJumpType")
            .and_then(Json::as_str)
            .unwrap_or("replay")
            .to_owned();
        let set = if over > 0.0 {
            Some(over)
        } else if kind == "replay" {
            (recorded > 0.0).then_some(recorded)
        } else {
            Some(jd)
        };
        self.jd.label = set.map_or_else(|| "-".into(), |v| bsr_shell::json::js_to_fixed(v, 2));
        if kind != "distance" {
            self.jd.value = jd;
        }
    }

    pub fn jd_input(&mut self, v: f64) {
        self.jd.value = v;
        self.jd.label = bsr_shell::json::js_to_fixed(v, 2);
        self.jd.changed = true;
        self.applier.slider_jd = v;
        if !self.settings.is("noteJumpType", "distance") {
            // Its listeners apply the slider's distance.
            self.set("noteJumpType", Json::str("distance"));
        } else if self.applier.session {
            self.dispatch(vec![Call::SetJump {
                kind: JUMP_DISTANCE,
                value: v,
            }]);
        }
        self.jd_label();
        self.event("jd", json!({"value": v, "label": self.jd.label}));
    }

    /// The default JD's mark: a fixed distance at the map's default.
    pub fn jd_default(&mut self) {
        let Some(d) = self.jd.default else { return };
        self.jd_input(d);
        self.jd.changed = false;
    }

    /// GameView.update: the effective JD while the map's NJS events change it, every 100 ms.
    pub(super) fn jd_tick(&mut self, t: f64) {
        let now = self.ms();
        if !self.applier.session || !self.jd.njs_events || now - self.jd.vnjs_at < 100.0 {
            return;
        }
        self.jd.vnjs_at = now;
        if let Some(jd) = self.player.jump_info(t as f32).first().map(|j| *j as f64) {
            if self.jd.vnjs.is_none_or(|v| (jd - v).abs() >= 0.005) {
                self.jd.vnjs = Some(jd);
            }
        }
    }

    /// GameView.urlParam: the slider's once moved, else the URL's.
    pub(super) fn jd_url_param(&self) -> Option<String> {
        if self.jd.changed && self.jd.label != "-" {
            return Some(self.jd.label.clone());
        }
        self.opts.jd.map(bsr_shell::json::js_number)
    }

    pub(super) fn jd_view(&self) -> Option<JdView> {
        self.applier.session.then(|| JdView {
            value: self.jd.value,
            default: self.jd.default,
            vnjs: self.jd.vnjs,
            label: self.jd.label.clone(),
        })
    }
}
