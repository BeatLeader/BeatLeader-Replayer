//! site/src/app/hitsounds.ts's plan: bsr-shell-play's hitplan (each cut sound's pitch and clips, the miss fade, the
//! windows, realHitsounds' timing). The page's scheduler keeps the WebAudio nodes.

use bsr_shell_play::hitplan::{self, ClipSet, CutResult};
use wasm_bindgen::prelude::*;

/// Per sound in [`hit_plan_static`]'s answer.
const PLANNED_FLOATS: usize = 9;

/// The scheduler's rules: a BadCut clip's gain, the late step of the game's volume changes, how late a passed note still
/// sounds (static: x speed; realHitsounds) and the highest pitch.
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

/// realHitsounds' start for a sound whose hit is `hit_point` s into its file: [how much later it starts (s), where in its
/// file (s)].
#[wasm_bindgen]
pub fn hit_real_start(hit_point: f64) -> Vec<f64> {
    let (delay, offset) = hitplan::real_offset(hit_point);
    vec![delay, offset]
}

/// The game's cut sounds (Player.cut_sounds) as planned, 9 floats each: [note time, lead (s of song time at speed 1
/// the sound starts before the note: `hit_point` / pitch), pitch, volume multiplier, short set (0 / 1), result (0 none, 1
/// good, 2 bad, 3 miss), delivery (infinity: none), its game clip (-1: none), its BadCut clip (-1: none)]. `game_clips`:
/// the game's clips play (a clip per sound), `bad_game`: badCutSound "game".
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

/// realHitsounds: the game's long-set clip per delivery (Player.hit_times(true)).
#[wasm_bindgen]
pub fn hit_plan_real(times: &[f32]) -> Vec<u32> {
    hitplan::plan_real_clips(times)
        .into_iter()
        .map(|clip| clip as u32)
        .collect()
}

/// A missed note's fade from its note time over `duration` s (200 points a second).
#[wasm_bindgen]
pub fn hit_miss_curve(duration: f64) -> Vec<f32> {
    hitplan::miss_curve(duration)
}
