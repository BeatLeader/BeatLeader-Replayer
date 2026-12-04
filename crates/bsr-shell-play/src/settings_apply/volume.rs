use bsr_shell_core::settings::Settings;

const STEP: f64 = 0.05;
const FINE_STEP: f64 = 0.025;
const STEPS_PER_UNIT: f64 = 1000.0;

pub fn clamp01(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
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

pub fn volume_levels(settings: &Settings) -> VolumeLevels {
    let master = clamp01(settings.num("volume"));
    let music = clamp01(settings.num("musicMix"));
    let hits = clamp01(settings.num("hitSoundMix"));
    VolumeLevels {
        master,
        music,
        hits,
        song: master * music,
        hit: master * hits,
    }
}

pub fn step_volume(volume: f64, up: bool, fine: bool) -> f64 {
    let direction = if up { 1.0 } else { -1.0 };
    let step = if fine { FINE_STEP } else { STEP };
    (clamp01(clamp01(volume) + direction * step) * STEPS_PER_UNIT).round() / STEPS_PER_UNIT
}
