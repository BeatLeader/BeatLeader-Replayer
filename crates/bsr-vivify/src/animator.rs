//! An Animator's state machine on the song clock, seek-pure. Vivify song-synchronizes a prefab's Animators from its
//! spawn and SetAnimatorProperty writes their parameters; Mecanim's rules as modelled:
//! - a state's normalized time advances by `dt * speed * (speed parameter) / clip length` (no clip: 1 s);
//! - transitions are checked Any State first, then the current state's; one fires when its conditions hold and, with
//!   an exit time, when the normalized time reaches it (below 1: every loop; from 1 on: once); it resets its triggers;
//! - a transition cross-fades over its duration (seconds, or a fraction of the source's length) and nothing
//!   interrupts it (interruption source None).
//!
//! [`Plan::new`] simulates the whole history once, event by event, into segments; [`Plan::motions`] looks one up.

use crate::pack::{ClipT, CondT, ControllerT, StateT, TransitionT};

/// What SetAnimatorProperty writes into one parameter, in the Animator's time (seconds since its start).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParamInput {
    /// Animator.StringToHash: the CRC-32 of the name
    pub hash: u32,
    /// (time, value), each held until the next (an animated write arrives as per-frame samples)
    pub writes: Vec<(f32, f32)>,
    /// (time, set / reset)
    pub triggers: Vec<(f32, bool)>,
}

/// One parameter's value over time: a step function from its default.
#[derive(Debug, Clone)]
struct Track {
    hash: u32,
    kind: u8,
    default: f32,
    steps: Vec<(f32, f32)>,
    /// the value's integral from 0 to each step's time
    cum: Vec<f64>,
    triggers: Vec<(f32, bool)>,
}

impl Track {
    fn index(&self, t: f32) -> Option<usize> {
        self.steps.partition_point(|s| s.0 <= t).checked_sub(1)
    }

    fn value(&self, t: f32) -> f32 {
        self.index(t).map_or(self.default, |i| self.steps[i].1)
    }

    /// The value's integral over [0, t].
    fn integral(&self, t: f32) -> f64 {
        match self.index(t) {
            None => self.default as f64 * t as f64,
            Some(i) => self.cum[i] + self.steps[i].1 as f64 * (t - self.steps[i].0) as f64,
        }
    }

    /// The earliest time >= `from` where the integral reaches `target` from below (`rising`) or above; None if never.
    fn reach(&self, from: f32, target: f64, rising: bool) -> Option<f32> {
        let mut at = from;
        let mut acc = self.integral(from);
        let mut i = self.index(from);
        loop {
            let v = i.map_or(self.default, |k| self.steps[k].1) as f64;
            let end = match i {
                None => self.steps.first().map(|s| s.0),
                Some(k) => self.steps.get(k + 1).map(|s| s.0),
            };
            let need = target - acc;
            let span = end.map_or(f64::INFINITY, |e| (e - at) as f64);
            if (rising && v > 0.0 && need <= v * span) || (!rising && v < 0.0 && need >= v * span) {
                return Some(at + (need / v) as f32);
            }
            let e = end?;
            acc += v * (e - at) as f64;
            at = e;
            i = Some(i.map_or(0, |k| k + 1));
        }
    }
}

/// A state's playback inside a segment: its normalized time at the segment's start.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Playing {
    state: usize,
    nu: f64,
}

/// From `t0` on: the current state, and while a transition runs its source (fading out) and the fade.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Seg {
    t0: f32,
    cur: Playing,
    from: Option<Playing>,
    fade_start: f32,
    fade_len: f32,
}

/// One state's share of a layer's pose (a layer's weights sum to 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub layer: usize,
    pub state: usize,
    pub normalized: f64,
    pub weight: f32,
}

/// An Animator's history: per layer its segments.
#[derive(Debug, Clone)]
pub struct Plan {
    layers: Vec<Vec<Seg>>,
    tracks: Vec<Track>,
    /// per layer, per state: the clip's length (no clip: 1 s)
    lengths: Vec<Vec<f64>>,
    /// per layer, per state: the speed and its parameter's track
    speeds: Vec<Vec<(f64, Option<usize>)>>,
    /// transitions are planned up to this time; later times play the last segment on
    pub horizon: f32,
}

