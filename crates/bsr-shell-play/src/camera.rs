//! web/camera.js: the free camera (A-Frame look-controls / wasd-controls) and the first-person switch.
//! The camera is kept in three.js space (saved cameras and the cpx.. URL params match the page's) and handed to the
//! engine in Unity space: (x, y, -z), yaw and pitch negated, in degrees. Settings writes are left in
//! [`Cameras::take_changed`] for the caller to apply.

use bsr_shell_core::json::{js_parse_float, js_to_fixed, Json};
use bsr_shell_core::settings::Settings;
use crate::settings_apply::{fpv_call, Call};
use std::f64::consts::PI;

const PI_2: f64 = PI / 2.0;
// wasd-controls: fly, max delta 0.2 s.
const ACCELERATION: f64 = 65.0;
const EASING: f64 = 20.0;
const KEYS: [&str; 6] = ["KeyW", "KeyA", "KeyS", "KeyD", "KeyX", "KeyC"];
pub const FOV: f64 = 80.0;

/// (text, icon) for ui.notify.
pub type Notice = (&'static str, &'static str);

#[derive(Clone, Debug)]
enum Touches {
    Pinch(f64),
    Point(f64, f64),
}

#[derive(Clone, Debug)]
pub struct Cameras {
    pub position: [f64; 3],
    pub pitch: f64,
    pub yaw: f64,
    pub velocity: [f64; 3],
    pub zoom: f64,
    keys: Vec<String>,
    /// The replays' first person (saved as fpvCameraIsOn with "Remember first person").
    pub pov: bool,
    pub preview: bool,
    /// A map preview's own player camera: off at each preview start, never saved; ?rawHead=1 keeps the head.
    pub preview_pov: bool,
    drag: Option<(f64, f64)>,
    touches: Option<Touches>,
    /// ?rawHead=1: the recorded head pose as it is.
    pub raw_head: bool,
    changed: Vec<&'static str>,
}

#[derive(Clone, Debug, Default)]
pub struct CameraParams {
    pub force_fpv: Option<String>,
    pub raw_head: Option<String>,
    /// cpx, cpy, cpz, crx, cry
    pub pose: [Option<String>; 5],
}

impl CameraParams {
    pub fn from_query(params: &bsr_shell_core::query::Params) -> CameraParams {
        let g = |k: &str| params.get(k).map(str::to_owned);
        CameraParams { force_fpv: g("forceFpv"), raw_head: g("rawHead"), pose: ["cpx", "cpy", "cpz", "crx", "cry"].map(g) }
    }
}

impl Cameras {
    pub fn new(settings: &mut Settings, params: &CameraParams) -> (Cameras, Vec<Call>) {
        let raw_head = params.raw_head.as_deref() == Some("1");
        let mut c = Cameras { position: [0.0, 1.75, 2.0], pitch: 0.0, yaw: 0.0, velocity: [0.0; 3], zoom: 0.0, keys: Vec::new(), pov: false, preview: false, preview_pov: false, drag: None, touches: None, raw_head, changed: Vec::new() };
        let mut out = Vec::new();
        let mut pov = false;
        if params.force_fpv.as_deref().is_some_and(|v| !v.is_empty()) || raw_head {
            pov = true;
        } else if settings.truthy("saveFpvToggle") {
            pov = settings.truthy("fpvCameraIsOn");
        } else if settings.truthy("fpvCameraIsOn") {
            settings.set("fpvCameraIsOn", Json::Bool(false));
            c.changed.push("fpvCameraIsOn");
        }
        out.extend(c.set_pov(settings, pov, true));
        if params.pose.iter().any(|v| v.as_deref().is_some_and(|v| !v.is_empty())) {
            let [px, py, pz, rx, ry] = params.pose.clone().map(|v| {
                let f = v.map_or(f64::NAN, |v| js_parse_float(&v));
                if f.is_nan() { 0.0 } else { f }
            });
            c.position = [px, py, pz];
            c.pitch = rx;
            c.yaw = ry;
        } else if settings.truthy("savedCameraDefault") && settings.truthy("camera") {
            c.restore_from_settings(settings);
        }
        out.push(fpv_call(settings));
        (c, out)
    }

