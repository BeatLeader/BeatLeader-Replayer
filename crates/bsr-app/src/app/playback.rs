use bsr_shell_play::ending::EndAction;
use serde_json::json;

use super::App;
use crate::app::setting_keys as keys;
use crate::load::Source;

/// The end's RESTART SONG panel: a 1 x 0.27 m plane at (0, 1.1, 2), seen through `camera` ([position, rotation
/// quaternion, vertical fov]); `x`, `y` in a `width` x `height` view.
fn restart_panel_contains(camera: &[f64], x: f64, y: f64, width: f64, height: f64) -> bool {
    let inverse = [-camera[3], -camera[4], -camera[5], camera[6]];
    let focal = 1.0 / (camera[7] * std::f64::consts::PI / 360.0).tan();
    let rotate = |v: [f64; 3]| {
        let [qx, qy, qz, qw] = inverse;
        let tx = 2.0 * (qy * v[2] - qz * v[1]);
        let ty = 2.0 * (qz * v[0] - qx * v[2]);
        let tz = 2.0 * (qx * v[1] - qy * v[0]);
        [
            v[0] + qw * tx + (qy * tz - qz * ty),
            v[1] + qw * ty + (qz * tx - qx * tz),
            v[2] + qw * tz + (qx * ty - qy * tx),
        ]
    };
    let mut corners = Vec::new();
    for (u, v) in [(-0.5, 0.135), (0.5, 0.135), (0.5, -0.135), (-0.5, -0.135)] {
        let p = rotate([u - camera[0], 1.1 + v - camera[1], 2.0 - camera[2]]);
        if p[2] < 0.05 {
            return false;
        }
        corners.push((
            (focal / (width / height)) * p[0] / p[2] * width * 0.5 + width * 0.5,
            -focal * p[1] / p[2] * height * 0.5 + height * 0.5,
        ));
    }
    // Inside the convex quad: the same side of every edge.
    let sides: Vec<f64> = (0..4)
        .map(|i| {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0)
        })
        .collect();
    sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0)
}

impl App {
    /// The scene time: the held time, the start time before playback, else the song's + soundDelay.
    pub fn current_time(&mut self) -> f64 {
        if let Some(held) = self.opts.held {
            return held;
        }
        let Some(load) = &self.load else { return 0.0 };
        if !load.started {
            return load.start_time;
        }
        let delay = self.settings.num(keys::SOUND_DELAY);
        let music = self.audio.current_time();
        self.music_time = music;
        let t = (music + if delay.is_nan() { 0.0 } else { delay }).max(0.0);
        let finished = self.load.as_ref().is_some_and(|l| l.finished);
        if finished {
            t.min(self.duration())
        } else {
            t
        }
    }

    pub(crate) fn playing(&self) -> bool {
        self.load.as_ref().is_some_and(|l| l.started)
            && self.audio.clock.playing
            && self.opts.held.is_none()
    }

    /// At the song's end or the replay's fail time the replay loops or finishes.
    pub(super) fn check_end(&mut self, t: f64) {
        let fail_time = self
            .load
            .as_ref()
            .and_then(|l| l.loader.replay_info.as_ref())
            .and_then(|i| i["failTime"].as_f64())
            .unwrap_or(0.0);
        let end = bsr_shell_play::ending::end_action(
            t,
            self.duration(),
            fail_time,
            self.playing(),
            self.settings.truthy(keys::LOOP_REPLAYS),
        );
        match end {
            Some(EndAction::Loop) => self.seek(0.0),
            Some(EndAction::Finish) => {
                if let Some(load) = &mut self.load {
                    load.finished = true;
                }
                self.audio.pause();
                self.event("finished", json!({"t": t}));
            }
            None => {}
        }
    }

    /// Through the last frame's camera; CSS px.
    pub fn restart_button_at(&self, x: f64, y: f64, w: f64, h: f64) -> bool {
        if !self.overlay.as_ref().is_some_and(|o| o.button_visible()) || w <= 0.0 || h <= 0.0 {
            return false;
        }
        let camera: Vec<f64> = self
            .player
            .camera_state()
            .iter()
            .map(|&v| v as f64)
            .collect();
        restart_panel_contains(&camera, x, y, w, h)
    }

    pub fn hover_restart(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let on = self.restart_button_at(x, y, w, h);
        if let Some(o) = &mut self.overlay {
            o.set_button_hover(on);
        }
    }

