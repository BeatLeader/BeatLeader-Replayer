//! The volume settings: a master and two parts relative to it, as the game's mixer has them (AudioManager's main volume
//! over the SFX channel's sfxVolume): the song plays at master x musicMix, hit sounds at master x hitSoundMix (a map's
//! _sfxVolume sets it). A value that is not a number falls back to the key's default (as Settings::num does).

use crate::number::{js_max, js_min, js_number, js_round, js_to_fixed};
use crate::settings::Settings;

const STEP: f64 = 0.05;
const FINE_STEP: f64 = 0.025;
/// Steps land on 0.001s, so the stored text stays a short decimal (0.35, not 0.35000000000000003).
const STEPS_PER_UNIT: f64 = 1000.0;
const MUTED_UP_TO: f64 = 0.001;
const LOUD_FROM: f64 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeKey {
    Master,
    Music,
    HitSounds,
}

impl VolumeKey {
    pub fn setting(self) -> &'static str {
        match self {
            VolumeKey::Master => "volume",
            VolumeKey::Music => "musicMix",
            VolumeKey::HitSounds => "hitSoundMix",
        }
    }
}

/// JS `Math.max(0, Math.min(1, v))` of a finite value (-0 gives 0), else 0.
pub fn clamp01(value: f64) -> f64 {
    if value.is_finite() {
        js_max(0.0, js_min(1.0, value))
    } else {
        0.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VolumeLevels {
    pub master: f64,
    pub music: f64,
    pub hits: f64,
    pub song: f64,
    pub hit: f64,
}

impl VolumeLevels {
    /// `value(key)`: the setting as a number (parseFloat of what the settings hold).
    pub fn of(value: impl Fn(VolumeKey) -> f64) -> VolumeLevels {
        let master = clamp01(value(VolumeKey::Master));
        let music = clamp01(value(VolumeKey::Music));
        let hits = clamp01(value(VolumeKey::HitSounds));
        VolumeLevels {
            master,
            music,
            hits,
            song: master * music,
            hit: master * hits,
        }
    }
}

pub fn volume_levels(settings: &Settings) -> VolumeLevels {
    VolumeLevels::of(|key| settings.num(key.setting()))
}

/// The hotkeys' and the wheel's step: 0.05, fine 0.025.
pub fn step_volume(volume: f64, up: bool, fine: bool) -> f64 {
    let direction = if up { 1.0 } else { -1.0 };
    let step = if fine { FINE_STEP } else { STEP };
    js_round(clamp01(clamp01(volume) + direction * step) * STEPS_PER_UNIT) / STEPS_PER_UNIT
}

/// A level as the settings keep it: a range input's text.
pub fn stored_volume(level: f64) -> String {
    js_number(clamp01(level))
}

/// "30%".
pub fn volume_label(level: f64) -> String {
    format!("{}%", js_number(js_round(level * 100.0)))
}

/// The sound delay's "0.13s" (JavaScript's toFixed(2): 0.125 rounds up).
pub fn delay_label(delay: f64) -> String {
    format!("{}s", js_to_fixed(delay, 2))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeIcon {
    Mute,
    Down,
    Up,
}

impl VolumeIcon {
    /// The icon's name in shared/icons.json.
    pub fn name(self) -> &'static str {
        match self {
            VolumeIcon::Mute => "volume-mute",
            VolumeIcon::Down => "volume-down",
            VolumeIcon::Up => "volume-up",
        }
    }
}

pub fn volume_icon(master: f64) -> VolumeIcon {
    if master <= MUTED_UP_TO {
        VolumeIcon::Mute
    } else if master < LOUD_FROM {
        VolumeIcon::Down
    } else {
        VolumeIcon::Up
    }
}

/// M: muting saves the master, unmuting gives it back.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mute {
    saved: Option<f64>,
}

impl Mute {
    /// The master's new level.
    pub fn toggle(&mut self, master: f64) -> f64 {
        match self.saved.take() {
            Some(saved) => saved,
            None => {
                self.saved = Some(master);
                0.0
            }
        }
    }

    pub fn muted(&self) -> bool {
        self.saved.is_some()
    }
}
