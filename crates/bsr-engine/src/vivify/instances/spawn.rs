//! Events reach InstantiatePrefab in BeatmapCallbacksUpdater.LateUpdate, after the frame's animation
//! and particle passes, so the sync controllers' first Update brings each Animator and ParticleSystem
//! to song - event time. A prefab spawned in the run's first frame runs that frame's Time.deltaTime
//! at its own speed first and stays that far ahead.

use std::sync::Arc;

use bsr_vivify::runtime::animator::Passes;

use super::*;

/// Song times of a run's frames and their Time.deltaTime (NaN where unrecorded); `repeats` are
/// the frames that held a song time (index in `times` of the frame they follow, Time.deltaTime).
#[derive(Clone, Debug, Default)]
pub struct SpawnFrames {
    pub times: Vec<f32>,
    pub delta_times: Vec<f32>,
    pub repeats: Vec<(usize, f32)>,
    /// Real seconds since the frame before, held frames and freezes included (NaN: unrecorded).
    pub unscaled: Vec<f32>,
    /// useUnscaledTime systems run on through a freeze: (its frame, real seconds to the shot).
    pub shot_hold: Option<(usize, f32)>,
}

/// TimeManager.maximumDeltaTime in BS 1.44.1 (not Unity's default 1/3).
const MAX_DELTA: f32 = 0.3;

impl SpawnFrames {
    /// Time.deltaTime summed from the first frame at or past `from` through `to`: a system the
    /// Animator switches on steps its activation frame too. Recorded steps count whole, a song step
    /// in their place under maximumDeltaTime.
    pub(in crate::vivify) fn run_time(&self, from: f64, to: f64) -> Option<f64> {
        self.run_weighted(from, to, &|_| 1.0)
    }

    pub(in crate::vivify) fn run_weighted(
        &self,
        from: f64,
        to: f64,
        weight: &dyn Fn(f64) -> f64,
    ) -> Option<f64> {
        let k = self.times.partition_point(|&x| (x as f64) < from);
        if k == 0 || k >= self.times.len() {
            return None;
        }
        let mut run = 0.0;
        let mut j = k;
        while j < self.times.len() && self.times[j] as f64 <= to + 1e-4 {
            let step = self.times[j] - self.times[j - 1];
            let dt = self
                .delta_times
                .get(j)
                .copied()
                .filter(usable)
                .unwrap_or(step.min(MAX_DELTA));
            run += dt as f64 * weight(self.times[j] as f64);
            j += 1;
        }
        run += self
            .repeats
            .iter()
            .filter(|r| r.0 >= k && r.0 + 1 < j)
            .map(|r| r.1 as f64 * weight(self.times[r.0] as f64))
            .sum::<f64>();
        (j > k).then_some(run)
    }

    /// AnimatorSyncController speed = Δsong/Δt: (clock, song - `key` - clock) at each frame's end.
    pub(in crate::vivify) fn lag_weighted(
        &self,
        from: f64,
        to: f64,
        key: f64,
        weight: &dyn Fn(f64) -> f64,
    ) -> Vec<(f64, f64)> {
        let k = self.times.partition_point(|&x| (x as f64) < from);
        let end = self.times.partition_point(|&x| (x as f64) <= to + 1e-4);
        if k == 0 || end <= k {
            return Vec::new();
        }
        let mut r = self.repeats.partition_point(|r| r.0 < k);
        let mut run = 0.0;
        let mut out = vec![(0.0, self.times[k - 1] as f64 - key)];
        for j in k..end {
            while r < self.repeats.len() && self.repeats[r].0 < j {
                let held = self.times[self.repeats[r].0] as f64;
                run += self.repeats[r].1 as f64 * weight(held);
                out.push((run, held - key - run));
                r += 1;
            }
            run += self.step_dt(j) as f64 * weight(self.times[j] as f64);
            out.push((run, self.times[j] as f64 - key - run));
        }
        out
    }

