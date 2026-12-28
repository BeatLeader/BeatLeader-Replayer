use super::{Plan, MAX_SEGMENTS, MAX_STEPS};
use crate::pack::{AnimatorCondition, AnimatorController, AnimatorTransition};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Playing {
    pub(super) state: usize,
    pub(super) nu: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Segment {
    pub(super) t0: f32,
    pub(super) cur: Playing,
    pub(super) from: Option<Playing>,
    pub(super) fade_start: f32,
    pub(super) fade_len: f32,
}

impl Plan {
    pub(super) fn nu_at(&self, layer: usize, p: Playing, t0: f32, t: f32) -> f64 {
        let (speed, track) = self.speeds[layer][p.state];
        let len = self.lengths[layer][p.state];
        let dt = match track {
            Some(k) => self.tracks[k].integral(t) - self.tracks[k].integral(t0),
            None => (t - t0) as f64,
        };
        p.nu + speed * dt / len
    }

    fn reach(&self, layer: usize, p: Playing, t0: f32, from: f32, target: f64) -> Option<f32> {
        let (speed, track) = self.speeds[layer][p.state];
        let len = self.lengths[layer][p.state];
        if speed == 0.0 {
            return None;
        }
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

    fn conditions_hold(&self, conds: &[AnimatorCondition], t: f32, pending: &[bool]) -> bool {
        conds.iter().all(|c| {
            let Some(k) = self.tracks.iter().position(|tr| tr.hash == c.param) else {
                return false;
            };
            let tr = &self.tracks[k];
            let v = if tr.kind == 9 {
                pending[k] as i32 as f32
            } else {
                tr.value(t)
            };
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

    fn exit_crossing(
        &self,
        layer: usize,
        tr: &AnimatorTransition,
        cur: Playing,
        t0: f32,
        after: f32,
        nu_after: f64,
    ) -> Option<(f32, f64)> {
        if !tr.has_exit_time || self.speeds[layer][cur.state].0 <= 0.0 {
            return None;
        }
        let e = tr.exit_time as f64;
        let target = if e < 1.0 {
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
        self.reach(layer, cur, t0, after, target)
            .filter(|&t| t >= after)
            .map(|t| (t, target))
    }

    pub(super) fn simulate(&self, ctrl: &AnimatorController, li: usize) -> Vec<Segment> {
        let layer = &ctrl.layers[li];
        let mut segs = Vec::new();
        if layer.states.is_empty() {
            return segs;
        }
        let start = layer.default_state.min(layer.states.len() - 1);
        let mut seg = Segment {
            t0: 0.0,
            cur: Playing {
                state: start,
                nu: 0.0,
            },
            from: None,
            fade_start: 0.0,
            fade_len: 0.0,
        };
        segs.push(seg);
        let mut pending = vec![false; self.tracks.len()];
        let mut events: Vec<(f32, usize, Option<bool>)> = Vec::new();
        for (k, tr) in self.tracks.iter().enumerate() {
            events.extend(tr.triggers.iter().map(|&(t, s)| (t, k, Some(s))));
            events.extend(tr.steps.iter().map(|&(t, _)| (t, k, None)));
        }
        events.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut ei = 0usize;
        let (mut t, mut nu_checked) = (0f32, 0f64);
        let mut quiet: Option<f64> = None;
        // conditions change only at events: transitions are checked at events, fade ends and
        // exit-time crossings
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
                for tr in layer
                    .any_state
                    .iter()
                    .chain(layer.states[seg.cur.state].transitions.iter())
                {
                    if let Some((x, _)) = self.exit_crossing(li, tr, seg.cur, seg.t0, t, nu_checked)
                    {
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
                let cur = Playing {
                    state: seg.cur.state,
                    nu: self.nu_at(li, seg.cur, seg.t0, t),
                };
                seg = Segment {
                    t0: t,
                    cur,
                    from: None,
                    fade_start: t,
                    fade_len: 0.0,
                };
                segs.push(seg);
                // exit points the destination passed during the fade are not checked
                nu_checked = cur.nu;
                changed = true;
            }
            if seg.from.is_none() {
                changed |= continue_checks(
                    self,
                    layer,
                    li,
                    &mut seg,
                    &mut segs,
                    &mut pending,
                    t,
                    &mut nu_checked,
                );
            }
            if changed || seg.from.is_some() {
                quiet = None;
            } else if nu_checked - *quiet.get_or_insert(nu_checked) >= 1.0 {
                nu_checked =
                    self.skip_loops(li, layer, seg, nu_checked, events.get(ei).map(|e| e.0));
            }
        }
        segs
    }

    /// Between events every looped exit point fails as it did a loop ago (a very short clip loops
    /// ~1e6 times a second): skip whole loops up to two before the next event or an exit point from
    /// 1 on.
    fn skip_loops(
        &self,
        li: usize,
        layer: &crate::pack::AnimatorLayer,
        seg: Segment,
        nu_checked: f64,
        next_event: Option<f32>,
    ) -> f64 {
        let mut limit = self.nu_at(
            li,
            seg.cur,
            seg.t0,
            next_event.map_or(self.horizon, |e| e.min(self.horizon)),
        );
        for tr in layer
            .any_state
            .iter()
            .chain(layer.states[seg.cur.state].transitions.iter())
        {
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
}

#[allow(clippy::too_many_arguments)]
fn continue_checks(
    plan: &Plan,
    layer: &crate::pack::AnimatorLayer,
    li: usize,
    seg: &mut Segment,
    segs: &mut Vec<Segment>,
    pending: &mut [bool],
    t: f32,
    nu_checked: &mut f64,
) -> bool {
    let mut switched = false;
    for _ in 0..8 {
        let nu_now = plan.nu_at(li, seg.cur, seg.t0, t);
        // an f32 crossing time can fall a hair short of its exit point
        let mut checked = nu_now;
        let mut fired: Option<&AnimatorTransition> = None;
        for (any, tr) in layer.any_state.iter().map(|x| (true, x)).chain(
            layer.states[seg.cur.state]
                .transitions
                .iter()
                .map(|x| (false, x)),
        ) {
            if tr.has_exit_time {
                // each crossing is checked once
                let Some((x, exit)) =
                    plan.exit_crossing(li, tr, seg.cur, seg.t0, seg.t0.min(t), *nu_checked)
                else {
                    continue;
                };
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
        let src = Playing {
            state: seg.cur.state,
            nu: nu_now,
        };
        let len = if tr.fixed_duration {
            tr.duration
        } else {
            let (speed, _) = plan.speeds[li][src.state];
            (tr.duration as f64 * plan.lengths[li][src.state] / speed.abs().max(1e-6)) as f32
        };
        let cur = Playing {
            state: dest,
            nu: tr.offset as f64,
        };
        *seg = if len > 0.0 {
            Segment {
                t0: t,
                cur,
                from: Some(src),
                fade_start: t,
                fade_len: len,
            }
        } else {
            Segment {
                t0: t,
                cur,
                from: None,
                fade_start: t,
                fade_len: 0.0,
            }
        };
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
