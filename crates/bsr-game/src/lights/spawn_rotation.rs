//! 90 / 360 levels: the lane-rotation components, fed by the gameplay objects instead of events.
//!
//! - EnvironmentSpawnRotation: the target is the rotation of the last object its callback (`aheadTime` early)
//!   delivered; FixedUpdate lerps toward it by fixedDeltaTime * smooth; LateUpdate sets the notes' global
//!   `_SpawnRotation` = Euler(0, -LerpUnclamped(prev, current, InterpolationFactor), 0).
//! - BeatLineManager: a line per spawned note, held from its spawn until its time; Update leaves midRotation /
//!   rotationRange over the active lines (the first line's rotation plus the extreme DeltaAngles around it). Only the
//!   rotations are ported, not the lines.
//! - FlyingGameHUDRotation: FixedUpdate aims at the lines' mid rotation widened to include the spawn target (else the
//!   target), `_yAngle = LerpUnclamped(_yAngle, _yAngle + DeltaAngle(_yAngle, aim), fixedDeltaTime * smooth)`;
//!   LateUpdate sets the world eulerAngles (0, LerpUnclamped(prev, _yAngle, InterpolationFactor), 0).
//! - SpawnRotationChevronManager (an environment component, any level): a chevron per active direction. Per frame the
//!   queued objects pop at `time - spawnAheadTime + waitingDuration`; a direction fades in until `time -
//!   halfJumpDuration + jumpStartOffset` (when far enough past its last fade-out) and fades out from `time + duration +
//!   cutOffset`; a sole active direction is held lit; one past its fade-out is despawned, its DirectionData kept.
//!
//! The FixedUpdate components run on the rings' fixed-step grid with checkpoints for seeks; the chevron manager runs
//! once per frame of the light show's clock at setup.

use glam::Quat;

use super::rings::{CHECKPOINT_STEPS, FIXED_DT};
use super::v3::delta_angle;
use crate::level::Level;
use crate::movement::MovementModel;
use crate::timerow::GameplayType;
use crate::umath::{clamp01, d, lerp_unclamped, st};

/// The BeatmapObjectData the callbacks deliver, in order: (time, duration, rotation). Chain links are no data of their
/// own.
pub(crate) fn beatmap_objects(level: &Level) -> Vec<(f32, f32, i32)> {
    let mut objects: Vec<(f32, f32, i32)> = Vec::new();
    for n in level.notes.iter().filter(|n| n.gameplay != GameplayType::BurstSliderElement) {
        objects.push((n.time, 0.0, n.rotation));
    }
    objects.extend(level.obstacles.iter().map(|o| (o.time, o.duration, o.rotation)));
    objects.extend(level.arcs.iter().map(|a| (a.time, 0.0, a.rotation)));
    objects.extend(level.chains.iter().map(|c| (c.time, 0.0, c.rotation)));
    objects.sort_by(|a, b| a.0.total_cmp(&b.0));
    objects
}

/// The step state of EnvironmentSpawnRotation and the FlyingGameHUDRotations.
#[derive(Clone, Debug, Default)]
struct StepState {
    /// Steps run (0: the scene start).
    step: u64,
    env: f32,
    env_prev: f32,
    /// Per HUD node: (_yAngle, _prevYAngle).
    yaw: Vec<(f32, f32)>,
    delivered: usize,
}

/// EnvironmentSpawnRotation, BeatLineManager's mid rotation and FlyingGameHUDRotation (rotation levels only).
pub(crate) struct LaneRotation {
    smooth: f32,
    /// (callback time = object time - aheadTime, rotation), in delivery order.
    targets: Vec<(f32, i32)>,
    /// The notes' beat lines: (note time, spawn time, eulerAngles.y in [0, 360)), by note time.
    lines: Vec<(f32, f32, f32)>,
    /// The longest note time - spawn time.
    max_lead: f32,
    hud_smooth: Vec<f32>,
    /// Song seconds per fixed step.
    span: f64,
    checkpoints: Vec<StepState>,
    live: StepState,
}

