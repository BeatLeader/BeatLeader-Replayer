//! The player's hotkeys: the keys' actions and their notices. Each side maps its own key events to [`Key`].

use std::str::FromStr;

use bsr_shell_core::number::{js_max, js_number, js_round, js_to_fixed};

/// A notice's text and its icon's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notice {
    pub text: &'static str,
    pub icon: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Space,
    K,
    F,
    L,
    J,
    ArrowRight,
    ArrowLeft,
    Period,
    Comma,
    Minus,
    Equal,
    U,
    O,
    ArrowUp,
    ArrowDown,
    M,
    H,
    I,
}

#[derive(Debug)]
pub struct UnknownKey;

impl FromStr for Key {
    type Err = UnknownKey;

    fn from_str(name: &str) -> Result<Key, UnknownKey> {
        Ok(match name {
            "Space" => Key::Space,
            "K" => Key::K,
            "F" => Key::F,
            "L" => Key::L,
            "J" => Key::J,
            "ArrowRight" => Key::ArrowRight,
            "ArrowLeft" => Key::ArrowLeft,
            "Period" => Key::Period,
            "Comma" => Key::Comma,
            "Minus" => Key::Minus,
            "Equal" => Key::Equal,
            "U" => Key::U,
            "O" => Key::O,
            "ArrowUp" => Key::ArrowUp,
            "ArrowDown" => Key::ArrowDown,
            "M" => Key::M,
            "H" => Key::H,
            "I" => Key::I,
            _ => return Err(UnknownKey),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hotkey {
    TogglePlay,
    Fullscreen,
    /// The arrow keys' step (Shift: skipSecondsShift).
    Seek {
        forward: bool,
        fine: bool,
    },
    /// A beat (Shift: 0.1 beat) through the map's BPM changes.
    Beat {
        forward: bool,
        fine: bool,
    },
    Speed {
        up: bool,
        fine: bool,
    },
    SlowMo,
    Loop,
    /// The master volume (Shift: fine).
    Volume {
        up: bool,
        fine: bool,
    },
    Mute,
    /// The controls shown or hidden.
    Controls,
    SkipIntro,
}

impl Hotkey {
    /// `shortcut`: the platform's shortcut modifier (Ctrl).
    pub fn of(key: Key, shift: bool, shortcut: bool) -> Option<Hotkey> {
        Some(match key {
            Key::Space | Key::K => Hotkey::TogglePlay,
            Key::F if !shift => Hotkey::Fullscreen,
            Key::ArrowRight | Key::L => Hotkey::Seek {
                forward: true,
                fine: shift,
            },
            Key::ArrowLeft | Key::J => Hotkey::Seek {
                forward: false,
                fine: shift,
            },
            Key::Period | Key::Comma => Hotkey::Beat {
                forward: key == Key::Period,
                fine: shift,
            },
            Key::Minus | Key::Equal if !shortcut => Hotkey::Speed {
                up: key == Key::Equal,
                fine: shift,
            },
            Key::U => Hotkey::SlowMo,
            Key::O => Hotkey::Loop,
            Key::ArrowUp | Key::ArrowDown => Hotkey::Volume {
                up: key == Key::ArrowUp,
                fine: shift,
            },
            Key::M if !shortcut => Hotkey::Mute,
            Key::H => Hotkey::Controls,
            Key::I => Hotkey::SkipIntro,
            _ => return None,
        })
    }

    /// Only with a replay or a map loaded.
    pub fn needs_load(self) -> bool {
        matches!(
            self,
            Hotkey::Seek { .. }
                | Hotkey::Beat { .. }
                | Hotkey::Speed { .. }
                | Hotkey::SlowMo
                | Hotkey::Loop
        )
    }
}

/// The arrow keys' step: `seconds` (skipSeconds / skipSecondsShift, at 1x) times the base speed, at least 0.01 s.
pub fn seek_step(base_speed: f64, seconds: f64) -> f64 {
    js_max(0.01, base_speed * if seconds > 0.0 { seconds } else { 0.0 })
}

/// The beats of a beat step.
pub fn beat_step(forward: bool, fine: bool) -> f64 {
    (if fine { 0.1 } else { 1.0 }) * if forward { 1.0 } else { -1.0 }
}

pub fn fullscreen_notice(in_fullscreen: bool) -> Notice {
    Notice {
        text: if in_fullscreen {
            "Exit Fullscreen"
        } else {
            "Fullscreen"
        },
        icon: "expand",
    }
}

pub fn beat_notice(forward: bool, fine: bool) -> Notice {
    Notice {
        text: match (forward, fine) {
            (true, true) => "+0.1 Beat",
            (true, false) => "+1 Beat",
            (false, true) => "-0.1 Beat",
            (false, false) => "-1 Beat",
        },
        icon: if forward {
            "step-forward"
        } else {
            "step-backward"
        },
    }
}

/// "Speed: 115%" of the speed the key set (before its rounding to 4 decimals).
pub fn speed_notice(speed: f64) -> (String, &'static str) {
    (
        format!("Speed: {}%", js_to_fixed(speed * 100.0, 0)),
        "gauge-simple",
    )
}

pub fn slow_mo_notice(on: bool) -> Notice {
    Notice {
        text: if on {
            "Slow-mo on mistakes: On"
        } else {
            "Slow-mo on mistakes: Off"
        },
        icon: "robot",
    }
}

pub fn loop_notice(on: bool) -> Notice {
    Notice {
        text: if on {
            "Loop Replays: On"
        } else {
            "Loop Replays: Off"
        },
        icon: "repeat",
    }
}

pub fn volume_notice(volume: f64, up: bool) -> (String, &'static str) {
    (
        format!("Volume: {}%", js_number(js_round(volume * 100.0))),
        if up { "volume-up" } else { "volume-down" },
    )
}

pub fn mute_notice(muted: bool) -> Notice {
    if muted {
        Notice {
            text: "Muted",
            icon: "volume-mute",
        }
    } else {
        Notice {
            text: "Unmuted",
            icon: "volume-up",
        }
    }
}

pub fn controls_notice(hidden: bool) -> Notice {
    if hidden {
        Notice {
            text: "Controls: Hidden",
            icon: "eye-slash",
        }
    } else {
        Notice {
            text: "Controls: Visible",
            icon: "eye",
        }
    }
}
