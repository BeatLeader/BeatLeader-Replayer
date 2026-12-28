use super::props::{PathProp, Prop};
use super::{
    points, transform, Easing, Heck, ParentAssign, PathState, PropEvent, PropState, TrackFrame,
    PLAYER_ROOT,
};
use super::{PValue, PointDef, ProviderFrame, ProviderInputs};
use crate::replay::ReplayTrack;
use glam::{Mat4, Vec3, Vec4};

impl Heck {
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
            && self.path_slots.is_empty()
            && self.parents.is_empty()
            && self.player.iter().all(Vec::is_empty)
            && self.fog.is_empty()
    }

    pub fn evaluate(
        &self,
        t: f32,
        replay: &ReplayTrack,
        inputs: &ProviderInputs,
        out: &mut TrackFrame,
    ) {
        out.time = t;
        out.props.resize(self.slots.len(), PropState::Unset);
        out.cache
            .resize(self.slots.len(), (u32::MAX, f32::INFINITY));
        out.frozen.resize(self.slots.len(), None);
        out.paths.resize(self.path_slots.len(), PathState::Unset);
        out.sampled = 0;
        if !self.providers.is_empty() {
            self.evaluate_providers(t, replay, inputs, &mut out.providers);
        }
        let forward = out.active_ready && t >= out.last_eval;
        if forward {
            while out.event_cursor < self.event_times.len()
                && self.event_times[out.event_cursor].0 <= t
            {
                let slot = self.event_times[out.event_cursor].1;
                if !out.in_active[slot as usize] {
                    out.in_active[slot as usize] = true;
                    out.active.push(slot);
                }
                out.event_cursor += 1;
            }
            let mut k = 0;
            while k < out.active.len() {
                let i = out.active[k] as usize;
                if self.update_slot(i, t, replay, inputs, out) {
                    k += 1;
                } else {
                    out.in_active[i] = false;
                    out.active.swap_remove(k);
                }
            }
        } else {
            out.in_active.clear();
            out.in_active.resize(self.slots.len(), false);
            out.active.clear();
            for i in 0..self.slots.len() {
                if self.update_slot(i, t, replay, inputs, out) {
                    out.in_active[i] = true;
                    out.active.push(i as u32);
                }
            }
            out.event_cursor = self.event_times.partition_point(|e| e.0 <= t);
            out.active_ready = true;
        }
        out.last_eval = t;
        for (i, p) in out.paths.iter_mut().enumerate() {
            *p = self.path_state(i, t);
        }
    }

    pub(crate) fn path_state(&self, i: usize, t: f32) -> PathState {
        let events = &self.path_slots[i].events;
        let idx = events.partition_point(|e| e.t <= t);
        if idx == 0 {
            return PathState::Unset;
        }
        let cur = &events[idx - 1];
        let Some(d) = cur.def else {
            return PathState::Null;
        };
        // AssignPathAnimationCoroutine: ease(elapsed / duration) in the window
        let progress = if cur.dur <= 0.0 {
            1.0
        } else {
            ((t as f64 - cur.t as f64) / cur.dur as f64) as f32
        };
        let prev = if idx >= 2 { events[idx - 2].def } else { None };
        if progress >= 1.0 || prev.is_none() {
            PathState::Def(d, None, 1.0)
        } else {
            PathState::Def(d, prev, cur.easing.apply(progress.min(1.0)))
        }
    }

    pub(crate) fn path_value(
        &self,
        state: PathState,
        time: f32,
        providers: &ProviderFrame,
    ) -> Option<PValue> {
        let PathState::Def(base, prev, k) = state else {
            return None;
        };
        let b = self.defs[base as usize].at(time, providers);
        Some(match prev {
            None => b,
            Some(p) => lerp_value(self.defs[p as usize].at(time, providers), b, k),
        })
    }

    pub(super) fn evaluate_providers(
        &self,
        t: f32,
        replay: &ReplayTrack,
        inputs: &ProviderInputs,
        out: &mut ProviderFrame,
    ) {
        let player = |at: f32| self.player_matrix_at(at).unwrap_or(Mat4::IDENTITY);
        let rig: Option<&dyn Fn(f32) -> Mat4> = if self.player[PLAYER_ROOT].is_empty() {
            None
        } else {
            Some(&player)
        };
        self.providers.evaluate(t, replay, inputs, rig, out);
    }

    pub(super) fn update_slot(
        &self,
        i: usize,
        t: f32,
        replay: &ReplayTrack,
        inputs: &ProviderInputs,
        out: &mut TrackFrame,
    ) -> bool {
        let s = &self.slots[i];
        let idx = s.events.partition_point(|e| e.t <= t);
        if idx == 0 {
            out.props[i] = PropState::Unset;
            out.cache[i] = (u32::MAX, f32::INFINITY);
            return false;
        }
        let ei = (idx - 1) as u32;
        let (ce, from) = out.cache[i];
        if ce == ei && t >= from {
            return false;
        }
        out.sampled += 1;
        let (state, settled) = self.sample_slot(
            i,
            ei as usize,
            t,
            replay,
            inputs,
            &out.providers,
            &mut out.frozen[i],
        );
        out.props[i] = state;
        let from = if settled {
            settled_from(&s.events[ei as usize])
        } else {
            f32::INFINITY
        };
        out.cache[i] = (ei, from);
        !(settled && t >= from)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn sample_slot(
        &self,
        i: usize,
        event_index: usize,
        t: f32,
        replay: &ReplayTrack,
        inputs: &ProviderInputs,
        providers: &ProviderFrame,
        frozen: &mut Option<(u32, PropState)>,
    ) -> (PropState, bool) {
        let s = &self.slots[i];
        let ev = &s.events[event_index];
        let Some(d) = ev.def else {
            return (PropState::Null, true);
        };
        let def = &self.defs[d as usize];
        let (k, ended) = event_progress(ev, t);
        if !def.dynamic {
            return (PropState::Value(def.at(k, providers)), ended);
        }
        if !ended {
            return (PropState::Value(def.at(k, providers)), false);
        }
        if let Some((fe, v)) = *frozen {
            if fe == event_index as u32 {
                return (v, true);
            }
        }
        let mut at_end = ProviderFrame::default();
        self.evaluate_providers(
            replay.delivery_time(settle_time(ev)),
            replay,
            inputs,
            &mut at_end,
        );
        let v = PropState::Value(def.at(k, &at_end));
        *frozen = Some((event_index as u32, v));
        (v, true)
    }

    #[inline]
    pub fn prop(&self, frame: &TrackFrame, track: u32, prop: Prop) -> PropState {
        let s = self.tracks[track as usize].slot_of[prop as usize];
        if s == u32::MAX {
            PropState::Unset
        } else {
            frame.props[s as usize]
        }
    }

    /// Track.GetProperty<T>: the value, None when unset or nulled.
    #[inline]
    pub fn value(&self, frame: &TrackFrame, track: u32, prop: Prop) -> Option<PValue> {
        match self.prop(frame, track, prop) {
            PropState::Value(v) => Some(v),
            _ => None,
        }
    }

    /// Get*PathProperty: the path at the consumer's time `time`; None when unset or nulled.
    pub fn path(
        &self,
        frame: &TrackFrame,
        track: u32,
        prop: PathProp,
        time: f32,
    ) -> Option<PValue> {
        let s = self.tracks[track as usize].path_of[prop as usize];
        if s == u32::MAX {
            return None;
        }
        self.path_value(frame.paths[s as usize], time, &frame.providers)
    }

    #[inline]
    pub fn has_path(&self, track: u32, prop: PathProp) -> bool {
        self.tracks[track as usize].path_of[prop as usize] != u32::MAX
    }

    #[inline]
    pub fn has_prop(&self, track: u32, prop: Prop) -> bool {
        self.tracks[track as usize].slot_of[prop as usize] != u32::MAX
    }

    pub fn value_at(
        &self,
        track: u32,
        prop: Prop,
        t: f32,
        providers: &ProviderFrame,
    ) -> Option<PValue> {
        let s = self.tracks[track as usize].slot_of[prop as usize];
        if s == u32::MAX {
            return None;
        }
        self.slot_value_at(s as usize, t, providers)
    }

    pub(crate) fn slot_value_at(
        &self,
        s: usize,
        t: f32,
        providers: &ProviderFrame,
    ) -> Option<PValue> {
        let events = &self.slots[s].events;
        let idx = events.partition_point(|e| e.t <= t);
        let ev = events.get(idx.checked_sub(1)?)?;
        let def = &self.defs[ev.def? as usize];
        let (k, _) = event_progress(ev, t);
        Some(def.at(k, providers))
    }

    /// Track.UpdatedThisFrame over time
    pub fn last_update_time(&self, track: u32, t: f32) -> f32 {
        let mut best = f32::NEG_INFINITY;
        for &s in self.tracks[track as usize].slot_of.iter() {
            if s == u32::MAX {
                continue;
            }
            let slot = &self.slots[s as usize];
            if slot.prop.is_component() {
                continue;
            }
            let idx = slot.events.partition_point(|e| e.t <= t);
            let Some(ev) = idx.checked_sub(1).map(|i| &slot.events[i]) else {
                continue;
            };
            let def = ev.def.map(|d| &self.defs[d as usize]);
            let animated = def.is_some_and(|d| ev.dur > 0.0 && (d.count() > 1 || d.dynamic));
            let end = if animated {
                ev.t + ev.dur * (ev.repeat + 1) as f32
            } else {
                ev.t
            };
            let u = match def {
                Some(d) if animated && !d.dynamic => last_change_time(ev, d, t),
                _ => t.min(end),
            };
            if u > best {
                best = u;
            }
        }
        best
    }

    /// Chroma AnimateComponent's last write to a component field by `t`
    pub fn component_write(
        &self,
        track: u32,
        prop: Prop,
        t: f32,
        providers: &ProviderFrame,
    ) -> Option<(f32, f32, f32)> {
        let s = self.tracks.get(track as usize)?.slot_of[prop as usize];
        if s == u32::MAX {
            return None;
        }
        let events = &self.slots[s as usize].events;
        let mut idx = events.partition_point(|e| e.t <= t);
        let mut stop = t;
        while idx > 0 {
            idx -= 1;
            let ev = &events[idx];
            if let Some(d) = ev.def {
                let end = if ev.dur <= 0.0 { ev.t } else { ev.t + ev.dur };
                let wt = stop.min(end);
                let (k, _) = event_progress(ev, wt);
                return Some((self.defs[d as usize].at(k, providers).f(), wt, ev.t));
            }
            stop = ev.t;
        }
        None
    }

    pub fn parent_at(&self, child: u32, t: f32) -> Option<&ParentAssign> {
        let list = self.parents.get(&child)?;
        let n = list.partition_point(|a| a.t <= t);
        n.checked_sub(1).map(|i| &list[i])
    }

    /// The AssignPlayerToTrack Root rig at `t` (the slow path, no providers).
    pub(crate) fn player_matrix_at(&self, t: f32) -> Option<Mat4> {
        let list = &self.player[PLAYER_ROOT];
        let n = list.partition_point(|a| a.0 <= t);
        let track = list.get(n.checked_sub(1)?)?.1;
        let pf = ProviderFrame::default();
        let get = |p: Prop| self.value_at(track, p, t, &pf);
        Some(transform::player_local(self.v2, &get, None))
    }
}

