use super::events::{
    AnimatorKind, AnimatorWrites, BlitEvent, BlitOrder, CameraProps, PrefabSlot, PropEvent,
    PropKind, PropSet, PropSource, ScreenTextureEvent, Target, TrailProps,
};
use super::{PropValue, VivifyShow, Writers};
use crate::heck::providers::{ProviderFrame, ProviderInputs};
use crate::replay::ReplayTrack;
use glam::Mat4;

pub(super) fn write_time(e: &PropEvent, p: &PropSet) -> f32 {
    if matches!(p.source, PropSource::Def(_)) && e.duration > 0.0 {
        e.time + e.duration
    } else {
        e.time
    }
}

impl VivifyShow {
    /// The CreateScreenTexture textures live at `t`.
    pub fn screen_textures_at(&self, t: f32) -> impl Iterator<Item = &ScreenTextureEvent> + '_ {
        self.screen_textures
            .iter()
            .filter(move |s| s.time <= t && s.destroyed.is_none_or(|d| t < d))
    }

    /// Camera `id`'s properties at `t`: its own (a CreateCamera's)
    pub fn camera_props_at(&self, id: &str, t: f32, own: Option<&CameraProps>) -> CameraProps {
        let mut out = own.cloned().unwrap_or_default();
        for e in self
            .camera_props
            .iter()
            .filter(|e| e.id == id && e.time <= t)
        {
            let p = &e.props;
            if p.depth_texture_mode.is_some() {
                out.depth_texture_mode = p.depth_texture_mode;
            }
            if p.clear_flags.is_some() {
                out.clear_flags = p.clear_flags;
            }
            if p.background_color.is_some() {
                out.background_color = p.background_color;
            }
            if p.culling.is_some() {
                out.culling = p.culling.clone();
            }
            if p.bloom_pre_pass.is_some() {
                out.bloom_pre_pass = p.bloom_pre_pass;
            }
            if p.main_effect.is_some() {
                out.main_effect = p.main_effect;
            }
        }
        out
    }
}

impl VivifyShow {
    pub fn pools(&self, slot: PrefabSlot, track: &str, t: f32) -> Option<Vec<Option<String>>> {
        let mut set: Option<Vec<Option<String>>> = slot.is_list().then(|| vec![None]);
        for e in self
            .assigns
            .iter()
            .filter(|e| e.slot == slot && e.time <= t)
        {
            if !slot.is_list() && !e.tracks.iter().any(|x| x == track) {
                continue;
            }
            let s = set.get_or_insert_with(|| vec![None]);
            if e.single {
                s.clear();
            }
            if !s.contains(&e.asset) {
                s.push(e.asset.clone());
            }
        }
        set
    }

    /// The TrailProperties of the trail list's newest assignment of `asset` at `t`.
    pub fn trail_props(&self, slot: PrefabSlot, asset: &str, t: f32) -> Option<&TrailProps> {
        self.assigns
            .iter()
            .rev()
            .filter(|e| e.slot == slot && e.time <= t && e.asset.as_deref() == Some(asset))
            .find_map(|e| e.trail.as_ref())
    }
}

