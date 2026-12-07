//! The pose is kept in three.js space, as the page saves it; the engine gets Unity space: (x, y, -z), angles negated.

use std::f64::consts::PI;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_max, js_min, js_parse_float, js_to_fixed};
use bsr_shell_core::query::Params;
use bsr_shell_core::settings::Settings;

use crate::js::js_or;
use crate::settings_apply::Call;

const PI_2: f64 = PI / 2.0;
const ACCELERATION: f64 = 65.0;
const EASING: f64 = 20.0;
const MAX_FRAME_SECONDS: f64 = 0.2;
const STILL_SPEED: f64 = 0.00001;
pub const FOV: f64 = 80.0;
const DRAG_RADIANS_PER_PX: f64 = 0.002;
const TOUCH_TURN_RATE: f64 = 0.5;
const HEAD: [f64; 3] = [0.0, 1.7, 0.0];
const LEFT_BUTTON: u32 = 0;
const KEY_CODE_E: u32 = 69;
const KEY_CODE_F: u32 = 70;
const KEY_CODE_Q: u32 = 81;
const KEY_CODE_R: u32 = 82;
const POSE_PARAMS: [&str; 5] = ["cpx", "cpy", "cpz", "crx", "cry"];

/// (text, icon).
pub type Notice = (&'static str, &'static str);

const CAMERA_FREE: f64 = 0.0;
const CAMERA_FIRST_PERSON: f64 = 1.0;
const CAMERA_RAW_HEAD: f64 = 2.0;

pub fn is_fpv_key(key: &str) -> bool {
    key.starts_with("camera") || key == "fov" || key.starts_with("force")
}

pub fn fpv_call(settings: &Settings) -> Call {
    Call::SetFpv {
        z_offset: settings.num("cameraZPosition"),
        x_rotation: settings.num("cameraXRotation"),
        position_smoothing: settings.num("cameraPositionSmoothing"),
        rotation_smoothing: settings.num("cameraRotationSmoothing"),
        force_upright: settings.truthy("forceForwardLookDirection"),
        fov: settings.num("fov"),
        upright_tilt: js_or(settings.num("cameraUprightTilt"), 0.0),
    }
}

/// ALL is the order a frame applies them in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MoveKey {
    Left,
    Right,
    Forward,
    Back,
    Down,
    Up,
}

impl MoveKey {
    const ALL: [MoveKey; 6] = [
        MoveKey::Left,
        MoveKey::Right,
        MoveKey::Forward,
        MoveKey::Back,
        MoveKey::Down,
        MoveKey::Up,
    ];

    fn code(self) -> &'static str {
        match self {
            MoveKey::Left => "KeyA",
            MoveKey::Right => "KeyD",
            MoveKey::Forward => "KeyW",
            MoveKey::Back => "KeyS",
            MoveKey::Down => "KeyX",
            MoveKey::Up => "KeyC",
        }
    }

    fn from_code(code: &str) -> Option<MoveKey> {
        MoveKey::ALL.into_iter().find(|key| key.code() == code)
    }

    fn push(self) -> (usize, bool) {
        match self {
            MoveKey::Left => (0, false),
            MoveKey::Right => (0, true),
            MoveKey::Forward => (2, false),
            MoveKey::Back => (2, true),
            MoveKey::Down => (1, false),
            MoveKey::Up => (1, true),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CameraPreset {
    Left,
    Center,
    Right,
}

impl CameraPreset {
    const ALL: [CameraPreset; 3] = [
        CameraPreset::Left,
        CameraPreset::Center,
        CameraPreset::Right,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            CameraPreset::Left => "left",
            CameraPreset::Center => "center",
            CameraPreset::Right => "right",
        }
    }

    pub fn from_name(name: &str) -> Option<CameraPreset> {
        CameraPreset::ALL
            .into_iter()
            .find(|preset| preset.as_str() == name)
    }

    fn pose(self) -> ([f64; 3], f64) {
        match self {
            CameraPreset::Left => ([-2.0, 1.75, 0.0], -PI_2),
            CameraPreset::Center => ([0.0, 1.75, 2.0], 0.0),
            CameraPreset::Right => ([2.0, 1.75, 0.0], PI_2),
        }
    }

    fn notice(self) -> Notice {
        match self {
            CameraPreset::Left => ("Camera: Left View", "arrow-left"),
            CameraPreset::Center => ("Camera: Center View", "arrow-up"),
            CameraPreset::Right => ("Camera: Right View", "arrow-right"),
        }
    }
}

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
    keys: Vec<MoveKey>,
    pub pov: bool,
    preview: bool,
    pub preview_pov: bool,
    drag: Option<(f64, f64)>,
    touches: Option<Touches>,
    raw_head: bool,
    changed: Vec<&'static str>,
}