    pub(in crate::vivify) fn lag_spawned(
        &self,
        spawn: f64,
        to: f64,
        unscaled: bool,
        key: f64,
        weight: &dyn Fn(f64) -> f64,
    ) -> Vec<(f64, f64)> {
        let k = self.times.partition_point(|&x| (x as f64) < spawn) + 1;
        let Some(&first) = self.times.get(k - 1) else {
            return Vec::new();
        };
        let mut out = vec![(0.0, first as f64 - key)];
        let found = self.spawned_steps(spawn, to, unscaled, weight, &mut |j, _, run| {
            out.push((run, self.times[j] as f64 - key - run));
        });
        if found.is_none() {
            out.clear();
        }
        out
    }

    /// A spawned system's steps from the frame after delivery through `to`, each times `weight`.
    pub(in crate::vivify) fn run_spawned(
        &self,
        spawn: f64,
        to: f64,
        unscaled: bool,
        weight: &dyn Fn(f64) -> f64,
    ) -> Option<f64> {
        self.spawned_steps(spawn, to, unscaled, weight, &mut |_, _, _| {})
    }

    fn spawned_steps(
        &self,
        spawn: f64,
        to: f64,
        unscaled: bool,
        weight: &dyn Fn(f64) -> f64,
        each: &mut dyn FnMut(usize, f64, f64),
    ) -> Option<f64> {
        let k = self.times.partition_point(|&x| (x as f64) < spawn) + 1;
        let mut r = self.repeats.partition_point(|r| r.0 + 1 < k);
        let mut run = 0.0;
        let mut j = k;
        while j < self.times.len() && self.times[j] as f64 <= to + 1e-4 {
            let step = self.times[j] - self.times[j - 1];
            let own = self
                .delta_times
                .get(j)
                .copied()
                .filter(usable)
                .unwrap_or(step.min(MAX_DELTA));
            let mut held = 0.0;
            while r < self.repeats.len() && self.repeats[r].0 < j {
                if self.repeats[r].0 + 1 == j {
                    held += self.repeats[r].1;
                }
                r += 1;
            }
            let real = self.unscaled.get(j).copied().filter(|_| unscaled);
            let (own, held) = match real.filter(usable) {
                Some(real) => (own.min(real), real - own.min(real)),
                None => (own, held),
            };
            let before = run;
            run += own as f64 * weight(self.times[j] as f64)
                + held as f64 * weight(self.times[j - 1] as f64);
            each(j, before, run);
            j += 1;
        }
        if let Some((frame, hold)) = self.shot_hold.filter(|h| unscaled && j > k && h.0 + 1 == j) {
            let before = run;
            run += hold as f64 * weight(self.times[frame] as f64);
            each(frame, before, run);
        }
        (j > k).then_some(run)
    }

    /// Time.deltaTime summed back from the frame at `to` to each earlier frame end, newest first.
    pub(in crate::vivify) fn run_before(&self, to: f64) -> Vec<f64> {
        let end = self.times.partition_point(|&x| (x as f64) <= to + 1e-4);
        let mut out = Vec::with_capacity(end + self.repeats.len());
        let mut run = 0.0;
        for j in (1..end).rev() {
            out.push(run);
            let step = self.times[j] - self.times[j - 1];
            let dt = self
                .delta_times
                .get(j)
                .copied()
                .filter(usable)
                .unwrap_or(step.min(MAX_DELTA));
            run += dt as f64;
            for r in self.repeats.iter().filter(|r| r.0 + 1 == j) {
                out.push(run);
                run += r.1 as f64;
            }
        }
        if end > 0 {
            out.push(run);
        }
        out
    }

    /// The song time of the frame after the one whose LateUpdate delivers an event at `t`: the
    /// spawned Animator's first pass (AnimatorSyncController.Awake's Update(0) only evaluates time 0).
    pub(in crate::vivify) fn after_delivery(&self, t: f64) -> Option<f64> {
        let k = self.times.partition_point(|&x| (x as f64) < t);
        self.times.get(k + 1).map(|&x| x as f64)
    }

    fn step_dt(&self, j: usize) -> f32 {
        let step = self.times[j] - self.times[j - 1];
        self.delta_times
            .get(j)
            .copied()
            .filter(usable)
            .unwrap_or(step.min(MAX_DELTA))
    }
}