pub(super) fn settle_time(event: &PropEvent) -> f32 {
    if event.dur <= 0.0 || event.def.is_none() {
        event.t
    } else {
        (event.t as f64 + event.dur as f64 * (event.repeat + 1) as f64) as f32
    }
}

fn settled_from(event: &PropEvent) -> f32 {
    let t = settle_time(event);
    let end = event.t as f64 + event.dur as f64 * (event.repeat + 1) as f64;
    if event.dur > 0.0 && event.def.is_some() && (t as f64) < end {
        t.next_up()
    } else {
        t
    }
}

/// An AnimateTrack event's eased point time at `t`
pub(crate) fn event_progress(event: &PropEvent, t: f32) -> (f32, bool) {
    if event.dur <= 0.0 {
        return (1.0, true);
    }
    let elapsed = t as f64 - event.t as f64;
    let total = event.dur as f64 * (event.repeat + 1) as f64;
    if elapsed >= total {
        return (event.easing.apply(1.0), true);
    }
    let r = (elapsed / event.dur as f64).floor();
    let within = elapsed - r * event.dur as f64;
    let k = ((within / event.dur as f64) as f32).min(1.0);
    (event.easing.apply(k), false)
}

pub(super) fn last_change_time(event: &PropEvent, def: &PointDef, t: f32) -> f32 {
    let n = def.count();
    let dur = event.dur as f64;
    let total = dur * (event.repeat + 1) as f64;
    let t_end = (t as f64).min(event.t as f64 + total);
    let elapsed = t_end - event.t as f64;
    let done = elapsed >= total;
    let r = if done {
        event.repeat as f64
    } else {
        (elapsed / dur).floor()
    };
    let k = if done {
        1.0
    } else {
        ((elapsed - r * dur) / dur) as f32
    };
    let tau = event.easing.apply(k);
    let varies = |l: usize| {
        def.point_smooth(l + 1)
            || (def.point_easing(l + 1) != Easing::Step && !def.points_equal(l, l + 1))
    };
    let jumps = |l: usize| def.point_easing(l + 1) == Easing::Step && !def.points_equal(l, l + 1);
    let mut run_start = 0.0f32;
    if n > 1 && tau > def.point_time(0) {
        let l = if tau >= def.point_time(n - 1) {
            n - 1
        } else {
            def.search(tau)
        };
        if l < n - 1 && varies(l) {
            return t_end as f32;
        }
        let mut b = l;
        while b > 0 {
            if varies(b - 1) || jumps(b - 1) {
                run_start = def.point_time(b);
                break;
            }
            b -= 1;
        }
    }
    let rep_start = event.t as f64 + r * dur;
    if run_start <= 0.0 {
        return rep_start as f32;
    }
    let (mut lo, mut hi) = (0.0f32, k);
    for _ in 0..32 {
        let mid = (lo + hi) * 0.5;
        if event.easing.apply(mid) >= run_start {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    (rep_start + hi as f64 * dur) as f32
}

/// PointDefinitionInterpolation.InterpolatePoints
pub(crate) fn lerp_value(a: PValue, b: PValue, k: f32) -> PValue {
    use crate::unity_math::lerp_unclamped as l;
    match (a, b) {
        (PValue::F(x), PValue::F(y)) => PValue::F(l(x, y, k)),
        (PValue::V3(x), PValue::V3(y)) => {
            PValue::V3(Vec3::new(l(x.x, y.x, k), l(x.y, y.y, k), l(x.z, y.z, k)))
        }
        (PValue::V4(x), PValue::V4(y)) => PValue::V4(Vec4::new(
            l(x.x, y.x, k),
            l(x.y, y.y, k),
            l(x.z, y.z, k),
            l(x.w, y.w, k),
        )),
        (PValue::Q(x), PValue::Q(y)) => PValue::Q(points::slerp_unclamped(x, y, k)),
        (_, b) => b,
    }
}