/// The longest history planned (seconds; longer than any map).
pub const MAX_HORIZON: f32 = 1200.0;
/// Segments per layer at most (an exit-time loop of a very short clip); past it the last segment plays on.
pub const MAX_SEGMENTS: usize = 200_000;
/// Planning steps per layer at most, likewise: a transition firing on every loop of a zero-length clip can stall the
/// f32 time.
const MAX_STEPS: usize = 1_000_000;

/// The clip time a state shows at normalized time `nu`: looped clips wrap over [start, stop], others hold the ends.
pub fn clip_time_at(clip: &ClipT, state: &StateT, nu: f64) -> f32 {
    let len = (clip.stop - clip.start).max(1e-6) as f64;
    let x = (nu + state.cycle_offset as f64) * len;
    if state.looped || clip.looped {
        clip.start + x.rem_euclid(len) as f32
    } else {
        clip.start + x.clamp(0.0, len) as f32
    }
}

impl Plan {
    /// Plans `ctrl` over [0, horizon] (writes to parameters it lacks are ignored, as SetFloat on an unknown name is).
    pub fn new(ctrl: &ControllerT, clips: &[ClipT], inputs: &[ParamInput], horizon: f32) -> Plan {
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
                    // SetInteger truncates (`(int)value`)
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
                Track { hash: p.hash, kind: p.kind, default: p.default, steps, cum, triggers }
            })
            .collect();
        let track_of = |h: u32| tracks.iter().position(|t| t.hash == h);
        let lengths: Vec<Vec<f64>> = ctrl.layers.iter().map(|l| l.states.iter().map(|s| s.clip.and_then(|c| clips.get(c)).map_or(1.0, |c| (c.stop - c.start).max(1e-6) as f64)).collect()).collect();
        let speeds: Vec<Vec<(f64, Option<usize>)>> = ctrl.layers.iter().map(|l| l.states.iter().map(|s| (s.speed as f64, s.speed_param.and_then(track_of))).collect()).collect();
        let mut plan = Plan { layers: Vec::new(), tracks, lengths, speeds, horizon };
        for li in 0..ctrl.layers.len() {
            let segs = plan.simulate(ctrl, li);
            plan.layers.push(segs);
        }
        plan
    }

    /// A state's normalized time at `t`, playing from `p` at `t0`.
    fn nu_at(&self, layer: usize, p: Playing, t0: f32, t: f32) -> f64 {
        let (speed, track) = self.speeds[layer][p.state];
        let len = self.lengths[layer][p.state];
        let dt = match track {
            Some(k) => self.tracks[k].integral(t) - self.tracks[k].integral(t0),
            None => (t - t0) as f64,
        };
        p.nu + speed * dt / len
    }

    /// When state `p` (playing from `t0`) reaches normalized time `target` at or after `from`; None if never.
    fn reach(&self, layer: usize, p: Playing, t0: f32, from: f32, target: f64) -> Option<f32> {
        let (speed, track) = self.speeds[layer][p.state];
        let len = self.lengths[layer][p.state];
        if speed == 0.0 {
            return None;
        }
        // integral(t) = integral(t0) + (target - nu0) * len / speed
        let need = (target - p.nu) * len / speed;
        match track {
            None => {
                let t = t0 as f64 + need;
                (t >= from as f64 && need >= 0.0).then_some(t as f32)
            }
            Some(k) => {
                let tr = &self.tracks[k];
                let goal = tr.integral(t0) + need;
                tr.reach(from, goal, need >= 0.0)
            }
        }
    }

    /// Whether the conditions hold at `t` with the triggers pending.
    fn conditions_hold(&self, conds: &[CondT], t: f32, pending: &[bool]) -> bool {
        conds.iter().all(|c| {
            let Some(k) = self.tracks.iter().position(|tr| tr.hash == c.param) else { return false };
            let tr = &self.tracks[k];
            let v = if tr.kind == 9 { pending[k] as i32 as f32 } else { tr.value(t) };
            match c.mode {
                1 => v != 0.0,
                2 => v == 0.0,
                3 => v > c.threshold,
                4 => v < c.threshold,
                6 => v == c.threshold,
                7 => v != c.threshold,
                _ => false,
            }
        })
    }

    /// The first time at or after `after` that the current state `cur` (playing from `t0`) crosses `tr`'s exit point
    /// past normalized time `nu_after` (the last check), and that exit point.
    fn exit_crossing(&self, layer: usize, tr: &TransitionT, cur: Playing, t0: f32, after: f32, nu_after: f64) -> Option<(f32, f64)> {
        if !tr.has_exit_time || self.speeds[layer][cur.state].0 <= 0.0 {
            return None;
        }
        let e = tr.exit_time as f64;
        let target = if e < 1.0 {
            // the next k + e above the last check
            let mut k = ((nu_after - e).floor() + 1.0).max(0.0);
            if k + e <= nu_after {
                k += 1.0;
            }
            k + e
        } else if nu_after < e {
            e
        } else {
            return None;
        };
        self.reach(layer, cur, t0, after, target).filter(|&t| t >= after).map(|t| (t, target))
    }

    fn simulate(&self, ctrl: &ControllerT, li: usize) -> Vec<Seg> {
        let layer = &ctrl.layers[li];
        let mut segs = Vec::new();
        if layer.states.is_empty() {
            return segs;
        }
        let start = layer.default_state.min(layer.states.len() - 1);
        let mut seg = Seg { t0: 0.0, cur: Playing { state: start, nu: 0.0 }, from: None, fade_start: 0.0, fade_len: 0.0 };
        segs.push(seg);
        let mut pending = vec![false; self.tracks.len()];
        // (time, track, Some(set) for a trigger / None for a value write)
        let mut events: Vec<(f32, usize, Option<bool>)> = Vec::new();
        for (k, tr) in self.tracks.iter().enumerate() {
            events.extend(tr.triggers.iter().map(|&(t, s)| (t, k, Some(s))));
            events.extend(tr.steps.iter().map(|&(t, _)| (t, k, None)));
        }
        events.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut ei = 0usize;
        let (mut t, mut nu_checked) = (0f32, 0f64);
        // nu_checked when the current run of checks without an event, fade end or switch began
        let mut quiet: Option<f64> = None;
        // conditions change only at events: transitions are checked at events, fade ends and exit-time crossings
        for _ in 0..MAX_STEPS {
            if segs.len() >= MAX_SEGMENTS {
                break;
            }
            let mut next = f32::INFINITY;
            if let Some(e) = events.get(ei) {
                next = next.min(e.0.max(t));
            }
            if seg.from.is_some() {
                next = next.min(seg.fade_start + seg.fade_len);
            } else {
                for tr in layer.any_state.iter().chain(layer.states[seg.cur.state].transitions.iter()) {
                    if let Some((x, _)) = self.exit_crossing(li, tr, seg.cur, seg.t0, t, nu_checked) {
                        next = next.min(x);
                    }
                }
            }
            if !next.is_finite() || next > self.horizon {
                break;
            }
            t = next;
            let mut changed = false;
            while let Some(&(et, k, kind)) = events.get(ei) {
                if et > t {
                    break;
                }
                if let Some(set) = kind {
                    pending[k] = set;
                }
                ei += 1;
                changed = true;
            }
            if seg.from.is_some() && t >= seg.fade_start + seg.fade_len {
                let cur = Playing { state: seg.cur.state, nu: self.nu_at(li, seg.cur, seg.t0, t) };
                seg = Seg { t0: t, cur, from: None, fade_start: t, fade_len: 0.0 };
                segs.push(seg);
                // exit points the destination passed during the fade are not checked
                nu_checked = cur.nu;
                changed = true;
            }
            if seg.from.is_none() {
                changed |= continue_checks(self, layer, li, &mut seg, &mut segs, &mut pending, t, &mut nu_checked);
            }
            if changed || seg.from.is_some() {
                quiet = None;
            } else if nu_checked - *quiet.get_or_insert(nu_checked) >= 1.0 {
                nu_checked = self.skip_loops(li, layer, seg, nu_checked, events.get(ei).map(|e| e.0));
            }
        }
        segs
    }

    /// Between events every looped exit point fails as it did a loop ago (a very short clip loops ~1e6 times a
    /// second): the whole loops up to two before the next event, or before an exit point from 1 on still ahead.
    fn skip_loops(&self, li: usize, layer: &crate::pack::LayerT, seg: Seg, nu_checked: f64, next_event: Option<f32>) -> f64 {
        let mut limit = self.nu_at(li, seg.cur, seg.t0, next_event.map_or(self.horizon, |e| e.min(self.horizon)));
        for tr in layer.any_state.iter().chain(layer.states[seg.cur.state].transitions.iter()) {
            let e = tr.exit_time as f64;
            if tr.has_exit_time && e >= 1.0 && e > nu_checked {
                limit = limit.min(e);
            }
        }
        let loops = (limit - 2.0 - nu_checked).floor();
        if loops >= 1.0 {
            nu_checked + loops
        } else {
            nu_checked
        }
    }

    /// The layers' motions at `t` (seconds since the Animator's start): the current state, plus the fading source while
    /// a transition runs.
    pub fn motions(&self, t: f32, out: &mut Vec<Motion>) {
        out.clear();
        let t = t.max(0.0);
        for (li, segs) in self.layers.iter().enumerate() {
            let k = segs.partition_point(|s| s.t0 <= t);
            let Some(seg) = k.checked_sub(1).and_then(|k| segs.get(k)) else { continue };
            let cur = self.nu_at(li, seg.cur, seg.t0, t);
            match seg.from {
                Some(from) if seg.fade_len > 0.0 => {
                    let w = ((t - seg.fade_start) / seg.fade_len).clamp(0.0, 1.0);
                    out.push(Motion { layer: li, state: from.state, normalized: self.nu_at(li, from, seg.t0, t), weight: 1.0 - w });
                    out.push(Motion { layer: li, state: seg.cur.state, normalized: cur, weight: w });
                }
                _ => out.push(Motion { layer: li, state: seg.cur.state, normalized: cur, weight: 1.0 }),
            }
        }
    }

    pub fn segments(&self) -> usize {
        self.layers.iter().map(|l| l.len()).sum()
    }

    /// The value the Animator writes into one property at each time `i / rate` (i = 0..=n): the motions' states
    /// weighted, each giving its clip's curve value (`keys` by clip index) or else `base` (Write Defaults).
    pub fn sample_property(&self, ctrl: &ControllerT, clips: &[ClipT], keys: &std::collections::HashMap<usize, Vec<f32>>, base: f64, rate: f32, n: usize) -> Vec<f64> {
        let mut motions = Vec::new();
        (0..=n)
            .map(|s| {
                self.motions(s as f32 / rate, &mut motions);
                let mut v = 0.0;
                for m in &motions {
                    let Some(st) = ctrl.layers.get(m.layer).and_then(|l| l.states.get(m.state)) else { continue };
                    let own = st.clip.and_then(|ci| Some(crate::pack::eval_curve(keys.get(&ci)?, clip_time_at(&clips[ci], st, m.normalized)) as f64));
                    v += m.weight as f64 * own.unwrap_or(base);
                }
                v
            })
            .collect()
    }
}