#[derive(Clone, Debug, Default)]
pub struct CameraParams {
    pub force_fpv: Option<String>,
    pub raw_head: Option<String>,
    pub pose: [Option<String>; 5],
}

impl CameraParams {
    pub fn from_query(params: &Params) -> CameraParams {
        let value = |key: &str| params.get(key).map(str::to_owned);
        CameraParams {
            force_fpv: value("forceFpv"),
            raw_head: value("rawHead"),
            pose: POSE_PARAMS.map(value),
        }
    }
}

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

impl Cameras {
    pub fn new(settings: &mut Settings, params: &CameraParams) -> (Cameras, Vec<Call>) {
        let raw_head = params.raw_head.as_deref() == Some("1");
        let (position, yaw) = CameraPreset::Center.pose();
        let mut cameras = Cameras {
            position,
            pitch: 0.0,
            yaw,
            velocity: [0.0; 3],
            zoom: 0.0,
            keys: Vec::new(),
            pov: false,
            preview: false,
            preview_pov: false,
            drag: None,
            touches: None,
            raw_head,
            changed: Vec::new(),
        };
        let mut calls = Vec::new();
        let mut pov = false;
        if params
            .force_fpv
            .as_deref()
            .is_some_and(|value| !value.is_empty())
            || raw_head
        {
            pov = true;
        } else if settings.truthy("saveFpvToggle") {
            pov = settings.truthy("fpvCameraIsOn");
        } else if settings.truthy("fpvCameraIsOn") {
            settings.set("fpvCameraIsOn", Json::Bool(false));
            cameras.changed.push("fpvCameraIsOn");
            calls.extend(cameras.setting_changed(settings, "fpvCameraIsOn"));
        }
        calls.extend(cameras.set_pov(settings, pov, true));
        if params
            .pose
            .iter()
            .any(|value| value.as_deref().is_some_and(|value| !value.is_empty()))
        {
            let [x, y, z, pitch, yaw] = params
                .pose
                .clone()
                .map(|value| js_or(value.map_or(f64::NAN, |value| js_parse_float(&value)), 0.0));
            cameras.position = [x, y, z];
            cameras.pitch = pitch;
            cameras.yaw = yaw;
        } else if settings.truthy("savedCameraDefault") && settings.truthy("camera") {
            cameras.restore_from_settings(settings);
        }
        calls.push(fpv_call(settings));
        (cameras, calls)
    }

    /// A map preview's camera ("Player" for first person).
    pub fn preview(&self) -> bool {
        self.preview
    }

    /// The recorded head pose as it is (?rawHead=1, an embedding page's raw camera).
    pub fn set_raw_head(&mut self, on: bool) {
        self.raw_head = on;
    }