fn usable(d: &f32) -> bool {
    d.is_finite() && *d > 0.0
}

fn typical(recorded: &[f32]) -> Option<f32> {
    let mut d: Vec<f32> = recorded.iter().copied().filter(usable).collect();
    d.sort_by(f32::total_cmp);
    d.get(d.len() / 2).copied()
}

/// The lead of a prefab whose event is at `t`: 0 after the first frame, else that frame's
/// Time.deltaTime: recorded, else a typical recorded one, else its song step (`time_scale` song
/// seconds per second).
pub(in crate::vivify) fn spawn_delta(
    times: &[f32],
    recorded: &[f32],
    time_scale: f32,
    t: f32,
) -> Option<f32> {
    let first = *times.first()?;
    if first < t {
        return Some(0.0);
    }
    let step = if first > 0.0 {
        first
    } else {
        times.get(1).map_or(0.0, |n| n - first)
    };
    let dt = recorded
        .first()
        .copied()
        .filter(usable)
        .or_else(|| typical(recorded))
        .or_else(|| Some(step / time_scale).filter(usable))?;
    Some(dt.min(MAX_DELTA))
}

impl VivifyRenderer {
    pub fn set_shot_hold(&mut self, at: f64, seconds: f32) {
        if let Some(f) = self.spawn_frames.as_mut() {
            let k = f.times.partition_point(|&x| (x as f64) <= at + 1e-4);
            f.shot_hold = (k > 0 && seconds > 0.0).then_some((k - 1, seconds));
        }
    }

    /// The run's own frames (bsr-shot's game runs): else each spawn's lead comes from the replay's.
    pub fn set_spawn_frames(&mut self, frames: Option<SpawnFrames>) {
        self.spawn_frames = frames;
        let events = self.show.prefabs.len().min(self.instances.len());
        for inst in &mut self.instances[..events] {
            inst.lead = None;
        }
        self.update_spawn_leads(None);
        let mut leads: Vec<String> = self.instances[..events]
            .iter()
            .map(|i| i.lead.map_or("-".into(), |l| format!("{:.4}", l)))
            .collect();
        leads.dedup();
        self.log
            .push(format!("spawn leads (s): {}", leads.join(" ")));
    }

    pub(super) fn update_spawn_leads(&mut self, replay: Option<&bsr_game::replay::ReplayTrack>) {
        let events = self.show.prefabs.len().min(self.instances.len());
        let wanted = (0..events).any(|ei| self.needs_frames(ei));
        let frames: Option<Arc<[f32]>> = match (&self.spawn_frames, replay) {
            _ if !wanted => None,
            (Some(f), _) => Some(f.times.as_slice().into()),
            (None, Some(r)) if r.frames_complete() => {
                let times: Arc<[f32]> = r.times.as_slice().into();
                self.replay_frames = Some(times.clone());
                Some(times)
            }
            _ => None,
        };
        for ei in 0..events {
            if self.instances[ei].lead.is_none() {
                let start = self.instances[ei].start;
                let lead = match (&self.spawn_frames, replay) {
                    (Some(f), _) => spawn_delta(&f.times, &f.delta_times, 1.0, start),
                    (None, Some(r)) => spawn_delta(&r.times, &[], r.time_scale, start),
                    (None, None) => None,
                };
                let Some(lead) = lead else {
                    continue;
                };
                self.instances[ei].lead = Some(lead);
                self.plan_event(ei);
            }
            if let Some(f) = frames.as_ref().filter(|_| self.needs_frames(ei)) {
                self.frame_animators(ei, f);
                self.particle_gates(ei, self.event_horizon(ei));
            }
        }
    }

    fn needs_frames(&self, ei: usize) -> bool {
        let inst = &self.instances[ei];
        inst.lead.is_none() || inst.machines.iter().flatten().any(|p| !p.has_frames())
    }

