use bsr_shell_play::hotkeys::{self, Hotkey, Key, Notice};
use bsr_shell_play::speed::{self};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(getter_with_clone)]
pub struct HotkeyNotice {
    pub text: String,
    pub icon: String,
}

impl From<Notice> for HotkeyNotice {
    fn from(notice: Notice) -> HotkeyNotice {
        HotkeyNotice {
            text: notice.text.into(),
            icon: notice.icon.into(),
        }
    }
}

impl From<(String, &'static str)> for HotkeyNotice {
    fn from((text, icon): (String, &'static str)) -> HotkeyNotice {
        HotkeyNotice {
            text,
            icon: icon.into(),
        }
    }
}

#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum HotkeyKind {
    TogglePlay,
    Fullscreen,
    Seek,
    Beat,
    Speed,
    SlowMo,
    Loop,
    Volume,
    Mute,
    Controls,
    SkipIntro,
}

/// `forward`: Seek or Beat forward, Speed or Volume up; `fine`: with Shift.
#[wasm_bindgen]
#[derive(Clone, Copy)]
pub struct HotkeyAction {
    pub kind: HotkeyKind,
    pub forward: bool,
    pub fine: bool,
    pub needs_load: bool,
}

#[wasm_bindgen]
pub fn hotkey(key: &str, shift: bool, shortcut: bool) -> Option<HotkeyAction> {
    let key: Key = key.parse().ok()?;
    let action = Hotkey::of(key, shift, shortcut)?;
    let (kind, forward, fine) = match action {
        Hotkey::TogglePlay => (HotkeyKind::TogglePlay, false, false),
        Hotkey::Fullscreen => (HotkeyKind::Fullscreen, false, false),
        Hotkey::Seek { forward, fine } => (HotkeyKind::Seek, forward, fine),
        Hotkey::Beat { forward, fine } => (HotkeyKind::Beat, forward, fine),
        Hotkey::Speed { up, fine } => (HotkeyKind::Speed, up, fine),
        Hotkey::SlowMo => (HotkeyKind::SlowMo, false, false),
        Hotkey::Loop => (HotkeyKind::Loop, false, false),
        Hotkey::Volume { up, fine } => (HotkeyKind::Volume, up, fine),
        Hotkey::Mute => (HotkeyKind::Mute, false, false),
        Hotkey::Controls => (HotkeyKind::Controls, false, false),
        Hotkey::SkipIntro => (HotkeyKind::SkipIntro, false, false),
    };
    Some(HotkeyAction {
        kind,
        forward,
        fine,
        needs_load: action.needs_load(),
    })
}

#[wasm_bindgen]
pub fn hotkey_seek_step(base_speed: f64, seconds: f64) -> f64 {
    hotkeys::seek_step(base_speed, seconds)
}

#[wasm_bindgen]
pub fn hotkey_beat_step(forward: bool, fine: bool) -> f64 {
    hotkeys::beat_step(forward, fine)
}

#[wasm_bindgen]
pub fn hotkey_beat_notice(forward: bool, fine: bool) -> HotkeyNotice {
    hotkeys::beat_notice(forward, fine).into()
}

#[wasm_bindgen]
pub fn hotkey_speed(base: f64, up: bool, fine: bool) -> f64 {
    speed::stepped(base, up, fine)
}

#[wasm_bindgen]
pub fn hotkey_speed_notice(speed: f64) -> HotkeyNotice {
    hotkeys::speed_notice(speed).into()
}

#[wasm_bindgen]
pub fn hotkey_fullscreen_notice(in_fullscreen: bool) -> HotkeyNotice {
    hotkeys::fullscreen_notice(in_fullscreen).into()
}

#[wasm_bindgen]
pub fn hotkey_slow_mo_notice(on: bool) -> HotkeyNotice {
    hotkeys::slow_mo_notice(on).into()
}

#[wasm_bindgen]
pub fn hotkey_loop_notice(on: bool) -> HotkeyNotice {
    hotkeys::loop_notice(on).into()
}

#[wasm_bindgen]
pub fn hotkey_volume_notice(volume: f64, up: bool) -> HotkeyNotice {
    hotkeys::volume_notice(volume, up).into()
}

#[wasm_bindgen]
pub fn hotkey_mute_notice(muted: bool) -> HotkeyNotice {
    hotkeys::mute_notice(muted).into()
}

#[wasm_bindgen]
pub fn hotkey_controls_notice(hidden: bool) -> HotkeyNotice {
    hotkeys::controls_notice(hidden).into()
}