/// The transition checks at `t` while no fade runs: the first that fires starts a fade, or switches at once with a zero
/// duration and the checks repeat (a bounded chain at one instant). Whether one fired.
#[allow(clippy::too_many_arguments)]
fn continue_checks(plan: &Plan, layer: &crate::pack::LayerT, li: usize, seg: &mut Seg, segs: &mut Vec<Seg>, pending: &mut [bool], t: f32, nu_checked: &mut f64) -> bool {
    let mut switched = false;
    for _ in 0..8 {
        let nu_now = plan.nu_at(li, seg.cur, seg.t0, t);
        // past every exit point checked now (an f32 crossing time can fall a hair short of its exit point)
        let mut checked = nu_now;
        let mut fired: Option<&TransitionT> = None;
        for (any, tr) in layer.any_state.iter().map(|x| (true, x)).chain(layer.states[seg.cur.state].transitions.iter().map(|x| (false, x))) {
            if tr.has_exit_time {
                // its exit point crossed since the last check: each crossing is checked once
                let Some((x, exit)) = plan.exit_crossing(li, tr, seg.cur, seg.t0, seg.t0.min(t), *nu_checked) else { continue };
                if x > t + 1e-5 {
                    continue;
                }
                checked = checked.max(exit);
            } else if tr.conditions.is_empty() {
                // Unity ignores a transition with neither an exit time nor conditions
                continue;
            }
            if any && !tr.can_self && tr.dest == seg.cur.state {
                continue;
            }
            if plan.conditions_hold(&tr.conditions, t, pending) {
                fired = Some(tr);
                break;
            }
        }
        *nu_checked = checked;
        let Some(tr) = fired else { return switched };
        switched = true;
        for c in &tr.conditions {
            if let Some(k) = plan.tracks.iter().position(|x| x.hash == c.param) {
                if plan.tracks[k].kind == 9 {
                    pending[k] = false;
                }
            }
        }
        let dest = tr.dest.min(layer.states.len() - 1);
        let src = Playing { state: seg.cur.state, nu: nu_now };
        let len = if tr.fixed_duration {
            tr.duration
        } else {
            let (speed, _) = plan.speeds[li][src.state];
            (tr.duration as f64 * plan.lengths[li][src.state] / speed.abs().max(1e-6)) as f32
        };
        let cur = Playing { state: dest, nu: tr.offset as f64 };
        *seg = if len > 0.0 { Seg { t0: t, cur, from: Some(src), fade_start: t, fade_len: len } } else { Seg { t0: t, cur, from: None, fade_start: t, fade_len: 0.0 } };
        if segs.last().is_some_and(|s| s.t0 == t) {
            *segs.last_mut().unwrap() = *seg;
        } else {
            segs.push(*seg);
        }
        *nu_checked = cur.nu;
        if len > 0.0 {
            break;
        }
    }
    switched
}