    pub fn take_changed(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.changed)
    }

    pub fn active(&self) -> bool {
        if self.preview {
            self.preview_pov
        } else {
            self.pov
        }
    }

    pub fn set_pov(&mut self, settings: &mut Settings, on: bool, keep_value: bool) -> Vec<Call> {
        let mut calls = Vec::new();
        if self.preview {
            self.preview_pov = on;
        } else {
            self.pov = on;
            if !keep_value {
                settings.set("fpvCameraIsOn", Json::Bool(on));
                self.changed.push("fpvCameraIsOn");
                calls = self.setting_changed(settings, "fpvCameraIsOn");
            }
        }
        if on && self.preview && !self.raw_head {
            let [x, y, z] = HEAD;
            calls.push(Call::SetFreeCamera {
                x,
                y,
                z,
                yaw: 0.0,
                pitch: 0.0,
                fov: FOV,
            });
        }
        let mode = match (on, self.raw_head || self.preview) {
            (false, _) => CAMERA_FREE,
            (true, false) => CAMERA_FIRST_PERSON,
            (true, true) => CAMERA_RAW_HEAD,
        };
        calls.push(Call::SetCameraMode(mode));
        calls
    }

    pub fn toggle_pov(&mut self, settings: &mut Settings) -> Vec<Call> {
        let on = !self.active();
        self.set_pov(settings, on, false)
    }

    pub fn set_preview(&mut self, settings: &mut Settings, on: bool) -> Vec<Call> {
        if on == self.preview {
            return Vec::new();
        }
        self.preview = on;
        self.preview_pov = on && self.raw_head;
        let pov = self.active();
        self.set_pov(settings, pov, true)
    }

    pub fn preset(&mut self, settings: &mut Settings, preset: CameraPreset) -> Vec<Call> {
        let (position, yaw) = preset.pose();
        self.position = position;
        self.pitch = 0.0;
        self.yaw = yaw;
        self.velocity = [0.0; 3];
        if self.active() {
            self.set_pov(settings, false, false)
        } else {
            Vec::new()
        }
    }

    pub fn to_head(&mut self) {
        self.position = HEAD;
        self.pitch = 0.0;
        self.yaw = 0.0;
        self.velocity = [0.0; 3];
    }

    pub fn restore_from_settings(&mut self, settings: &Settings) {
        let Some(camera) = settings.get("camera").filter(|camera| camera.truthy()) else {
            return;
        };
        let field = |key: &str| camera.get(key).and_then(Json::as_f64).unwrap_or(f64::NAN);
        self.position = [field("px"), field("py"), field("pz")];
        self.pitch = field("rx");
        self.yaw = field("ry");
    }

    /// The page's settings listener. It also runs for the camera's own writes, in the middle of them: a toggle calls
    /// set_camera_mode twice.
    pub fn setting_changed(&mut self, settings: &mut Settings, key: &str) -> Vec<Call> {
        match key {
            "fpvCameraIsOn" => {
                let on = settings.truthy("fpvCameraIsOn");
                self.set_pov(settings, on, true)
            }
            "camera" => {
                self.restore_from_settings(settings);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    pub fn save(&mut self, settings: &mut Settings) {
        let [x, y, z] = self.position;
        let camera = Json::Obj(vec![
            ("px".into(), Json::Num(x)),
            ("py".into(), Json::Num(y)),
            ("pz".into(), Json::Num(z)),
            ("rx".into(), Json::Num(self.pitch)),
            ("ry".into(), Json::Num(self.yaw)),
        ]);
        settings.set("camera", camera);
        self.changed.push("camera");
        self.setting_changed(settings, "camera");
    }

    pub fn position_query(&self) -> String {
        let [x, y, z] = self.position;
        let values = [x, y, z, self.pitch, self.yaw];
        POSE_PARAMS
            .iter()
            .zip(values)
            .map(|(param, value)| format!("{param}={}", js_to_fixed(value, 3)))
            .collect::<Vec<_>>()
            .join("&")
    }

    pub fn key_down(
        &mut self,
        settings: &mut Settings,
        code: &str,
        key_code: u32,
        shift: bool,
        meta: bool,
        focus_free: bool,
    ) -> (Vec<Call>, Option<Notice>) {
        let mut calls = Vec::new();
        let mut notice = None;
        let preset = match key_code {
            KEY_CODE_Q => Some(CameraPreset::Left),
            KEY_CODE_R => Some(CameraPreset::Center),
            KEY_CODE_E => Some(CameraPreset::Right),
            _ => None,
        };
        if key_code == KEY_CODE_F && shift {
            calls = self.toggle_pov(settings);
            let text = match (self.active(), self.preview) {
                (true, true) => "Player Camera",
                (true, false) => "POV Camera",
                (false, _) => "Free Camera",
            };
            notice = Some((text, "video"));
        } else if let Some(preset) = preset.filter(|_| shift) {
            calls = self.preset(settings, preset);
            notice = Some(preset.notice());
        }
        if !meta && focus_free {
            if let Some(key) = MoveKey::from_code(code).filter(|key| !self.keys.contains(key)) {
                self.keys.push(key);
            }
        }
        (calls, notice)
    }

    pub fn key_up(&mut self, code: &str) {
        if let Some(key) = MoveKey::from_code(code) {
            self.keys.retain(|held| *held != key);
        }
    }

    pub fn blur(&mut self) {
        self.keys.clear();
    }

    pub fn mouse_down(&mut self, button: u32, x: f64, y: f64) {
        if button == LEFT_BUTTON {
            self.drag = Some((x, y));
        }
    }

    pub fn mouse_move(&mut self, x: f64, y: f64) {
        let Some((from_x, from_y)) = self.drag else {
            return;
        };
        let (dx, dy) = (x - from_x, y - from_y);
        self.drag = Some((x, y));
        self.yaw -= dx * DRAG_RADIANS_PER_PX;
        self.pitch = js_max(-PI_2, js_min(PI_2, self.pitch - dy * DRAG_RADIANS_PER_PX));
    }

    pub fn mouse_up(&mut self) {
        self.drag = None;
    }

    pub fn touch_start(&mut self, touches: &[(f64, f64)]) {
        self.touches = match touches {
            [a, b, ..] => Some(Touches::Pinch(distance(*a, *b))),
            [a] => Some(Touches::Point(a.0, a.1)),
            // The page's handler throws here: the touches stay as they were.
            [] => return,
        };
    }

    pub fn touch_move(&mut self, touches: &[(f64, f64)], view: (f64, f64)) {
        match &mut self.touches {
            Some(Touches::Pinch(pinch)) if touches.len() >= 2 => {
                self.zoom = -1.0 * (1.0 - distance(touches[0], touches[1]) / *pinch)
            }
            Some(Touches::Point(last_x, last_y)) if !touches.is_empty() => {
                let (x, y) = touches[0];
                let dx = (2.0 * PI * (x - *last_x)) / view.0;
                let dy = (2.0 * PI * (y - *last_y)) / view.1;
                *last_x = x;
                *last_y = y;
                self.yaw += dx * TOUCH_TURN_RATE;
                self.pitch = js_max(-PI_2, js_min(PI_2, self.pitch + dy * TOUCH_TURN_RATE));
            }
            _ => {}
        }
    }

    pub fn touch_end(&mut self) {
        self.touches = None;
        self.zoom = 0.0;
    }

    pub fn update(&mut self, dt: f64) -> Vec<Call> {
        let velocity = &mut self.velocity;
        if dt > MAX_FRAME_SECONDS {
            *velocity = [0.0; 3];
        } else {
            for speed in velocity.iter_mut() {
                if *speed != 0.0 {
                    *speed -= *speed * EASING * dt;
                }
                if speed.abs() < STILL_SPEED {
                    *speed = 0.0;
                }
            }
            for key in MoveKey::ALL {
                if self.keys.contains(&key) {
                    let (axis, along) = key.push();
                    if along {
                        velocity[axis] += ACCELERATION * dt;
                    } else {
                        velocity[axis] -= ACCELERATION * dt;
                    }
                }
            }
            if self.zoom != 0.0 && !self.zoom.is_nan() {
                velocity[2] -= self.zoom * ACCELERATION * dt;
            }
        }
        let velocity = self.velocity;
        if velocity
            .iter()
            .any(|speed| *speed != 0.0 && !speed.is_nan())
        {
            // Rotated by Euler(pitch, yaw, 0, 'YXZ'), as A-Frame's wasd-controls.
            let (x, y, z) = (velocity[0] * dt, velocity[1] * dt, velocity[2] * dt);
            let (cos_pitch, sin_pitch) = (self.pitch.cos(), self.pitch.sin());
            let y1 = y * cos_pitch - z * sin_pitch;
            let z1 = y * sin_pitch + z * cos_pitch;
            let (cos_yaw, sin_yaw) = (self.yaw.cos(), self.yaw.sin());
            self.position[0] += x * cos_yaw + z1 * sin_yaw;
            self.position[1] += y1;
            self.position[2] += -x * sin_yaw + z1 * cos_yaw;
        }
        if self.active() {
            return Vec::new();
        }
        let [x, y, z] = self.position;
        vec![Call::SetFreeCamera {
            x,
            y,
            z: -z,
            yaw: (-self.yaw * 180.0) / PI,
            pitch: (-self.pitch * 180.0) / PI,
            fov: FOV,
        }]
    }

    pub fn snap(&self) -> Vec<Call> {
        vec![Call::SnapCamera]
    }
}
