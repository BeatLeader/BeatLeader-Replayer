//! BeatEffectSpawner / BeatEffect: the note spawn flash

use bsr_format::beatmap::ColorType;
use glam::{Quat, Vec3, Vec4};

use crate::level::time_rows::GameplayType;
use crate::level::Level;
use crate::unity_math::{d, st};

/// BeatEffectSpawner._effectDuration.
pub(crate) const EFFECT_DURATION: f32 = 0.4;
/// BeatEffectSpawner._bombColorEffect (0.1, 0.1, 0.1).
pub const BOMB_COLOR_EFFECT: f32 = 0.1;
/// HandleNoteDidStartJump: the effect sits 0.15 below the jump-start point.
pub(crate) const SPAWN_Y_OFFSET: f32 = 0.15;

/// AnimationCurve keys (time, value, inSlope, outSlope); weightedMode 0, wrap clamp.
pub type Keys = &'static [[f32; 4]];

/// _lightIntensityCurve (both prefabs).
pub(crate) const LIGHT_INTENSITY_CURVE: Keys = &[
    [0.0, 0.0, 0.0, 0.0],
    [0.15, 0.7, 0.024_424_182, 0.024_424_182],
    [1.0, 0.0, 0.0, 0.0],
];
/// _spriteXScaleCurve (both prefabs).
pub(crate) const SPRITE_X_SCALE_CURVE: Keys =
    &[[0.0, 2.5, -2.594_448_3, -2.594_448_3], [0.9, 0.0, 0.0, 0.0]];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatEffectPrefab {
    /// The Light child's TubeBloomPrePassLight._bloomFogIntensityMultiplier.
    pub bloom_fog_intensity_multiplier: f32,
    pub sprite_y_scale_curve: Keys,
    pub transparency_curve: Keys,
}

/// BeatEffect: NoCeiling environments.
pub const BEAT_EFFECT: BeatEffectPrefab = BeatEffectPrefab {
    bloom_fog_intensity_multiplier: 0.5,
    sprite_y_scale_curve: &[[0.0, 0.0, 20.0, 20.0], [1.0, 20.0, 0.0, 0.0]],
    transparency_curve: &[
        [0.0, 0.0, 0.0, 0.0],
        [0.051_426_698, 0.598_983_76, 0.024_424_182, 0.024_424_182],
        [0.2, 0.2, 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0],
    ],
};

/// ShortBeatEffect: LowCeiling environments.
pub const SHORT_BEAT_EFFECT: BeatEffectPrefab = BeatEffectPrefab {
    bloom_fog_intensity_multiplier: 1.2,
    sprite_y_scale_curve: &[[0.0, 0.0, 4.0, 4.0], [1.0, 4.0, 0.0, 0.0]],
    transparency_curve: &[
        [0.0, 0.0, 0.0, 0.0],
        [0.051_426_698, 0.601_211_55, 0.024_424_182, 0.024_424_182],
        [0.201_426_7, 0.351_211_55, 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0],
    ],
};

/// The Light child's TubeBloomPrePassLight (both prefabs): 4 m up from the effect point; alphas
pub const LIGHT_LENGTH: f32 = 4.0;
pub const LIGHT_CENTER: f32 = 0.0;
pub const LIGHT_WIDTH: f32 = 0.1;

/// SpriteV: localPosition y under the effect root
pub const SPRITE_LOCAL_Y: f32 = 0.029;
pub const SPRITE_WIDTH: f32 = 28.0 / 128.0;
pub const SPRITE_HEIGHT: f32 = 140.0 / 128.0;

/// AnimationCurve.Evaluate (plain Hermite keys, clamped outside the key range).
pub fn eval_curve(keys: &[[f32; 4]], t: f32) -> f32 {
    if t <= keys[0][0] {
        return keys[0][1];
    }
    let last = keys[keys.len() - 1];
    if t >= last[0] {
        return last[1];
    }
    let mut i = 1;
    while keys[i][0] < t {
        i += 1;
    }
    let (k0, k1) = (keys[i - 1], keys[i]);
    let dt = k1[0] - k0[0];
    let u = (t - k0[0]) / dt;
    let (u2, u3) = (u * u, u * u * u);
    (2.0 * u3 - 3.0 * u2 + 1.0) * k0[1]
        + (u3 - 2.0 * u2 + u) * k0[3] * dt
        + (-2.0 * u3 + 3.0 * u2) * k1[1]
        + (u3 - u2) * k1[2] * dt
}