/// SetAnimatorProperty's writes of one parameter: `eval(k)` (the eased point definition, k in [0, 1]) once per `dt`
/// over the duration, as the coroutine's frames, then its end point (with duration 0 only that). Times clamp to 0.
pub fn sample_write(out: &mut Vec<(f32, f32)>, time: f32, duration: f32, dt: f32, eval: &dyn Fn(f32) -> f32) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{LayerT, ParamT};

    fn clip(len: f32, looped: bool) -> ClipT {
        ClipT { name: String::new(), start: 0.0, stop: len, looped, curves: Vec::new(), pptr: Vec::new() }
    }

    fn state(clip: usize, transitions: Vec<TransitionT>, speed_param: Option<u32>) -> StateT {
        StateT { name: String::new(), clip: Some(clip), speed: 1.0, cycle_offset: 0.0, looped: false, transitions, speed_param }
    }

    fn tr(dest: usize, duration: f32, exit: Option<f32>, conditions: Vec<CondT>) -> TransitionT {
        TransitionT { dest, duration, offset: 0.0, exit_time: exit.unwrap_or(0.75), has_exit_time: exit.is_some(), fixed_duration: true, interruption: 0, can_self: true, conditions }
    }

    #[test]
    fn trigger_any_state_cross_fade() {
        // Any State --tower (trigger)--> state 2 over 0.25 s; the base state loops
        let tower = crate::crc32(b"tower");
        let ctrl = ControllerT {
            name: "city".into(),
            layers: vec![LayerT { default_state: 0, states: vec![state(0, vec![], None), state(0, vec![], None), state(1, vec![], None)], weight: 1.0, any_state: vec![tr(2, 0.25, None, vec![CondT { mode: 1, param: tower, threshold: 0.0 }])] }],
            params: vec![ParamT { hash: tower, name: "tower".into(), kind: 9, default: 0.0 }],
        };
        let clips = vec![clip(12.05, true), clip(1.5, false)];
        let inputs = vec![ParamInput { hash: tower, writes: vec![], triggers: vec![(28.8, true)] }];
        let plan = Plan::new(&ctrl, &clips, &inputs, 32.0);
        let mut m = Vec::new();
        plan.motions(10.0, &mut m);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].state, 0);
        assert!((m[0].normalized - 10.0 / 12.05).abs() < 1e-6);
        plan.motions(28.8 + 0.125, &mut m);
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].state, m[1].state), (0, 2));
        assert!((m[1].weight - 0.5).abs() < 1e-4, "{m:?}");
        assert!((m[1].normalized - 0.125 / 1.5).abs() < 1e-5);
        plan.motions(30.0, &mut m);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].state, 2);
        assert!((m[0].normalized - 1.2 / 1.5).abs() < 1e-4);
        // the trigger was consumed: no second transition
        plan.motions(31.9, &mut m);
        assert!((m[0].normalized - 3.1 / 1.5).abs() < 1e-4);
    }

    /// A property one state's clip animates (20) and the other's does not (Write Defaults: the base, 1), through a
    /// 0.5 s cross-fade at 1 s.
    #[test]
    fn sample_property_mixes_the_fade() {
        let go = crate::crc32(b"go");
        let ctrl = ControllerT {
            name: "speed".into(),
            layers: vec![LayerT { default_state: 0, states: vec![state(0, vec![], None), state(1, vec![], None)], weight: 1.0, any_state: vec![tr(1, 0.5, None, vec![CondT { mode: 1, param: go, threshold: 0.0 }])] }],
            params: vec![ParamT { hash: go, name: "go".into(), kind: 9, default: 0.0 }],
        };
        let clips = vec![clip(4.0, true), clip(4.0, true)];
        let plan = Plan::new(&ctrl, &clips, &[ParamInput { hash: go, writes: vec![], triggers: vec![(1.0, true)] }], 3.0);
        let keys: std::collections::HashMap<usize, Vec<f32>> = [(0usize, vec![0.0, 0.0, 0.0, 0.0, 20.0])].into_iter().collect();
        let v = plan.sample_property(&ctrl, &clips, &keys, 1.0, 4.0, 12);
        assert_eq!(v.len(), 13);
        assert!((v[2] - 20.0).abs() < 1e-6 && (v[4] - 20.0).abs() < 1e-6, "{v:?}");
        assert!((v[5] - 10.5).abs() < 1e-4, "{v:?}");
        assert!((v[8] - 1.0).abs() < 1e-6, "{v:?}");
    }

    #[test]
    fn speed_parameter_integrates() {
        // speed = ssforce, 0 by default, ramped to 1.8 at 10 s over 2 s
        let ss = crate::crc32(b"ssforce");
        let ctrl = ControllerT {
            name: "sc".into(),
            layers: vec![LayerT { default_state: 0, states: vec![state(0, vec![], Some(ss))], weight: 1.0, any_state: vec![] }],
            params: vec![ParamT { hash: ss, name: "ssforce".into(), kind: 1, default: 0.0 }],
        };
        let mut writes = Vec::new();
        sample_write(&mut writes, 10.0, 2.0, 0.01, &|k| 1.8 * k);
        let plan = Plan::new(&ctrl, &[clip(1.0, true)], &[ParamInput { hash: ss, writes, triggers: vec![] }], 100.0);
        let mut m = Vec::new();
        plan.motions(9.0, &mut m);
        assert_eq!(m[0].normalized, 0.0);
        plan.motions(14.0, &mut m);
        // the ramp's integral (~1.8, step sampled) + 2 s at 1.8
        assert!((m[0].normalized - (1.8 + 3.6)).abs() < 0.02, "{}", m[0].normalized);
    }

    #[test]
    fn exit_time_loops() {
        // exit time 0.75 -> Exit -> the same (default) state, 0.25 s fades; a 2 s clip
        let ctrl = ControllerT { name: "tut".into(), layers: vec![LayerT { default_state: 0, states: vec![state(0, vec![tr(0, 0.25, Some(0.75), vec![])], None)], weight: 1.0, any_state: vec![] }], params: vec![] };
        let plan = Plan::new(&ctrl, &[clip(2.0, true)], &[], 20.0);
        let mut m = Vec::new();
        plan.motions(1.4, &mut m);
        assert_eq!(m.len(), 1);
        plan.motions(1.6, &mut m);
        assert_eq!(m.len(), 2);
        assert!((m[0].normalized - 0.8).abs() < 1e-5 && (m[1].normalized - 0.05).abs() < 1e-5, "{m:?}");
        assert!((m[1].weight - 0.4).abs() < 1e-4);
        // every 1.5 s a new cycle: at 1.5 + 1.5 the next fade starts
        plan.motions(3.1, &mut m);
        assert_eq!(m.len(), 2, "{m:?}");
        assert!((m[1].normalized - 0.05).abs() < 1e-4, "{m:?}");
        assert_eq!(plan.segments(), 2 * 13 + 1);
    }

    #[test]
    fn failed_exit_checks_wait_for_the_next_loop() {
        // a self transition at an exit time on a 2 s looped clip, conditioned on a bool that starts false; the crossing
        // times (0.6 s + 2k s at 0.3) round to f32 a hair short of the exit point
        let flag = crate::crc32(b"flag");
        let plan_of = |exit: f32, writes: Vec<(f32, f32)>| {
            let transition = tr(0, 0.25, Some(exit), vec![CondT { mode: 1, param: flag, threshold: 0.0 }]);
            let ctrl = ControllerT { name: "loop".into(), layers: vec![LayerT { default_state: 0, states: vec![state(0, vec![transition], None)], weight: 1.0, any_state: vec![] }], params: vec![ParamT { hash: flag, name: "flag".into(), kind: 4, default: 0.0 }] };
            let inputs = vec![ParamInput { hash: flag, writes, triggers: vec![] }];
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || tx.send(Plan::new(&ctrl, &[clip(2.0, true)], &inputs, 20.0)));
            rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap_or_else(|_| panic!("Plan::new does not finish (exit time {exit})"))
        };
        let mut m = Vec::new();
        for exit in [0.1, 0.3, 0.5, 0.7] {
            let plan = plan_of(exit, vec![]);
            assert_eq!(plan.segments(), 1, "exit time {exit}");
            plan.motions(19.0, &mut m);
            assert!(m.len() == 1 && (m[0].normalized - 9.5).abs() < 1e-5, "{m:?}");
        }
        // set at 5 s, between crossings at 4.6 s and 6.6 s: the transition fires at the next one
        let plan = plan_of(0.3, vec![(5.0, 1.0)]);
        plan.motions(6.59, &mut m);
        assert_eq!(m.len(), 1, "{m:?}");
        plan.motions(6.7, &mut m);
        assert!(m.len() == 2 && (m[1].normalized - 0.05).abs() < 1e-4, "{m:?}");
    }

    #[test]
    fn zero_length_clip_waits_for_its_trigger() {
        // a zero-length clip loops every 1e-6 s; its exit-time self transition waits for a trigger at 90 s
        let go = crate::crc32(b"go");
        let transition = tr(0, 0.0, Some(0.3), vec![CondT { mode: 1, param: go, threshold: 0.0 }]);
        let ctrl = ControllerT { name: "pose".into(), layers: vec![LayerT { default_state: 0, states: vec![state(0, vec![transition], None)], weight: 1.0, any_state: vec![] }], params: vec![ParamT { hash: go, name: "go".into(), kind: 9, default: 0.0 }] };
        let inputs = vec![ParamInput { hash: go, writes: vec![], triggers: vec![(90.0, true)] }];
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(Plan::new(&ctrl, &[clip(0.0, true)], &inputs, 100.0)));
        let plan = rx.recv_timeout(std::time::Duration::from_secs(10)).expect("Plan::new does not finish");
        // fired once, at the first crossing from 90 s on
        assert_eq!(plan.segments(), 2);
        assert!((plan.layers[0][1].t0 - 90.0).abs() < 1e-5, "{:?}", plan.layers[0][1]);
    }

    #[test]
    fn zero_length_clip_instant_loop_ends() {
        // an unconditional instant self transition fires on every 1e-6 s loop, and the f32 time stops advancing
        let ctrl = ControllerT { name: "flicker".into(), layers: vec![LayerT { default_state: 0, states: vec![state(0, vec![tr(0, 0.0, Some(0.9), vec![])], None)], weight: 1.0, any_state: vec![] }], params: vec![] };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(Plan::new(&ctrl, &[clip(0.0, true)], &[], 30.0)));
        rx.recv_timeout(std::time::Duration::from_secs(10)).expect("Plan::new does not finish");
    }

    #[test]
    fn instant_self_transition() {
        // a state -> itself at exit 0.9917, duration 0 (a non-looped 37.5 s clip restarting)
        let ctrl = ControllerT { name: "podium".into(), layers: vec![LayerT { default_state: 0, states: vec![state(0, vec![tr(0, 0.0, Some(0.9916667), vec![])], None)], weight: 1.0, any_state: vec![] }], params: vec![] };
        let plan = Plan::new(&ctrl, &[clip(37.5, false)], &[], 100.0);
        let mut m = Vec::new();
        let period = 0.9916667 * 37.5;
        plan.motions(period + 1.0, &mut m);
        assert_eq!(m.len(), 1);
        assert!((m[0].normalized - 1.0 / 37.5).abs() < 1e-4, "{m:?}");
        plan.motions(2.0 * period + 2.0, &mut m);
        assert!((m[0].normalized - 2.0 / 37.5).abs() < 1e-3, "{m:?}");
    }
}