    /// The settings keys written since the last call, for Applier::changed.
    pub fn take_changed(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.changed)
    }

    /// The first person in effect.
    pub fn active(&self) -> bool {
        if self.preview { self.preview_pov } else { self.pov }
    }

    /// `keep_value`: don't save the toggle.
    pub fn set_pov(&mut self, settings: &mut Settings, on: bool, keep_value: bool) -> Vec<Call> {
        if self.preview {
            self.preview_pov = on;
        } else {
            self.pov = on;
            if !keep_value {
                settings.set("fpvCameraIsOn", Json::Bool(on));
                self.changed.push("fpvCameraIsOn");
            }
        }
        let mut out = Vec::new();
        // A preview's player camera: the stand-in player's eyes.
        if on && self.preview && !self.raw_head {
            out.push(Call::SetFreeCamera { x: 0.0, y: 1.7, z: 0.0, yaw: 0.0, pitch: 0.0, fov: FOV });
        }
        out.push(Call::SetCameraMode(match (on, self.raw_head || self.preview) {
            (false, _) => 0.0,
            (true, false) => 1.0,
            (true, true) => 2.0,
        }));
        out
    }

    pub fn toggle_pov(&mut self, settings: &mut Settings) -> Vec<Call> {
        let on = !self.active();
        self.set_pov(settings, on, false)
    }

    /// A load starts: a map preview (true) or a replay. A preview opens at the free camera; the replays' first person
    /// is kept for the next replay.
    pub fn set_preview(&mut self, settings: &mut Settings, on: bool) -> Vec<Call> {
        if on == self.preview {
            return Vec::new();
        }
        self.preview = on;
        self.preview_pov = on && self.raw_head;
        let pov = self.active();
        self.set_pov(settings, pov, true)
    }

    /// "left", "right" or the center view; first person off.
    pub fn preset(&mut self, settings: &mut Settings, which: &str) -> Vec<Call> {
        let p = match which {
            "left" => [-2.0, 1.75, 0.0, -PI_2],
            "right" => [2.0, 1.75, 0.0, PI_2],
            _ => [0.0, 1.75, 2.0, 0.0],
        };
        self.position = [p[0], p[1], p[2]];
        self.pitch = 0.0;
        self.yaw = p[3];
        self.velocity = [0.0; 3];
        if self.active() {
            self.set_pov(settings, false, false)
        } else {
            Vec::new()
        }
    }

    /// The free camera at the stand-in player's head.
    pub fn to_head(&mut self) {
        self.position = [0.0, 1.7, 0.0];
        self.pitch = 0.0;
        self.yaw = 0.0;
        self.velocity = [0.0; 3];
    }

    pub fn restore_from_settings(&mut self, settings: &Settings) {
        let Some(c) = settings.get("camera").filter(|c| c.truthy()) else { return };
        let f = |k: &str| c.get(k).and_then(Json::as_f64).unwrap_or(f64::NAN);
        self.position = [f("px"), f("py"), f("pz")];
        self.pitch = f("rx");
        self.yaw = f("ry");
    }

    pub fn save(&mut self, settings: &mut Settings) {
        let p = self.position;
        let v = Json::Obj(vec![("px".into(), Json::Num(p[0])), ("py".into(), Json::Num(p[1])), ("pz".into(), Json::Num(p[2])), ("rx".into(), Json::Num(self.pitch)), ("ry".into(), Json::Num(self.yaw))]);
        settings.set("camera", v);
        self.changed.push("camera");
    }

    pub fn position_query(&self) -> String {
        let p = self.position;
        format!("cpx={}&cpy={}&cpz={}&crx={}&cry={}", js_to_fixed(p[0], 3), js_to_fixed(p[1], 3), js_to_fixed(p[2], 3), js_to_fixed(self.pitch, 3), js_to_fixed(self.yaw, 3))
    }

    /// Shift+F first person, shift+Q / R / E the presets; the wasd keys only while `focus_free` (no input focused).
    pub fn key_down(&mut self, settings: &mut Settings, code: &str, key_code: u32, shift: bool, meta: bool, focus_free: bool) -> (Vec<Call>, Option<Notice>) {
        let mut out = Vec::new();
        let mut notice = None;
        if key_code == 70 && shift {
            out = self.toggle_pov(settings);
            notice = Some((if self.active() { if self.preview { "Player Camera" } else { "POV Camera" } } else { "Free Camera" }, "video"));
        } else if key_code == 81 && shift {
            out = self.preset(settings, "left");
            notice = Some(("Camera: Left View", "arrow-left"));
        } else if key_code == 82 && shift {
            out = self.preset(settings, "center");
            notice = Some(("Camera: Center View", "arrow-up"));
        } else if key_code == 69 && shift {
            out = self.preset(settings, "right");
            notice = Some(("Camera: Right View", "arrow-right"));
        }
        if !meta && focus_free && KEYS.contains(&code) && !self.keys.iter().any(|k| k == code) {
            self.keys.push(code.to_owned());
        }
        (out, notice)
    }

    pub fn key_up(&mut self, code: &str) {
        self.keys.retain(|k| k != code);
    }

    pub fn blur(&mut self) {
        self.keys.clear();
    }

    /// A left-button drag rotates 0.002 rad per CSS px.
    pub fn mouse_down(&mut self, button: u32, x: f64, y: f64) {
        if button == 0 {
            self.drag = Some((x, y));
        }
    }

    pub fn mouse_move(&mut self, x: f64, y: f64) {
        let Some((ox, oy)) = self.drag else { return };
        let (dx, dy) = (x - ox, y - oy);
        self.drag = Some((x, y));
        self.yaw -= dx * 0.002;
        self.pitch = (self.pitch - dy * 0.002).min(PI_2).max(-PI_2);
    }

    pub fn mouse_up(&mut self) {
        self.drag = None;
    }

    /// Touches over the scene (page px): one finger drags 2π per view width at half rate the other way; two pinch.
    pub fn touch_start(&mut self, touches: &[(f64, f64)]) {
        self.touches = match touches {
            [a, b, ..] => Some(Touches::Pinch(dist(*a, *b))),
            [a] => Some(Touches::Point(a.0, a.1)),
            // The page's handler throws on an empty list.
            [] => return,
        };
    }

    /// `view`: the scene's CSS size.
    pub fn touch_move(&mut self, touches: &[(f64, f64)], view: (f64, f64)) {
        match &mut self.touches {
            Some(Touches::Pinch(pinch)) if touches.len() >= 2 => self.zoom = -1.0 * (1.0 - dist(touches[0], touches[1]) / *pinch),
            Some(Touches::Point(px, py)) if !touches.is_empty() => {
                let (x, y) = touches[0];
                let dx = (2.0 * PI * (x - *px)) / view.0;
                let dy = (2.0 * PI * (y - *py)) / view.1;
                *px = x;
                *py = y;
                self.yaw += dx * 0.5;
                self.pitch = (self.pitch + dy * 0.5).min(PI_2).max(-PI_2);
            }
            _ => {}
        }
    }

    pub fn touch_end(&mut self) {
        self.touches = None;
        self.zoom = 0.0;
    }

    /// Per frame before Player.prepare; `dt` in seconds.
    pub fn update(&mut self, dt: f64) -> Vec<Call> {
        let v = &mut self.velocity;
        if dt > 0.2 {
            *v = [0.0; 3];
        } else {
            for x in v.iter_mut() {
                if *x != 0.0 {
                    *x -= *x * EASING * dt;
                }
                if x.abs() < 0.00001 {
                    *x = 0.0;
                }
            }
            let has = |k: &str| self.keys.iter().any(|x| x == k);
            if has("KeyA") {
                v[0] -= ACCELERATION * dt;
            }
            if has("KeyD") {
                v[0] += ACCELERATION * dt;
            }
            if has("KeyW") {
                v[2] -= ACCELERATION * dt;
            }
            if has("KeyS") {
                v[2] += ACCELERATION * dt;
            }
            if has("KeyX") {
                v[1] -= ACCELERATION * dt;
            }
            if has("KeyC") {
                v[1] += ACCELERATION * dt;
            }
            if self.zoom != 0.0 && !self.zoom.is_nan() {
                v[2] -= self.zoom * ACCELERATION * dt;
            }
        }
        let v = self.velocity;
        if v.iter().any(|x| *x != 0.0 && !x.is_nan()) {
            // wasd-controls getMovementVector: rotated by Euler(pitch, yaw, 0, 'YXZ').
            let (x, y, z) = (v[0] * dt, v[1] * dt, v[2] * dt);
            let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
            let y1 = y * cp - z * sp;
            let z1 = y * sp + z * cp;
            let (cy, sy) = (self.yaw.cos(), self.yaw.sin());
            self.position[0] += x * cy + z1 * sy;
            self.position[1] += y1;
            self.position[2] += -x * sy + z1 * cy;
        }
        if self.active() {
            return Vec::new();
        }
        let p = self.position;
        vec![Call::SetFreeCamera { x: p[0], y: p[1], z: -p[2], yaw: (-self.yaw * 180.0) / PI, pitch: (-self.pitch * 180.0) / PI, fov: FOV }]
    }

    /// After a seek.
    pub fn snap(&self) -> Vec<Call> {
        vec![Call::SnapCamera]
    }
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
