mod frame_clock;
mod simulate;
#[cfg(test)]
mod tests;
mod track;

use crate::pack::{AnimatorController, AnimatorState, Clip};
use frame_clock::FrameClock;
pub use frame_clock::Passes;
use simulate::Segment;
use track::Track;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParamInput {
    /// Animator.StringToHash: the CRC-32 of the name
    pub hash: u32,
    /// (time, value), each held until the next
    pub writes: Vec<(f32, f32)>,
    pub triggers: Vec<(f32, bool)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub layer: usize,
    pub state: usize,
    pub normalized: f64,
    pub weight: f32,
}

/// Mecanim as modelled: normalized time advances by `dt * speed * (speed parameter) / clip length`;
/// transitions are checked Any State first, then the current state's; one fires when its conditions
/// hold and, with an exit time, when the normalized time reaches it (below 1: every loop; from 1
/// on: once), resetting its triggers; a cross-fade runs its whole duration (interruption source
/// None). Planned once, looked up per frame.
#[derive(Debug, Clone)]
pub struct Plan {
    layers: Vec<Vec<Segment>>,
    tracks: Vec<Track>,
    /// no clip: 1 s
    lengths: Vec<Vec<f64>>,
    speeds: Vec<Vec<(f64, Option<usize>)>>,
    /// transitions are planned up to this time; later times play the last segment on
    pub horizon: f32,
    clock: Option<FrameClock>,
}

/// longer than any map
pub const MAX_HORIZON: f32 = 1200.0;

/// an exit-time loop of a very short clip; past it the last segment plays on
pub const MAX_SEGMENTS: usize = 200_000;

/// a transition firing on every loop of a zero-length clip can stall the f32 time
const MAX_STEPS: usize = 1_000_000;

pub fn clip_time_at_normalized(clip: &Clip, state: &AnimatorState, nu: f64) -> f32 {
    let len = (clip.stop - clip.start).max(1e-6) as f64;
    let x = (nu + state.cycle_offset as f64) * len;
    if state.looped || clip.looped {
        clip.start + x.rem_euclid(len) as f32
    } else {
        clip.start + x.clamp(0.0, len) as f32
    }
}

impl Plan {
    /// Writes to parameters it lacks are ignored, as SetFloat on an unknown name is.
    pub fn new(
        ctrl: &AnimatorController,
        clips: &[Clip],
        inputs: &[ParamInput],
        horizon: f32,
    ) -> Plan {
        let horizon = horizon.clamp(0.0, MAX_HORIZON);
        let tracks: Vec<Track> = ctrl
            .params
            .iter()
            .map(|p| {
                let mut steps: Vec<(f32, f32)> = Vec::new();
                let mut triggers = Vec::new();
                for i in inputs.iter().filter(|i| i.hash == p.hash) {
                    steps.extend(i.writes.iter().copied());
                    triggers.extend(i.triggers.iter().copied());
                }
                steps.sort_by(|a, b| a.0.total_cmp(&b.0));
                triggers.sort_by(|a, b| a.0.total_cmp(&b.0));
                if p.kind == 3 {
                    // SetInteger truncates
                    for s in steps.iter_mut() {
                        s.1 = s.1.trunc();
                    }
                }
                let mut cum = Vec::with_capacity(steps.len());
                let (mut acc, mut at, mut v) = (0f64, 0f32, p.default);
                for s in &steps {
                    acc += v as f64 * (s.0 - at) as f64;
                    cum.push(acc);
                    at = s.0;
                    v = s.1;
                }
                Track {
                    hash: p.hash,
                    kind: p.kind,
                    default: p.default,
                    steps,
                    cum,
                    triggers,
                }
            })
            .collect();
        let track_of = |h: u32| tracks.iter().position(|t| t.hash == h);
        let lengths: Vec<Vec<f64>> = ctrl
            .layers
            .iter()
            .map(|l| {
                l.states
                    .iter()
                    .map(|s| {
                        s.clip
                            .and_then(|c| clips.get(c))
                            .map_or(1.0, |c| (c.stop - c.start).max(1e-6) as f64)
                    })
                    .collect()
            })
            .collect();
        let speeds: Vec<Vec<(f64, Option<usize>)>> = ctrl
            .layers
            .iter()
            .map(|l| {
                l.states
                    .iter()
                    .map(|s| (s.speed as f64, s.speed_param.and_then(track_of)))
                    .collect()
            })
            .collect();
        let mut plan = Plan {
            layers: Vec::new(),
            tracks,
            lengths,
            speeds,
            horizon,
            clock: None,
        };
        for li in 0..ctrl.layers.len() {
            let segs = plan.simulate(ctrl, li);
            plan.layers.push(segs);
        }
        plan
    }