impl VivifyShow {
    pub fn animator_writes(&self, instance: usize, dt: f32) -> Vec<AnimatorWrites> {
        let Some(p) = self.prefabs.get(instance) else {
            return Vec::new();
        };
        let Some(id) = p.id.as_deref() else {
            return Vec::new();
        };
        let end = p.destroyed.unwrap_or(f32::INFINITY);
        let mut out: Vec<AnimatorWrites> = Vec::new();
        for e in self
            .animator_events
            .iter()
            .filter(|e| e.id == id && e.time >= p.time && e.time < end)
        {
            for prop in &e.props {
                let i = match out.iter().position(|w| w.name == prop.name) {
                    Some(i) => i,
                    None => {
                        out.push(AnimatorWrites {
                            name: prop.name.clone(),
                            kind: Some(prop.kind),
                            ..Default::default()
                        });
                        out.len() - 1
                    }
                };
                let w = &mut out[i];
                let at = |k: f32| match self.source_at(&prop.source, k, &ProviderFrame::default()) {
                    PropValue::V(v) => v[0],
                    PropValue::Texture(_) => 0.0,
                };
                match (prop.kind, &prop.source) {
                    (AnimatorKind::Trigger, s) => {
                        let set = match s {
                            PropSource::Const(c) => c[0] != 0.0,
                            _ => true,
                        };
                        w.triggers.push((e.time, set));
                    }
                    (kind, PropSource::Def(_)) => {
                        let ease = e.easing;
                        let map = |x: f32| {
                            if kind == AnimatorKind::Bool {
                                (x >= 1.0) as i32 as f32
                            } else {
                                x
                            }
                        };
                        if e.duration <= 0.0 {
                            w.writes.push((e.time, map(at(1.0))));
                        } else {
                            let n = ((e.duration / dt).ceil() as usize).max(1);
                            for k in 0..n {
                                let x = k as f32 * dt;
                                w.writes.push((
                                    e.time + x,
                                    map(at(ease.apply((x / e.duration).min(1.0)))),
                                ));
                            }
                            w.writes
                                .push((e.time + e.duration, map(at(ease.apply(1.0)))));
                        }
                    }
                    (_, PropSource::Const(c)) => w.writes.push((e.time, c[0])),
                    _ => {}
                }
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.prefabs.is_empty()
            && self.props.is_empty()
            && self.blits.is_empty()
            && self.assigns.is_empty()
    }

    /// The prefab instances active at `t` (indices into `prefabs`).
    pub fn active_prefabs(&self, t: f32) -> impl Iterator<Item = usize> + '_ {
        self.prefabs
            .iter()
            .enumerate()
            .filter(move |(_, p)| p.time <= t && p.destroyed.is_none_or(|d| t < d))
            .map(|(i, _)| i)
    }

    pub fn touched(&self) -> Vec<(Target, String, PropKind)> {
        let mut v: Vec<(Target, String, PropKind)> = self
            .props
            .iter()
            .flat_map(|e| {
                e.props
                    .iter()
                    .map(move |p| (e.target.clone(), p.id.clone(), p.kind))
            })
            .collect();
        v.sort();
        v.dedup();
        v
    }

    pub fn set_providers(
        &mut self,
        t: f32,
        replay: &ReplayTrack,
        inputs: &ProviderInputs,
        rig: Option<&dyn Fn(f32) -> Mat4>,
    ) {
        let keys = &self.heck.providers;
        if keys.is_empty() {
            return;
        }
        let sp = &mut self.providers;
        if sp.colors != inputs.colors {
            sp.frozen.clear();
            sp.colors = inputs.colors;
        }
        // a pcref capture's freeze needs nothing more
        keys.evaluate(t, replay, inputs, rig, &mut sp.now);
        for &i in &sp.events {
            if sp.frozen.contains_key(&i) {
                continue;
            }
            let e = &self.props[i];
            let at = if e.duration > 0.0 {
                if t - e.time < e.duration {
                    continue;
                }
                replay
                    .frame_before(e.time + e.duration)
                    .max(replay.delivery_time(e.time))
            } else {
                if e.time > t {
                    continue;
                }
                replay.delivery_time(e.time)
            };
            let mut pf = ProviderFrame::default();
            keys.evaluate(at, replay, inputs, rig, &mut pf);
            sp.frozen.insert(i, pf);
        }
    }

    /// [`VivifyShow::set_providers`] with the level's replay, inputs and Heck's player rig.
    pub fn set_level_providers(&mut self, t: f32, level: &crate::level::Level) {
        if self.heck.providers.is_empty() {
            return;
        }
        let heck = level.heck.as_deref();
        let player = |at: f32| {
            heck.and_then(|h| h.player_matrix_at(at))
                .unwrap_or(Mat4::IDENTITY)
        };
        let rig: Option<&dyn Fn(f32) -> Mat4> = match heck {
            Some(h) if !h.player[crate::heck::PLAYER_ROOT].is_empty() => Some(&player),
            _ => None,
        };
        self.set_providers(t, &level.replay, &level.provider_inputs, rig);
    }

    pub(super) fn source_at(&self, s: &PropSource, k: f32, providers: &ProviderFrame) -> PropValue {
        match s {
            PropSource::Const(c) => PropValue::V(*c),
            PropSource::Texture(t) => PropValue::Texture(t.clone()),
            PropSource::Def(i) => {
                let pv = self.heck.defs[*i as usize].at(k, providers);
                PropValue::V(match pv {
                    crate::heck::points::PValue::F(x) => [x, 0.0, 0.0, 0.0],
                    crate::heck::points::PValue::V4(v) => v.to_array(),
                    crate::heck::points::PValue::V3(v) => [v.x, v.y, v.z, 0.0],
                    crate::heck::points::PValue::Q(q) => q.to_array(),
                })
            }
        }
    }

    pub fn value(&self, target: &Target, id: &str, t: f32) -> Option<PropValue> {
        self.value_over(self.props.iter().enumerate(), target, id, t)
    }

    pub fn writers(&self, target: &Target, id: &str) -> Writers {
        let events: Vec<usize> = self
            .props
            .iter()
            .enumerate()
            .filter(|(_, e)| e.target == *target && e.props.iter().any(|p| p.id == id))
            .map(|(i, _)| i)
            .collect();
        self.writers_of(events)
    }

    pub fn writer_index(&self) -> std::collections::HashMap<(Target, String), Vec<usize>> {
        let mut ix: std::collections::HashMap<(Target, String), Vec<usize>> =
            std::collections::HashMap::new();
        for (i, e) in self.props.iter().enumerate() {
            for p in &e.props {
                let v = ix.entry((e.target.clone(), p.id.clone())).or_default();
                if v.last() != Some(&i) {
                    v.push(i);
                }
            }
        }
        ix
    }

    pub fn writers_of(&self, mut events: Vec<usize>) -> Writers {
        events.sort_by(|&a, &b| {
            self.props[a]
                .time
                .total_cmp(&self.props[b].time)
                .then(self.props[a].ord.cmp(&self.props[b].ord))
        });
        let starts = events.iter().map(|&i| self.props[i].time).collect();
        let max_duration = events
            .iter()
            .map(|&i| self.props[i].duration.max(0.0))
            .fold(0.0, f32::max);
        Writers {
            events,
            starts,
            max_duration,
        }
    }

    pub fn value_in(&self, w: &Writers, target: &Target, id: &str, t: f32) -> Option<PropValue> {
        let cut = w.starts.partition_point(|&s| s <= t);
        let mut running: Option<(&PropEvent, &PropSet)> = None;
        let mut last: Option<(&PropEvent, &PropSet)> = None;
        let mut last_i = 0;
        for &i in w.events[..cut].iter().rev() {
            let e = &self.props[i];
            let bound = e.time + w.max_duration;
            if bound <= t && last.is_some_and(|(l, lp)| bound < write_time(l, lp)) {
                break;
            }
            if e.target != *target {
                continue;
            }
            let Some(p) = e.props.iter().rev().find(|p| p.id == id) else {
                continue;
            };
            let animated = matches!(p.source, PropSource::Def(_)) && e.duration > 0.0;
            if animated && t - e.time < e.duration {
                if running.is_none_or(|(r, _)| (e.time, e.ord) >= (r.time, r.ord)) {
                    running = Some((e, p));
                }
                continue;
            }
            if last.is_none_or(|(l, lp)| (write_time(e, p), e.ord) >= (write_time(l, lp), l.ord)) {
                last = Some((e, p));
                last_i = i;
            }
        }
        self.value_of(running, last.map(|l| (last_i, l)), t)
    }

    pub(super) fn value_over<'a>(
        &'a self,
        events: impl Iterator<Item = (usize, &'a PropEvent)>,
        target: &Target,
        id: &str,
        t: f32,
    ) -> Option<PropValue> {
        let mut running: Option<(&PropEvent, &PropSet)> = None;
        let mut last: Option<(&PropEvent, &PropSet)> = None;
        let mut last_i = 0;
        for (i, e) in events {
            if e.time > t || e.target != *target {
                continue;
            }
            let Some(p) = e.props.iter().rev().find(|p| p.id == id) else {
                continue;
            };
            let animated = matches!(p.source, PropSource::Def(_)) && e.duration > 0.0;
            if animated && t - e.time < e.duration {
                if running.is_none_or(|(r, _)| (e.time, e.ord) >= (r.time, r.ord)) {
                    running = Some((e, p));
                }
                continue;
            }
            if last.is_none_or(|(l, lp)| (write_time(e, p), e.ord) >= (write_time(l, lp), l.ord)) {
                last = Some((e, p));
                last_i = i;
            }
        }
        self.value_of(running, last.map(|l| (last_i, l)), t)
    }

    pub(super) fn value_of(
        &self,
        running: Option<(&PropEvent, &PropSet)>,
        last: Option<(usize, (&PropEvent, &PropSet))>,
        t: f32,
    ) -> Option<PropValue> {
        if let Some((e, p)) = running {
            let k = e.easing.apply(((t - e.time) / e.duration).min(1.0));
            return Some(self.source_at(&p.source, k, &self.providers.now));
        }
        let (i, (e, p)) = last?;
        let k = if e.duration > 0.0 {
            e.easing.apply(1.0)
        } else {
            1.0
        };
        let pf = self.providers.frozen.get(&i).unwrap_or(&self.providers.now);
        Some(self.source_at(&p.source, k, pf))
    }

    pub fn active_blits(&self, t: f32, dt: f32, order: BlitOrder) -> Vec<&BlitEvent> {
        let mut v: Vec<&BlitEvent> = self
            .blits
            .iter()
            .filter(|b| {
                b.order == order
                    && b.time <= t
                    && if b.duration > 0.0 {
                        t - b.time < b.duration
                    } else {
                        t - b.time < dt.max(1e-4)
                    }
            })
            .collect();
        v.sort_by(|a, b| {
            b.priority.cmp(&a.priority).then(
                (a.time, a.ord)
                    .partial_cmp(&(b.time, b.ord))
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
        });
        v
    }
}