impl LaneRotation {
    pub fn new(level: &Level, ahead: f32, smooth: f32, hud_smooth: Vec<f32>, time_scale: f32) -> LaneRotation {
        let targets: Vec<(f32, i32)> = beatmap_objects(level).into_iter().map(|o| (st(d(o.0) - d(ahead)), o.2)).collect();
        // noteWasSpawnedEvent: every note controller, chain links and bombs included; worldRotation.eulerAngles.y
        let mut lines: Vec<(f32, f32, f32)> = level
            .notes
            .iter()
            .map(|n| {
                let (y, _, _) = n.spawn.world_rotation.to_euler(glam::EulerRot::YXZ);
                (n.time, n.spawn_time, y.to_degrees().rem_euclid(360.0))
            })
            .collect();
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        let max_lead = lines.iter().map(|l| l.0 - l.1).fold(0.0f32, f32::max);
        let live = StepState { yaw: vec![(0.0, 0.0); hud_smooth.len()], ..StepState::default() };
        LaneRotation { smooth, targets, lines, max_lead, hud_smooth, span: FIXED_DT as f64 * time_scale.max(1e-3) as f64, checkpoints: vec![live.clone()], live }
    }

    /// BeatLineManager.Update: (midRotation, rotationRange) of the active lines, None without one. The first line (the
    /// dictionary's first entry) is the earliest spawned.
    fn mid_rotation(&self, t: f32) -> Option<(f32, f32)> {
        let lo = self.lines.partition_point(|l| l.0 <= t);
        let mut active: Vec<(f32, f32)> = self.lines[lo..].iter().take_while(|l| l.0 <= t + self.max_lead).filter(|l| l.1 <= t).map(|l| (l.1, l.2)).collect();
        if active.is_empty() {
            return None;
        }
        active.sort_by(|a, b| a.0.total_cmp(&b.0));
        let first = active[0].1;
        let (mut neg, mut pos) = (0.0f32, 0.0f32);
        for &(_, r) in &active[1..] {
            let dd = delta_angle(first, r);
            if dd > 0.0 && pos < dd {
                pos = dd;
            } else if dd < 0.0 && neg > dd {
                neg = dd;
            }
        }
        Some((st(d(first) + (d(neg) + d(pos)) * 0.5), st(d(pos) - d(neg))))
    }

    /// One FixedUpdate (step k at song time k * span): the objects the callbacks delivered by then set the target.
    fn fixed_step(&self, s: &mut StepState) {
        s.step += 1;
        let cut = (s.step as f64 * self.span) as f32;
        while s.delivered < self.targets.len() && self.targets[s.delivered].0 <= cut {
            s.delivered += 1;
        }
        let target = s.delivered.checked_sub(1).map_or(0.0, |i| self.targets[i].1 as f32);
        // EnvironmentSpawnRotation.FixedUpdate
        s.env_prev = s.env;
        s.env = lerp_unclamped(s.env, target, clamp01(st(d(FIXED_DT) * d(self.smooth))));
        // FlyingGameHUDRotation.FixedUpdate: the mid rotation BeatLineManager's last Update left
        let mid = self.mid_rotation(cut);
        for (k, (yaw, prev)) in s.yaw.iter_mut().enumerate() {
            let aim = match mid {
                Some((mid, range)) => {
                    let num2 = delta_angle(mid, target);
                    let (mut lo, mut hi) = (st(-d(range) * 0.5), st(d(range) * 0.5));
                    if num2 > hi {
                        hi = num2;
                    } else if num2 < lo {
                        lo = num2;
                    }
                    st(d(mid) + (d(lo) + d(hi)) * 0.5)
                }
                None => target,
            };
            let aim = st(d(*yaw) + d(delta_angle(*yaw, aim)));
            *prev = *yaw;
            *yaw = lerp_unclamped(*yaw, aim, st(d(FIXED_DT) * d(self.hud_smooth[k])));
        }
    }

    /// Advances to the steps run by song time `t` (a seek: from the nearest checkpoint).
    pub fn advance(&mut self, t: f32) {
        let k = if t < 0.0 { 0 } else { ((t as f64 + 1e-6) / self.span).floor() as u64 };
        if k < self.live.step || k - self.live.step > CHECKPOINT_STEPS {
            let c = ((k / CHECKPOINT_STEPS) as usize).min(self.checkpoints.len() - 1);
            if !(self.live.step <= k && self.live.step >= self.checkpoints[c].step) {
                self.live.clone_from(&self.checkpoints[c]);
            }
        }
        let mut live = std::mem::take(&mut self.live);
        while live.step < k {
            self.fixed_step(&mut live);
            if live.step.is_multiple_of(CHECKPOINT_STEPS) && (live.step / CHECKPOINT_STEPS) as usize == self.checkpoints.len() {
                self.checkpoints.push(live.clone());
            }
        }
        self.live = live;
    }