    pub fn restart(&mut self) {
        let Some(load) = &mut self.load else { return };
        if !load.started {
            return;
        }
        load.finished = false;
        self.audio.seek(0.0);
        if !self.audio.clock.playing {
            self.audio.resume();
        }
        self.hit_sounds.resync();
        let calls = self.cameras.snap();
        self.dispatch(calls);
        self.event("restart", json!({}));
    }

    pub(super) fn duration(&self) -> f64 {
        if self.audio.clock.duration > 0.0 {
            return self.audio.clock.duration;
        }
        let session = self.load.as_ref().and_then(|l| l.loader.session.as_ref());
        session.map_or(0.0, |s| {
            s["replayEnd"]
                .as_f64()
                .unwrap_or(0.0)
                .max(s["songDuration"].as_f64().unwrap_or(0.0))
        })
    }

    /// Clamped to the song; a live recording also to its delay behind the newest frame.
    pub fn seek(&mut self, t: f64) {
        let live = self.load.as_ref().is_some_and(|l| l.live.is_some());
        if self
            .load
            .as_ref()
            .is_none_or(|l| l.loader.session.is_none())
        {
            return;
        }
        let t = if live { self.live_clamp_seek(t) } else { t };
        let duration = self.duration();
        let t = t.max(0.0).min(if duration > 0.0 {
            duration
        } else {
            f64::INFINITY
        });
        if live {
            self.live_seeked(t);
        }
        let Some(load) = &mut self.load else { return };
        load.finished = false;
        if !load.started {
            load.start_time = t;
        } else {
            self.audio.seek(t);
        }
        self.hit_sounds.resync();
        let calls = self.cameras.snap();
        self.dispatch(calls);
        self.event("seek", json!({"t": t}));
    }

    pub fn hold_for_scrub(&mut self, pressed: bool) {
        if pressed == self.timeline_pressed {
            return;
        }
        self.timeline_pressed = pressed;
        if pressed && self.playing() {
            self.audio.pause();
            if let Some(load) = &mut self.load {
                load.scrub_paused = true;
            }
        } else if !pressed && self.scrub_held() {
            let live_holding = self.live.as_ref().is_some_and(|l| l.holding);
            let Some(load) = &mut self.load else { return };
            load.scrub_paused = false;
            if !load.finished && !self.audio.clock.playing && !live_holding {
                self.audio.resume();
                self.hit_sounds.resync();
            }
        }
    }

    pub(crate) fn scrub_held(&self) -> bool {
        self.load.as_ref().is_some_and(|l| l.scrub_paused)
    }

    /// The first one is the gesture that starts a waiting load.
    pub fn toggle_play(&mut self) {
        self.had_gesture = true;
        let Some(load) = &mut self.load else { return };
        if !load.started {
            load.gesture = true;
            // A load that became ready before any gesture is past maybe_start, which runs only until `ready`.
            self.start_playback();
            return;
        }
        if load.scrub_paused {
            load.scrub_paused = false;
            self.event("pause", json!({}));
            return;
        }
        // the live clock's hold and Go live
        if self.live_toggle_play() {
            return;
        }
        let Some(load) = &mut self.load else { return };
        if load.finished {
            self.restart();
            return;
        }
        if self.audio.clock.playing {
            self.audio.pause();
            self.event("pause", json!({}));
        } else {
            self.audio.resume();
            self.hit_sounds.resync();
            self.event("resume", json!({}));
        }
    }

    /// A replay or a map with its session (the hotkeys' "loaded").
    pub fn loaded(&self) -> bool {
        self.load
            .as_ref()
            .is_some_and(|l| l.loader.session.is_some())
    }

    /// Without slow motion.
    pub fn base_speed(&self) -> f64 {
        self.speed.rules.base
    }

    pub fn set_pass_through(&mut self, on: bool) {
        self.pass_through = on;
        let Some(load) = &mut self.load else { return };
        if let Source::Preview { pass_through, .. } = &mut load.loader.source {
            *pass_through = on;
        }
        if !load.loader.is_preview() || load.loader.session.is_none() {
            return;
        }
        self.player.set_preview_pass_through(on);
        self.refresh_hit_times();
        self.hit_sounds.resync();
        self.event("passThrough", json!({"on": on}));
    }
}
