use super::contacts::World;
use super::physics::{Body, Pair, Sim};
use super::{CutRecord, NoteDebrisSpawner, CUTOUT_CURVE, FIXED_DT};
use crate::objects::beat_effects::eval_curve;

fn frame_span(times: &[f32], delivered: f32, now: f32) -> (usize, usize) {
    (
        times.partition_point(|&x| x < delivered),
        times.partition_point(|&x| x < now),
    )
}

impl NoteDebrisSpawner {
    /// A cut's frames from its Init through the frame at `now`.
    pub(super) fn lifetime(
        &self,
        cut: &CutRecord,
        pair: &Pair,
        now: f32,
        frozen: u32,
        dt: f32,
    ) -> Lifetime {
        let delivered = cut.delivered_at;
        let (k0, end) = frame_span(&self.times, delivered, now);
        let first = if self.times.get(k0) == Some(&delivered) {
            k0 + 1
        } else {
            k0
        };
        let first = first.min(end);
        let shift = |k: usize| self.shift.get(k).copied().unwrap_or(0.0);
        let base = first.checked_sub(1).map_or(0.0, shift);
        let has_now = now > delivered;
        let count = end - first + usize::from(has_now) + frozen as usize;
        let life = pair.life * self.time_scale;
        // despawned in the recorded frame after the first whose elapsed time reached its life (on
        // the song clock: never earlier than on the run's)
        let reached =
            first + self.times[first..end].partition_point(|&t| t - delivered < life + 1e-4);
        let last_step = match reached + 1 {
            k if k < end => self.steps_before(self.times[k], self.entry(k, end, now, dt, 0.0).1),
            _ => i64::MAX,
        };
        // NoteDebris.Update reads the elapsed time before this frame
        let before_last = match count {
            0 => None,
            1 => Some(delivered),
            _ => {
                let i = count - 2;
                let k = if i < end - first {
                    first + i
                } else {
                    end + usize::from(!has_now) + (i - (end - first))
                };
                Some(self.entry(k, end, now, dt, base).1)
            }
        };
        Lifetime {
            delivered,
            first,
            base,
            has_now,
            elapsed: before_last.map(|t| (t - delivered) / self.time_scale),
            born: self.steps_before(delivered, delivered + base),
            last_step,
        }
    }

    /// The FixedUpdates before a frame at `song`, `moved` on the run's clock: Unity's grid, or a
    /// run's own record of it.
    fn steps_before(&self, song: f32, moved: f32) -> i64 {
        match self.fixed_steps.as_ref().filter(|f| !f.cuts.is_empty()) {
            Some(f) => f.cuts.partition_point(|&c| c < song) as i64,
            None => (moved / (FIXED_DT * self.time_scale)).floor() as i64,
        }
    }

    /// Frame entry `k` (recorded frames below `end`, the frame at `now`, then the frozen ones): its
    /// song time, and its run-clock time (Time.time · timeScale) less `base`.
    fn entry(&self, k: usize, end: usize, now: f32, dt: f32, base: f32) -> (f32, f32) {
        let shift = |k: usize| self.shift.get(k).copied().unwrap_or(0.0);
        if k < end {
            return (self.times[k], self.times[k] + (shift(k) - base));
        }
        let now_moved = if self.times.get(end) == Some(&now) {
            self.times[end] + (shift(end) - base)
        } else {
            now + end.checked_sub(1).map_or(0.0, |k| shift(k) - base)
        };
        if k == end {
            return (now, now_moved);
        }
        (now, now_moved + (k - end) as f32 * dt * self.time_scale)
    }

