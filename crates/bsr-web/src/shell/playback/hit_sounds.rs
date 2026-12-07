use bsr_shell_play::hitplan::{self, ClipSet, CutResult};
use wasm_bindgen::prelude::*;

const PLANNED_FLOATS: usize = 9;

#[wasm_bindgen]
#[derive(Clone, Copy)]
pub struct HitSoundRules {
    pub bad_gain: f64,
    pub swap_latency: f64,
    pub static_window: f64,
    pub real_window: f64,
    pub pitch_max: f64,
}

#[wasm_bindgen]
pub fn hit_sound_rules() -> HitSoundRules {
    HitSoundRules {
        bad_gain: hitplan::BAD_GAIN * hitplan::GAME_GAIN,
        swap_latency: hitplan::SWAP_LATENCY,
        static_window: hitplan::STATIC_WINDOW,
        real_window: hitplan::REAL_WINDOW,
        pitch_max: hitplan::PITCH_MAX,
    }
}

#[wasm_bindgen]
pub fn hit_real_start(hit_point: f64) -> Vec<f64> {
    let (delay, offset) = hitplan::real_offset(hit_point);
    vec![delay, offset]
}

#[wasm_bindgen]
pub fn hit_plan_static(
    cut_sounds: &[f32],
    hit_point: f64,
    game_clips: bool,
    bad_game: bool,
) -> Vec<f64> {
    let planned = hitplan::plan_static(cut_sounds, game_clips, bad_game);
    let mut out = Vec::with_capacity(planned.len() * PLANNED_FLOATS);
    let index = |clip: Option<usize>| clip.map_or(-1.0, |c| c as f64);
    for sound in &planned {
        out.extend_from_slice(&[
            f64::from(sound.time),
            hit_point / sound.pitch,
            sound.pitch,
            f64::from(sound.multiplier),
            f64::from(u8::from(sound.set == ClipSet::Short)),
            match sound.result {
                CutResult::None => 0.0,
                CutResult::Good => 1.0,
                CutResult::Bad => 2.0,
                CutResult::Miss => 3.0,
            },
            f64::from(sound.delivered),
            index(sound.clip),
            index(sound.bad_clip),
        ]);
    }
    out
}

#[wasm_bindgen]
pub fn hit_plan_real(times: &[f32]) -> Vec<u32> {
    hitplan::plan_real_clips(times)
        .into_iter()
        .map(|clip| clip as u32)
        .collect()
}

#[wasm_bindgen]
pub fn hit_miss_curve(duration: f64) -> Vec<f32> {
    hitplan::miss_curve(duration)
}
