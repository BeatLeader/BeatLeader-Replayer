use std::f64::consts::PI;

use bsr_shell_core::number::{js_max, js_min};
use bsr_shell_core::settings::Settings;

use super::{CameraPreset, Cameras, Notice, PI_2};
use crate::settings_apply::Call;

const DRAG_RADIANS_PER_PX: f64 = 0.002;
const TOUCH_TURN_RATE: f64 = 0.5;
const LEFT_BUTTON: u32 = 0;
const KEY_CODE_E: u32 = 69;
const KEY_CODE_F: u32 = 70;
const KEY_CODE_Q: u32 = 81;
const KEY_CODE_R: u32 = 82;

/// ALL is the order a frame applies them in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MoveKey {
    Left,
    Right,
    Forward,
    Back,
    Down,
    Up,
}

impl MoveKey {
    pub(super) const ALL: [MoveKey; 6] = [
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

    pub(super) fn push(self) -> (usize, bool) {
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

#[derive(Clone, Debug)]
pub(super) enum Touches {
    Pinch(f64),
    Point(f64, f64),
}

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

impl Cameras {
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
                if !(key == MoveKey::Down && self.preview && self.drag.is_none()) {
                    self.keys.push(key);
                }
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
        if self.preview {
            self.keys.retain(|held| *held != MoveKey::Down);
        }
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
                self.zoom = -(1.0 - distance(touches[0], touches[1]) / *pinch)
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
}