/// The frames the game ran at: song times (ascending) and each frame's Time.deltaTime where known
#[derive(Clone, Debug, Default)]
pub struct FrameClock {
    pub times: Vec<f32>,
    pub dts: Vec<f32>,
    /// Frames that held the song time (left out of `times`): (the frame they follow, their
    /// Time.deltaTime), ascending.
    pub repeats: Vec<(usize, f32)>,
}

#[derive(Clone, Copy, Debug)]
struct Effect {
    note: u32,
    ts: f32,
    /// Bombs and chain links: their controllers update after BeatEffectSpawner
    late: bool,
    bomb: bool,
    color: ColorType,
    position: Vec3,
    rotation: Quat,
    spawn_frame: Option<u32>,
    chroma_color: Option<Vec4>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatEffectState {
    pub note: u32,
    pub position: Vec3,
    pub rotation: Quat,
    pub color: ColorType,
    /// A bomb: _bombColorEffect.
    pub bomb: bool,
    pub t: f32,
    pub light_alpha: f32,
    pub sprite_alpha: f32,
    /// The SpriteV localScale x / y.
    pub sprite_scale: [f32; 2],
    /// Chroma's colorizer color at the jump start (animated at path time 0, else static); None
    pub chroma_color: Option<Vec4>,
}

#[derive(Clone, Debug)]
pub struct BeatEffects {
    effects: Vec<Effect>,
    clock: FrameClock,
    replay_clock: bool,
    placed: (Option<f32>, u32),
    time_scale: f32,
    pub prefab: BeatEffectPrefab,
    /// PlayerSpecificSettings.hideNoteSpawnEffect.
    pub hidden: bool,
}

pub struct BeatEffectsSetup {
    fx: BeatEffects,
    next: usize,
    at_pose: crate::heck::TrackFrame,
    at_start: crate::heck::TrackFrame,
}

impl BeatEffectsSetup {
    pub fn step(&mut self, level: &Level, n: usize) -> bool {
        let hi = self.next.saturating_add(n).min(self.fx.effects.len());
        self.fx
            .place_range(level, self.next, hi, &mut self.at_pose, &mut self.at_start);
        self.next = hi;
        self.next == self.fx.effects.len()
    }

    pub fn finish(mut self, level: &Level) -> BeatEffects {
        self.step(level, usize::MAX);
        self.fx
    }
}

fn last_at_or_before(times: &[f32], t: f32) -> Option<usize> {
    times.partition_point(|&x| x <= t).checked_sub(1)
}

impl BeatEffects {
    pub fn new(level: &Level, clock: Option<FrameClock>) -> BeatEffects {
        BeatEffects::setup(level, clock).finish(level)
    }