    /// TimeHelper.InterpolationFactor after [`LaneRotation::advance`]`(t)`: 1 + (t - last step) / step, the rings' model
    /// (the game's factor runs past 1 too).
    fn factor(&self, t: f32) -> f32 {
        let last = self.live.step as f64 * self.span;
        (1.0 + (t as f64 - last).max(0.0) / self.span) as f32
    }

    /// EnvironmentSpawnRotation.LateUpdate: the angle of `_SpawnRotation` (the matrix is Euler(0, -angle, 0)).
    pub fn spawn_rotation(&self, t: f32) -> f32 {
        lerp_unclamped(self.live.env_prev, self.live.env, self.factor(t))
    }

    /// FlyingGameHUDRotation.LateUpdate: HUD node `k`'s world rotation.
    pub fn hud_rotation(&self, k: usize, t: f32) -> Quat {
        let (yaw, prev) = self.live.yaw[k];
        crate::umath::euler_deg(0.0, lerp_unclamped(prev, yaw, self.factor(t)), 0.0)
    }
}

/// SpawnRotationChevronManager's serialized fields.
#[derive(Clone, Debug)]
pub(crate) struct ChevronParams {
    pub fade_in: f32,
    pub fade_out: f32,
    pub jump_start_offset: f32,
    pub cut_offset: f32,
    pub fade_in_curve: Vec<[f32; 4]>,
    pub fade_out_curve: Vec<[f32; 4]>,
}

#[derive(Clone, Copy, Debug, Default)]
struct DirectionData {
    fade_out_start: f32,
    fade_in_end: f32,
    /// SpawnRotationChevron._lightAmount of its current chevron.
    amount: f32,
}

/// The chevron manager over a frame timeline: per frame, the active directions and their light amounts.
pub(crate) struct Chevrons {
    /// Per frame (`frames[i]` = its song time): `amounts[offsets[i]..offsets[i + 1]]` = (direction index, light amount)
    /// of the active directions after its Update.
    frames: Vec<f32>,
    offsets: Vec<u32>,
    amounts: Vec<(u32, f32)>,
}