    /// The group's halves from their Inits through the frame at `now`, FixedUpdates and
    /// simulate() shared: each one's pose and _Cutout, None once despawned.
    pub(super) fn simulate(
        &self,
        group: &[(&CutRecord, &Pair, Lifetime)],
        now: f32,
        frozen: u32,
        dt: f32,
    ) -> Vec<[Option<(Body, f32)>; 2]> {
        let time_scale = self.time_scale;
        let span = FIXED_DT * time_scale;
        let end = self.times.partition_point(|&x| x < now);
        let fixed = self.fixed_steps.as_ref().filter(|f| !f.cuts.is_empty());
        let mut runs: Vec<Run> = group
            .iter()
            .enumerate()
            .flat_map(|(g, (_, pair, lifetime))| {
                pair.halves.iter().enumerate().map(move |(half, init)| {
                    let mut sim = Sim::new(init);
                    // the Init frame's LateUpdate is skipped
                    sim.simple_first = false;
                    Run {
                        id: (g * 2 + half) as u32,
                        life: pair.life,
                        lifetime: *lifetime,
                        sim,
                        prev_time: lifetime.delivered,
                        last_frame: lifetime.delivered,
                        elapsed: None,
                        dead: false,
                    }
                })
            })
            .collect();
        let mut world = World::new(self.boxes);
        let mut step = runs.iter().map(|run| run.lifetime.born).min().unwrap_or(0);
        let start = runs
            .iter()
            .map(|run| run.lifetime.first)
            .min()
            .unwrap_or(end);
        let mut last_moved = None;
        for k in start..=end + frozen as usize {
            if !runs.iter().any(|run| run.lifetime.runs_entry(k, end)) {
                continue;
            }
            let (song, moved) = self.entry(k, end, now, dt, 0.0);
            let target = self.steps_before(song, moved);
            while step < target {
                step += 1;
                for run in runs.iter_mut().filter(|run| run.present(step)) {
                    run.sim.fixed_update();
                }
                let mut actors: Vec<_> = runs
                    .iter_mut()
                    .filter(|run| run.present(step))
                    .map(|run| run.sim.actor(run.id))
                    .collect();
                world.simulate(&mut actors, FIXED_DT);
            }
            for i in 0..runs.len() {
                let run = &mut runs[i];
                if run.dead || !run.lifetime.runs_entry(k, end) {
                    continue;
                }
                let elapsed = (run.last_frame - run.lifetime.delivered) / time_scale;
                if elapsed >= run.life {
                    run.dead = true;
                    let id = run.id;
                    let mut actors: Vec<_> = runs
                        .iter_mut()
                        .filter(|run| run.present(step))
                        .map(|run| run.sim.actor(run.id))
                        .collect();
                    world.removed(id, &mut actors);
                    continue;
                }
                run.elapsed = Some(elapsed);
                let run_time = self.entry(k, end, now, dt, run.lifetime.base).1;
                if !run.sim.rigid && run_time > run.prev_time {
                    run.sim.simple_step((run_time - run.prev_time) / time_scale);
                    run.prev_time = run_time;
                }
                run.last_frame = run_time;
            }
            last_moved = Some(moved);
        }
        // RigidbodyInterpolation.Interpolate: (Time.time - Time.fixedTime) / fixedDeltaTime, which
        // a run's freeze dump gives as TimeHelper.InterpolationFactor
        let interpolation = match (fixed, last_moved) {
            (Some(f), _) => f.interp_at(now).unwrap_or(1.0),
            (None, Some(m)) => ((m - step as f32 * span) / span).clamp(0.0, 1.0),
            (None, None) => 1.0,
        };
        let drawn = |run: &Run| -> Option<(Body, f32)> {
            if run.dead {
                return None;
            }
            let Some(elapsed) = run.elapsed else {
                return Some((run.sim.body, eval_curve(CUTOUT_CURVE, 0.0)));
            };
            let body = if run.sim.rigid {
                Body {
                    position: run
                        .sim
                        .prev
                        .position
                        .lerp(run.sim.body.position, interpolation),
                    rotation: run
                        .sim
                        .prev
                        .rotation
                        .slerp(run.sim.body.rotation, interpolation),
                }
            } else {
                run.sim.body
            };
            Some((body, eval_curve(CUTOUT_CURVE, elapsed / run.life)))
        };
        runs.chunks(2)
            .map(|halves| [drawn(&halves[0]), drawn(&halves[1])])
            .collect()
    }
}

/// A cut's frames: the first after its Init, its clock's offset there, and the elapsed time its
/// halves' last Update read (None before their first).
#[derive(Clone, Copy, Debug)]
pub(super) struct Lifetime {
    delivered: f32,
    first: usize,
    base: f32,
    has_now: bool,
    elapsed: Option<f32>,
    /// The FixedUpdates before the Init frame, and the last one before the halves despawn.
    pub(super) born: i64,
    pub(super) last_step: i64,
}

impl Lifetime {
    pub(super) fn alive(&self, life: f32) -> bool {
        self.elapsed.is_none_or(|e| e < life)
    }

    /// Whether the halves run frame entry `k`.
    fn runs_entry(&self, k: usize, end: usize) -> bool {
        match k.cmp(&end) {
            std::cmp::Ordering::Less => k >= self.first,
            std::cmp::Ordering::Equal => self.has_now,
            std::cmp::Ordering::Greater => true,
        }
    }
}

struct Run {
    id: u32,
    life: f32,
    lifetime: Lifetime,
    sim: Sim,
    prev_time: f32,
    last_frame: f32,
    elapsed: Option<f32>,
    dead: bool,
}

impl Run {
    /// The FixedUpdates run before a frame's Update: the Init frame's own never reach the half.
    fn present(&self, step: i64) -> bool {
        !self.dead && step > self.lifetime.born
    }
}