    pub fn setup(level: &Level, clock: Option<FrameClock>) -> BeatEffectsSetup {
        let replay_clock = clock.is_none();
        let clock = clock.unwrap_or_else(|| FrameClock {
            times: level.replay.times.clone(),
            dts: Vec::new(),
            repeats: Vec::new(),
        });
        let mv = &level.movement;
        let mut effects: Vec<Effect> = level
            .notes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let ts = match n.overrides.noodle.as_deref().and_then(|o| o.movement) {
                    // the note's own jump: NoodleMovementDataProvider's per-object values
                    Some(m) => st(d(n.time) - d(m.half_jump_duration)),
                    None => {
                        let mut ts = st(d(n.time) - d(mv.at(n.time).half_jump_duration));
                        for _ in 0..4 {
                            let next = st(d(n.time) - d(mv.at(ts).half_jump_duration));
                            let done = (next - ts).abs() < 1e-5;
                            ts = next;
                            if done {
                                break;
                            }
                        }
                        ts
                    }
                };
                let bomb = n.gameplay == GameplayType::Bomb;
                Effect {
                    note: i as u32,
                    ts: ts.max(0.0),
                    late: bomb || n.gameplay == GameplayType::BurstSliderElement,
                    bomb,
                    color: n.color,
                    position: Vec3::ZERO,
                    rotation: Quat::IDENTITY,
                    spawn_frame: None,
                    chroma_color: None,
                }
            })
            .collect();
        effects.sort_by(|a, b| a.ts.total_cmp(&b.ts));
        let fx = BeatEffects {
            effects,
            clock,
            replay_clock,
            placed: (
                level.replay.last_frame_time(),
                level.replay.reordered_frames,
            ),
            time_scale: level.replay.time_scale.max(1e-3),
            prefab: BEAT_EFFECT,
            hidden: false,
        };
        BeatEffectsSetup {
            fx,
            next: 0,
            at_pose: crate::heck::TrackFrame::default(),
            at_start: crate::heck::TrackFrame::default(),
        }
    }

    pub fn append_frames(&mut self, level: &Level) {
        if self.replay_clock {
            self.clock.times.clone_from(&level.replay.times);
        }
        let (last, reordered) = self.placed;
        let from = if reordered != level.replay.reordered_frames {
            None
        } else {
            last
        };
        self.place(level, from);
    }

    fn place(&mut self, level: &Level, from: Option<f32>) {
        self.placed = (
            level.replay.last_frame_time(),
            level.replay.reordered_frames,
        );
        let lo = from.map_or(0, |f| self.effects.partition_point(|e| e.ts < f));
        let (mut at_pose, mut at_start) = (
            crate::heck::TrackFrame::default(),
            crate::heck::TrackFrame::default(),
        );
        self.place_range(level, lo, self.effects.len(), &mut at_pose, &mut at_start);
    }

    /// Places the effects `lo..hi`: the spawn frame
    fn place_range(
        &mut self,
        level: &Level,
        lo: usize,
        hi: usize,
        at_pose: &mut crate::heck::TrackFrame,
        at_start: &mut crate::heck::TrackFrame,
    ) {
        let heck = level.heck.as_deref();
        let noodle = level.mods.noodle && heck.is_some();
        let chroma = level.mods.chroma && heck.is_some();
        let direct = heck.is_some_and(|h| h.providers.is_empty());
        let no_providers = crate::heck::ProviderFrame::default();
        let times = &self.clock.times;
        let mv = &level.movement;
        for e in &mut self.effects[lo..hi] {
            e.spawn_frame = None;
            if times.len() > 1 && e.ts >= times[0] && e.ts < times[times.len() - 1] {
                e.spawn_frame = last_at_or_before(times, e.ts).map(|i| i as u32 + 1);
            }
            let n = &level.notes[e.note as usize];
            let pose = match heck.filter(|_| noodle) {
                Some(h) => {
                    let tp = e.spawn_frame.map_or(e.ts, |k| times[k as usize - 1]);
                    if direct {
                        crate::objects::notes::noodle_root_pose(
                            level,
                            e.note,
                            tp,
                            &crate::heck::noodle::AtTime {
                                heck: h,
                                t: tp,
                                providers: &no_providers,
                            },
                        )
                    } else {
                        h.evaluate(tp, &level.replay, &level.provider_inputs, at_pose);
                        crate::objects::notes::noodle_root_pose(
                            level,
                            e.note,
                            tp,
                            &crate::heck::noodle::FrameView {
                                heck: h,
                                frame: at_pose,
                            },
                        )
                    }
                }
                None => None,
            };
            (e.position, e.rotation) = match pose {
                Some((p, r)) => (p - Vec3::new(0.0, SPAWN_Y_OFFSET, 0.0), r),
                None => {
                    let m = mv.at(e.ts);
                    let hz = level.head_z(e.ts);
                    let start =
                        Vec3::new(0.0, 0.0, st(d(hz) + d(m.move_end_z()))) + n.spawn.move_offset;
                    (
                        n.spawn.world_rotation * start - Vec3::new(0.0, SPAWN_Y_OFFSET, 0.0),
                        n.spawn.world_rotation,
                    )
                }
            };
            // Chroma's NoteJumpColorize recolors at path time 0, before noteJumpDidStartEvent
            e.chroma_color = None;
            if let (true, Some(h)) = (chroma, heck) {
                let (init, animate) = crate::objects::notes::chroma_color_sources(level, n);
                let animated = n
                    .overrides
                    .noodle
                    .as_deref()
                    .filter(|o| animate && o.animated())
                    .and_then(|o| {
                        if direct {
                            crate::heck::noodle::color_offset(
                                o,
                                &crate::heck::noodle::AtTime {
                                    heck: h,
                                    t: e.ts,
                                    providers: &no_providers,
                                },
                                0.0,
                            )
                        } else {
                            h.evaluate(e.ts, &level.replay, &level.provider_inputs, at_start);
                            crate::heck::noodle::color_offset(
                                o,
                                &crate::heck::noodle::FrameView {
                                    heck: h,
                                    frame: at_start,
                                },
                                0.0,
                            )
                        }
                    });
                e.chroma_color = animated.or_else(|| n.overrides.color().filter(|_| init));
            }
        }
    }

    /// BeatEffect._elapsedTime at `now` (real seconds)
    fn elapsed(&self, e: &Effect, now: f32) -> f32 {
        let Some(k) = e.spawn_frame else {
            return (now - e.ts) / self.time_scale;
        };
        let k = k as usize;
        let times = &self.clock.times;
        let first = if e.late { k + 1 } else { k };
        if !self.clock.dts.is_empty() {
            let mut sum = 0.0f32;
            let mut j = first;
            let mut known = true;
            while j < times.len() && times[j] <= now {
                let dt = self.clock.dts.get(j).copied().unwrap_or(f32::NAN);
                if dt.is_nan() {
                    known = false;
                    break;
                }
                sum += dt;
                j += 1;
            }
            if known {
                return sum;
            }
        }
        let from = if e.late { times[k] } else { times[k - 1] };
        (now - from).max(0.0) / self.time_scale
    }

    /// The live effects at song time `now`
    pub fn frame(&self, now: f32, out: &mut Vec<BeatEffectState>) {
        out.clear();
        if self.hidden {
            return;
        }
        let window = EFFECT_DURATION * self.time_scale;
        let lo = self.effects.partition_point(|e| e.ts < now - window);
        for e in &self.effects[lo..] {
            if e.ts > now {
                break;
            }
            let t = (self.elapsed(e, now) / EFFECT_DURATION).clamp(0.0, 1.0);
            out.push(BeatEffectState {
                note: e.note,
                position: e.position,
                rotation: e.rotation,
                color: e.color,
                bomb: e.bomb,
                t,
                light_alpha: eval_curve(LIGHT_INTENSITY_CURVE, t),
                sprite_alpha: eval_curve(self.prefab.transparency_curve, t),
                sprite_scale: [
                    eval_curve(SPRITE_X_SCALE_CURVE, t),
                    eval_curve(self.prefab.sprite_y_scale_curve, t),
                ],
                chroma_color: e.chroma_color,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_hit_their_keys() {
        assert_eq!(eval_curve(LIGHT_INTENSITY_CURVE, 0.0), 0.0);
        assert!((eval_curve(LIGHT_INTENSITY_CURVE, 0.15) - 0.7).abs() < 1e-6);
        assert_eq!(eval_curve(LIGHT_INTENSITY_CURVE, 1.0), 0.0);
        assert_eq!(eval_curve(BEAT_EFFECT.sprite_y_scale_curve, 2.0), 20.0);
        assert!((eval_curve(SPRITE_X_SCALE_CURVE, 0.0) - 2.5).abs() < 1e-6);
    }

    #[test]
    fn last_frame_lookup() {
        let t = [0.0, 0.1, 0.2];
        assert_eq!(last_at_or_before(&t, 0.15), Some(1));
        assert_eq!(last_at_or_before(&t, 0.1), Some(1));
        assert_eq!(last_at_or_before(&t, -1.0), None);
    }
}