impl Chevrons {
    /// Runs the manager's Update over `frames` (fewer than two: a 90 Hz grid over the objects). `dirs`: the objects'
    /// distinct rotations, ascending.
    pub fn new(objects: &[(f32, f32, i32)], dirs: &[i32], mv: &MovementModel, p: &ChevronParams, frames: &[f32], curve: impl Fn(&[[f32; 4]], f32) -> f32) -> Chevrons {
        let grid: Vec<f32>;
        let frames = if frames.len() >= 2 {
            frames
        } else {
            let end = objects.iter().map(|o| o.0 + o.1).fold(0.0f32, f32::max) + 2.0;
            grid = (0..((end + 2.0) * 90.0) as usize).map(|i| i as f32 / 90.0 - 2.0).collect();
            &grid
        };
        let mut data: Vec<DirectionData> = vec![DirectionData::default(); dirs.len()];
        let mut active: Vec<u32> = Vec::new();
        let mut next = 0usize;
        let mut out = Chevrons { frames: Vec::with_capacity(frames.len()), offsets: vec![0], amounts: Vec::new() };
        for &t in frames {
            let m = mv.at(t);
            // the queue: an object pops once songTime - (time - spawnAheadTime) reaches waitingDuration
            while next < objects.len() && d(t) - (d(objects[next].0) - d(mv.spawn_ahead_time)) >= d(m.waiting_duration) {
                let (time, duration, rotation) = objects[next];
                next += 1;
                let Ok(k) = dirs.binary_search(&rotation) else { continue };
                let v = &mut data[k];
                if !active.contains(&(k as u32)) {
                    // a pooled chevron at light amount 0; the direction's DirectionData is made once
                    active.push(k as u32);
                    v.amount = 0.0;
                }
                let in_end = st(d(time) - d(m.half_jump_duration) + d(p.jump_start_offset));
                let out_start = st(d(st(d(time) + d(duration))) + d(p.cut_offset));
                if d(in_end) - d(p.fade_in) > d(v.fade_out_start) + d(p.fade_out) {
                    v.fade_in_end = in_end;
                }
                v.fade_out_start = v.fade_out_start.max(out_start);
            }
            // a sole active direction stays lit (the song's end is not modelled)
            if active.len() == 1 {
                let v = &mut data[active[0] as usize];
                v.fade_in_end = v.fade_in_end.min(st(d(t) - d(p.fade_in) + d(p.jump_start_offset)));
                v.fade_out_start = v.fade_out_start.max(st(d(t) + d(p.fade_out) + d(p.jump_start_offset)));
            }
            let mut despawn = Vec::new();
            for &k in &active {
                let v = &mut data[k as usize];
                if v.fade_in_end < t && v.fade_out_start > t {
                    v.amount = 1.0;
                } else if v.fade_in_end > t {
                    v.amount = curve(&p.fade_in_curve, clamp01(st(1.0 - (d(v.fade_in_end) - d(t)) / d(p.fade_in))));
                } else if d(v.fade_out_start) + d(p.fade_out) < d(t) {
                    despawn.push(k);
                    continue;
                } else if v.fade_out_start < t {
                    v.amount = curve(&p.fade_out_curve, clamp01(st((d(t) - d(v.fade_out_start)) / d(p.fade_out))));
                }
                out.amounts.push((k, v.amount));
            }
            active.retain(|k| !despawn.contains(k));
            out.frames.push(t);
            out.offsets.push(out.amounts.len() as u32);
        }
        out
    }

    /// The active directions and their light amounts after the Update of the last frame at or before `t`.
    pub fn at(&self, t: f32) -> &[(u32, f32)] {
        let n = self.frames.partition_point(|&f| f <= t);
        if n == 0 {
            return &[];
        }
        &self.amounts[self.offsets[n - 1] as usize..self.offsets[n] as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movement::NoteJumpValue;

    #[test]
    fn chevron_directions() {
        // NJS 10 at 60 BPM, offset 0: half jump 1 s, spawn ahead 1.5 s, no waiting
        let mv = MovementModel::new(60.0, 10.0, NoteJumpValue::BeatOffset(0.0), Vec::new());
        let p = ChevronParams { fade_in: 1.0, fade_out: 0.3, jump_start_offset: 0.0, cut_offset: -0.15, fade_in_curve: Vec::new(), fade_out_curve: Vec::new() };
        let objects = [(10.0, 0.0, 0), (20.0, 0.0, 45)];
        let frames: Vec<f32> = (0..3000).map(|i| i as f32 / 100.0).collect();
        let c = Chevrons::new(&objects, &[0, 45], &mv, &p, &frames, |_, x| x);
        // nothing before the first pop (10 - 1.5)
        assert!(c.at(8.0).is_empty());
        // the first direction alone: a fresh DirectionData (fade-out start 0) takes the fade-in end 9 - 1 > 0.3; once it
        // is the sole active direction the manager holds it lit
        assert_eq!(c.at(8.6), &[(0, 1.0)]);
        // the second pops at 18.5: the first stops being held, fades out from its last pushed start (+0.3 s) and despawns
        assert_eq!(c.at(18.6).len(), 2);
        assert_eq!(c.at(19.5), &[(1, 1.0)]);
    }

    #[test]
    fn hud_aim_widens_to_the_target() {
        // lines at 0 and 30 (mid 15, range 30); a target at 60 widens the window to [-15, 45]
        let (mid, range) = (15.0f32, 30.0f32);
        let num2 = delta_angle(mid, 60.0);
        let (mut lo, mut hi) = (-range * 0.5, range * 0.5);
        if num2 > hi {
            hi = num2;
        } else if num2 < lo {
            lo = num2;
        }
        assert_eq!(mid + (lo + hi) * 0.5, 30.0);
        assert_eq!(delta_angle(350.0, 10.0), 20.0);
    }
}