    pub fn motions(&self, t: f32, out: &mut Vec<Motion>) {
        out.clear();
        let t = t.max(0.0);
        for (li, segs) in self.layers.iter().enumerate() {
            let k = segs.partition_point(|s| s.t0 <= t);
            let Some(seg) = k.checked_sub(1).and_then(|k| segs.get(k)) else {
                continue;
            };
            let k = k - 1;
            let cur = self.nu_framed(li, k, 0, seg.cur, t);
            match seg.from {
                Some(from) if seg.fade_len > 0.0 => {
                    let w = ((t - seg.fade_start) / seg.fade_len).clamp(0.0, 1.0);
                    out.push(Motion {
                        layer: li,
                        state: from.state,
                        normalized: self.nu_framed(li, k, 1, from, t),
                        weight: 1.0 - w,
                    });
                    out.push(Motion {
                        layer: li,
                        state: seg.cur.state,
                        normalized: cur,
                        weight: w,
                    });
                }
                _ => out.push(Motion {
                    layer: li,
                    state: seg.cur.state,
                    normalized: cur,
                    weight: 1.0,
                }),
            }
        }
    }

    pub fn segments(&self) -> usize {
        self.layers.iter().map(|l| l.len()).sum()
    }

    pub fn sample_property(
        &self,
        ctrl: &AnimatorController,
        clips: &[Clip],
        keys: &std::collections::HashMap<usize, Vec<f32>>,
        base: f64,
        rate: f32,
        n: usize,
    ) -> Vec<f64> {
        let times: Vec<f32> = (0..=n).map(|s| s as f32 / rate).collect();
        self.sample_property_at(ctrl, clips, keys, base, &times)
    }

    /// Write Defaults: a state whose clip lacks the curve writes `base`.
    pub fn sample_property_at(
        &self,
        ctrl: &AnimatorController,
        clips: &[Clip],
        keys: &std::collections::HashMap<usize, Vec<f32>>,
        base: f64,
        times: &[f32],
    ) -> Vec<f64> {
        let mut motions = Vec::new();
        times
            .iter()
            .map(|&t| {
                self.motions(t, &mut motions);
                let mut v = 0.0;
                for m in &motions {
                    let Some(st) = ctrl.layers.get(m.layer).and_then(|l| l.states.get(m.state))
                    else {
                        continue;
                    };
                    let own = st.clip.and_then(|ci| {
                        Some(crate::runtime::clip::eval_curve(
                            keys.get(&ci)?,
                            clip_time_at_normalized(&clips[ci], st, m.normalized),
                        ) as f64)
                    });
                    v += m.weight as f64 * own.unwrap_or(base);
                }
                v
            })
            .collect()
    }
}

/// SetAnimatorProperty's coroutine: `eval(k)` once per `dt` over the duration, then its end point.
pub fn sample_write(
    out: &mut Vec<(f32, f32)>,
    time: f32,
    duration: f32,
    dt: f32,
    eval: &dyn Fn(f32) -> f32,
) {
    if duration <= 0.0 {
        out.push((time.max(0.0), eval(1.0)));
        return;
    }
    let n = ((duration / dt).ceil() as usize).max(1);
    for i in 0..n {
        let x = i as f32 * dt;
        out.push(((time + x).max(0.0), eval((x / duration).min(1.0))));
    }
    out.push(((time + duration).max(0.0), eval(1.0)));
}