    /// The Animators' passes in their own time: a first-frame prefab's from its spawn frame (the
    /// lead), a later one's from the frame after delivery.
    fn frame_animators(&mut self, ii: usize, times: &Arc<[f32]>) {
        let inst = &self.instances[ii];
        let Some(lead) = inst.lead.map(f64::from) else {
            return;
        };
        let start = inst.start as f64;
        let k = times.partition_point(|&x| (x as f64) < start);
        let first = if lead > 0.0 { k } else { k + 1 };
        let passes = Passes::new(times.clone(), first, lead - start);
        for m in self.instances[ii].machines.iter_mut().flatten() {
            let mut plan = (**m).clone();
            plan.set_frames(passes.clone());
            *m = Arc::new(plan);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::spawn_delta;

    #[test]
    fn first_frame_recorded_then_typical_then_song_step() {
        let times = [0.0, 0.0409, 0.0464, 2.0, 2.0167];
        let nan = f32::NAN;
        // the 512ea run recorded its song-0 frame
        assert_eq!(
            spawn_delta(&times, &[0.0085, nan, nan, 0.0167, 0.0167], 1.0, 0.0),
            Some(0.0085)
        );
        // terrain1's records start at 2 s: a typical frame
        assert_eq!(
            spawn_delta(&times, &[nan, nan, nan, 0.0167, 0.0167], 1.0, 0.0),
            Some(0.0167)
        );
        // a replay: its first frame's song time (in real seconds)
        let replay = [0.0244, 0.0475, 0.0689];
        assert_eq!(spawn_delta(&replay, &[], 1.0, 0.0), Some(0.0244));
        let d = spawn_delta(&replay, &[], 1.5, 0.0).unwrap();
        assert!((d - 0.0244 / 1.5).abs() < 1e-6, "{d}");
        // not streamed yet; a hitch is clamped to maximumDeltaTime
        assert_eq!(spawn_delta(&[], &[], 1.0, 0.0), None);
        assert_eq!(spawn_delta(&[0.0, 2.0], &[], 1.0, 0.0), Some(0.3));
    }

    #[test]
    fn later_spawns_start_on_the_song() {
        let nan = f32::NAN;
        let times = [0.0, 0.025, 51.512, 51.528, 51.562];
        let recorded = [0.0167, 0.0144, 0.017, 0.0333, 0.0167];
        assert_eq!(spawn_delta(&times, &recorded, 1.0, 51.527), Some(0.0));
        assert_eq!(spawn_delta(&times, &[nan; 5], 1.0, 0.03), Some(0.0));
        assert_eq!(spawn_delta(&times[..2], &[], 1.0, 60.0), Some(0.0));
    }

    #[test]
    fn run_time_steps_from_the_activation_frame() {
        let nan = f32::NAN;
        // 4968d's Particles 2 (on at 33.862 s): ParticleSystem.time 0.4033 at the 34.0 s freeze,
        // the 0.27 s frame after the 33.9 s freeze included
        let frames = super::SpawnFrames {
            times: vec![
                33.85155, 33.86822, 33.88488, 33.9, 33.92435, 33.94102, 33.9577, 33.97436,
                33.99103, 34.0,
            ],
            delta_times: vec![
                0.016667, 0.016667, 0.016667, 0.016668, 0.269972, 0.01667, nan, 0.016668, 0.016665,
                0.016669,
            ],
            repeats: Vec::new(),
            unscaled: Vec::new(),
            shot_hold: None,
        };
        let at_34 = frames.run_time(33.86207, 34.0).unwrap();
        assert!((at_34 - 0.4033).abs() < 1e-3, "{at_34}");
        let at_339 = frames.run_time(33.86207, 33.9).unwrap();
        assert!((at_339 - 0.05).abs() < 1e-4, "{at_339}");
        assert_eq!(frames.run_time(33.8, 34.0), None);
        assert_eq!(frames.run_time(34.1, 34.2), None);
    }

    #[test]
    fn held_frames_count_between_counted_frames() {
        let frames = super::SpawnFrames {
            times: vec![10.0, 10.0167, 10.0333, 10.3, 10.3167],
            delta_times: vec![0.0167, 0.0167, 0.0167, 0.25, 0.0167],
            repeats: vec![(2, 0.27)],
            unscaled: Vec::new(),
            shot_hold: None,
        };
        let across = frames.run_time(10.01, 10.3167).unwrap();
        assert!(
            (across - (0.0167 * 3.0 + 0.25 + 0.27)).abs() < 1e-5,
            "{across}"
        );
        let before = frames.run_time(10.01, 10.0333).unwrap();
        assert!((before - 0.0334).abs() < 1e-5, "{before}");
        let after = frames.run_time(10.31, 10.3167).unwrap();
        assert!((after - 0.0167).abs() < 1e-5, "{after}");
        let back = frames.run_before(10.3167);
        let want = [0.0, 0.0167, 0.2667, 0.5367, 0.5534, 0.5701];
        assert_eq!(back.len(), want.len(), "{back:?}");
        assert!(
            back.iter().zip(want).all(|(b, w)| (b - w).abs() < 1e-5),
            "{back:?}"
        );
        assert!((back[5] - across).abs() < 1e-6, "{back:?}");
        assert_eq!(frames.run_before(10.0333).len(), 3);
        assert!(frames.run_before(9.0).is_empty());
    }

    #[test]
    fn frames_step_at_their_own_speed() {
        let frames = super::SpawnFrames {
            times: vec![10.0, 10.0167, 10.0333, 10.3, 10.3167],
            delta_times: vec![0.0167, 0.0167, 0.0167, 0.25, 0.0167],
            repeats: vec![(2, 0.27)],
            unscaled: Vec::new(),
            shot_hold: None,
        };
        let speed = |t: f64| if t > 10.2 { 2.0 } else { 1.0 };
        let run = frames.run_weighted(10.01, 10.3167, &speed).unwrap();
        let want = 0.0167 * 2.0 + 0.27 + (0.25 + 0.0167) * 2.0;
        assert!((run - want).abs() < 1e-5, "{run}");
    }

    #[test]
    fn recorded_steps_count_whole() {
        let nan = f32::NAN;
        let recorded = super::SpawnFrames {
            times: vec![77.93856, 77.95522, 78.46023, 78.47183],
            delta_times: vec![0.01668, 0.016667, 0.5146, 0.012549],
            repeats: vec![(2, 0.4)],
            unscaled: Vec::new(),
            shot_hold: None,
        };
        let whole = recorded.run_time(77.95, 78.47183).unwrap();
        assert!(
            (whole - (0.016667 + 0.5146 + 0.4 + 0.012549)).abs() < 1e-5,
            "{whole}"
        );
        let back = recorded.run_before(78.47183);
        assert!((back[back.len() - 1] - whole).abs() < 1e-5, "{back:?}");
        let song = super::SpawnFrames {
            delta_times: vec![nan; 4],
            repeats: Vec::new(),
            ..recorded
        };
        let clamped = song.run_time(78.0, 78.47183).unwrap();
        assert!(
            (clamped - (0.3 + (78.47183f32 - 78.46023f32) as f64)).abs() < 1e-5,
            "{clamped}"
        );
    }

    #[test]
    fn spawned_systems_step_from_the_frame_after_delivery() {
        let nan = f32::NAN;
        let frames = super::SpawnFrames {
            times: vec![0.0, 0.0334, 0.0501, 0.0617, 1.0, 1.0167],
            delta_times: vec![0.0167, 0.039, 0.0167, 0.0167, 0.0167, 0.0167],
            repeats: vec![(2, 0.0167), (2, 0.0167), (2, 0.0167)],
            unscaled: vec![nan, 0.039, 0.0167, 0.0667, nan, 5.9],
            shot_hold: None,
        };
        let speed = |t: f64| if t < 0.9 { 100.0 } else { 0.5 };
        let close = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() < 1e-4);
        let scaled = frames.run_spawned(0.0, 0.0617, false, &speed);
        assert!(close(scaled, 3.9 + 1.67 + 1.67 + 5.01), "{scaled:?}");
        let real = frames.run_spawned(0.0, 0.0617, true, &speed);
        assert!(close(real, 3.9 + 1.67 + 1.67 + 5.0), "{real:?}");
        // the freeze's hold counts unscaled, at the held frame's speed
        let real = frames.run_spawned(0.0, 1.0167, true, &speed);
        assert!(close(real, 12.24 + 0.00835 + 2.95), "{real:?}");
        let scaled = frames.run_spawned(0.0, 1.0167, false, &speed);
        assert!(close(scaled, 12.25 + 0.0167), "{scaled:?}");
        let later = frames.run_spawned(0.04, 0.0617, false, &speed);
        assert!(close(later, 1.67 + 5.01), "{later:?}");
        assert_eq!(frames.run_spawned(0.0, 0.02, false, &speed), None);
        // a shot held 0.5 unscaled seconds after its frame runs an unscaled system on
        let held = super::SpawnFrames {
            shot_hold: Some((5, 0.5)),
            ..frames
        };
        let real = held.run_spawned(0.0, 1.0167, true, &speed);
        assert!(close(real, 12.24 + 0.00835 + 2.95 + 0.25), "{real:?}");
        let scaled = held.run_spawned(0.0, 1.0167, false, &speed);
        assert!(close(scaled, 12.25 + 0.0167), "{scaled:?}");
        let early = held.run_spawned(0.0, 0.0617, true, &speed);
        assert!(close(early, 3.9 + 1.67 + 1.67 + 5.0), "{early:?}");
    }

    #[test]
    fn frames_lay_the_animator_onto_the_clock() {
        // a 0.8 s song step whose Time.deltaTime maximumDeltaTime held to 0.3, a held frame
        let frames = super::SpawnFrames {
            times: vec![10.0, 10.0167, 10.0333, 10.8333, 10.85],
            delta_times: vec![0.0167, 0.0167, 0.0166, 0.3, 0.0167],
            repeats: vec![(1, 0.0167)],
            unscaled: Vec::new(),
            shot_hold: None,
        };
        let close = |got: &[(f64, f64)], want: &[(f64, f64)]| {
            got.len() == want.len()
                && got
                    .iter()
                    .zip(want)
                    .all(|(g, w)| (g.0 - w.0).abs() < 1e-5 && (g.1 - w.1).abs() < 1e-5)
        };
        let lag = frames.lag_weighted(10.01, 10.85, 10.0, &|_| 1.0);
        let want = [
            (0.0, 0.0),
            (0.0167, 0.0),
            (0.0334, -0.0167),
            (0.05, -0.0167),
            (0.35, 0.4833),
            (0.3667, 0.4833),
        ];
        assert!(close(&lag, &want), "{lag:?}");
        let run = frames.run_time(10.01, 10.85).unwrap();
        assert!((run - lag[5].0).abs() < 1e-6, "{run}");
        assert!(frames.lag_weighted(10.9, 11.0, 10.0, &|_| 1.0).is_empty());
        let spawned = frames.lag_spawned(10.0, 10.85, false, 10.0, &|_| 2.0);
        let want = [
            (0.0, 0.0),
            (0.0334, -0.0167),
            (0.1, -0.0667),
            (0.7, 0.1333),
            (0.7334, 0.1166),
        ];
        assert!(close(&spawned, &want), "{spawned:?}");
        assert!(frames
            .lag_spawned(10.84, 10.845, false, 10.0, &|_| 1.0)
            .is_empty());
    }

    #[test]
    fn spawn_frame_activations_start_a_frame_later() {
        // an event at 71.25 delivered at 71.29619: the Animator's first pass at 71.31287
        let frames = super::SpawnFrames {
            times: vec![71.16261, 71.29619, 71.31287, 71.32953],
            delta_times: vec![0.01668, 0.13359, 0.01667, 0.01667],
            repeats: Vec::new(),
            unscaled: Vec::new(),
            shot_hold: None,
        };
        assert_eq!(frames.after_delivery(71.25), Some(71.31287f32 as f64));
        assert_eq!(frames.after_delivery(71.32), None);
    }
}
