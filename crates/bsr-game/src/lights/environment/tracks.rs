use super::super::Trs;
use super::plan::{Resolved, TrackGroup};
use crate::heck::transform::{transform_controller_local_with, NOTE_LINES_DISTANCE};
use crate::heck::{Heck, PValue, Prop, StartTransform, TrackFrame};
use std::collections::HashMap;

/// Per-frame track-driven transforms of environment objects (Heck TransformController).
#[derive(Clone, Debug, Default)]
pub struct EnvTracks {
    pub v2: bool,
    pub entries: Vec<(usize, Vec<String>, Trs, Option<glam::Mat4>)>,
    pub chains: Vec<Vec<(Option<usize>, Trs)>>,
    /// Per entry: whether the light show writes its (translation, rotation, scale) every frame.
    pub drive: Vec<[bool; 3]>,
    pub(crate) rings: Vec<Option<RingLink>>,
    pub geometry: Vec<(usize, Vec<String>, Trs)>,
    /// Cinema's screens on tracks: (copy index, track names, start pose)
    pub cinema: Vec<(usize, Vec<String>, Trs)>,
    pub(super) resolved: std::cell::OnceCell<Resolved>,
    /// ParentObject adoption state reused while it holds: per track group
    pub(super) adopt_cache: std::cell::RefCell<(Vec<Option<GroupAdopt>>, Vec<Option<Adopt>>)>,
}

/// A track-driven ring clone root and the TrackLaneRingOffset offsets DelayedStart left
#[derive(Clone, Copy, Debug)]
pub(crate) struct RingLink {
    pub system: usize,
    pub ring: usize,
    pub offset: super::super::rings::RingOffset,
}

impl EnvTracks {
    /// The track-driven local transforms at `tf` (TransformController.UpdatePos); `ring_raw`
    pub fn write(
        &self,
        heck: &Heck,
        tf: &TrackFrame,
        transforms: &mut [Trs],
        geometry: &mut [Trs],
        cinema: &mut [(Trs, bool)],
        ring_raw: &[Vec<(f32, f32)>],
    ) {
        let resolved = self.resolved.get_or_init(|| {
            let ids = |names: &[String]| {
                names
                    .iter()
                    .filter_map(|n| heck.track_ids.get(n).copied())
                    .collect::<Vec<u32>>()
            };
            let entries: Vec<(Vec<u32>, Option<crate::heck::transform::ParentInverse>)> = self
                .entries
                .iter()
                .map(|(_, names, _, parent)| {
                    (
                        ids(names),
                        parent.map(crate::heck::transform::ParentInverse::of),
                    )
                })
                .collect();
            let geometry: Vec<Vec<u32>> = self
                .geometry
                .iter()
                .map(|(_, names, _)| ids(names))
                .collect();
            let cinema: Vec<Vec<u32>> =
                self.cinema.iter().map(|(_, names, _)| ids(names)).collect();
            let mut groups: Vec<TrackGroup> = Vec::new();
            let mut index: HashMap<Vec<u32>, u32> = HashMap::new();
            let group = entries
                .iter()
                .map(|e| &e.0)
                .chain(geometry.iter())
                .chain(cinema.iter())
                .map(|ids| {
                    if !ids.iter().any(|t| heck.parents.contains_key(t)) {
                        return u32::MAX;
                    }
                    *index.entry(ids.clone()).or_insert_with(|| {
                        let mut assign_times: Vec<f32> = ids
                            .iter()
                            .filter_map(|t| heck.parents.get(t))
                            .flatten()
                            .map(|a| a.t)
                            .collect();
                        assign_times.sort_by(f32::total_cmp);
                        let animated = ids.iter().any(|&t| {
                            heck.tracks[t as usize]
                                .slot_of
                                .iter()
                                .any(|&s| s != u32::MAX)
                        });
                        let mut ev: Vec<(f32, f32)> = ids
                            .iter()
                            .flat_map(|&t| {
                                heck.tracks[t as usize]
                                    .slot_of
                                    .iter()
                                    .filter(|&&s| s != u32::MAX)
                                    .flat_map(|&s| {
                                        heck.slots[s as usize].events.iter().map(|e| {
                                            (e.t, e.t + e.dur.max(0.0) * (e.repeat + 1) as f32)
                                        })
                                    })
                            })
                            .collect();
                        ev.sort_by(|a, b| a.0.total_cmp(&b.0));
                        let mut latest = f32::NEG_INFINITY;
                        for e in &mut ev {
                            latest = latest.max(e.1);
                            e.1 = latest;
                        }
                        groups.push(TrackGroup {
                            ids: ids.clone(),
                            assign_times,
                            animated,
                            event_times: ev,
                        });
                        groups.len() as u32 - 1
                    })
                })
                .collect();
            let posed = |ids: &Vec<u32>| {
                ids.iter().any(|&t| {
                    [
                        Prop::Position,
                        Prop::LocalPosition,
                        Prop::Rotation,
                        Prop::LocalRotation,
                        Prop::Scale,
                    ]
                    .iter()
                    .any(|&p| heck.tracks[t as usize].slot_of[p as usize] != u32::MAX)
                })
            };
            let geometry_posed = geometry.iter().map(posed).collect();
            let cinema_posed = cinema.iter().map(posed).collect();
            Resolved {
                entries,
                geometry,
                geometry_posed,
                cinema,
                cinema_posed,
                group,
                groups,
            }
        });
        let get = |ids: &[u32], p: Prop| -> Option<PValue> {
            controller_value(ids, p, self.v2, |t| heck.value(tf, t, p))
        };
        let start_of = |t: &Trs| StartTransform {
            position: None,
            local_position: Some(t.translation),
            rotation: None,
            local_rotation: Some(t.rotation),
            scale: Some(t.scale),
        };
        // Noodle's ParentObject adopts the object
        let mut parents = ParentCache::default();
        let view = crate::heck::noodle::FrameView { heck, frame: tf };
        let mut cache = self.adopt_cache.borrow_mut();
        let (group_cache, cache) = &mut *cache;
        group_cache.resize(resolved.groups.len(), None);
        cache.resize(
            self.entries.len() + self.geometry.len() + self.cinema.len(),
            None,
        );
        let assign_of = |key: (u32, u32)| &heck.parents[&key.0][key.1 as usize];
        let keep = |slot: usize, ids: &[u32], now: &Trs| -> [bool; 3] {
            let d = self.drive.get(slot).copied().unwrap_or([false; 3]);
            let has = |l: Prop, w: Prop| get(ids, l).is_some() || get(ids, w).is_some();
            [
                d[0] && !has(Prop::LocalPosition, Prop::Position),
                d[1] && !has(Prop::LocalRotation, Prop::Rotation),
                d[2] && get(ids, Prop::Scale).is_none(),
            ]
            .map(|x| x && now.is_finite())
        };
        let mut adopt = |slot: usize,
                         start: &Trs,
                         orig: Option<glam::Mat4>,
                         now: &Trs,
                         kept: [bool; 3]|
         -> Option<Trs> {
            let g = resolved.group[slot] as usize;
            let grp = resolved.groups.get(g)?;
            let ids = &grp.ids[..];
            let gs = {
                let fired = grp.assign_times.partition_point(|&x| x <= tf.time);
                let mut gs = match group_cache[g] {
                    Some(s) if s.fired == fired => s,
                    _ => {
                        let a = crate::heck::noodle::object_parent(heck, ids, 0.0, tf.time);
                        let assign = a.and_then(|a| {
                            ids.iter().find_map(|&t| {
                                heck.parents
                                    .get(&t)?
                                    .iter()
                                    .position(|x| std::ptr::eq(x, a))
                                    .map(|i| (t, i as u32))
                            })
                        });
                        GroupAdopt {
                            fired,
                            assign,
                            tw: f32::NAN,
                            tw_at: f32::INFINITY,
                            tw_until: f32::NEG_INFINITY,
                        }
                    }
                };
                if let Some(key) = gs.assign {
                    let attach = assign_of(key).t.max(0.0);
                    if !grp.animated {
                        gs.tw = attach.min(tf.time);
                    } else if gs.tw_at == tf.time || (gs.tw_at <= tf.time && tf.time < gs.tw_until)
                    {
                    } else {
                        gs.tw = ids
                            .iter()
                            .map(|&t| heck.last_update_time(t, tf.time))
                            .fold(attach, f32::max)
                            .min(tf.time);
                        gs.tw_at = tf.time;
                        let ev = &grp.event_times;
                        let k = ev.partition_point(|e| e.0 <= tf.time);
                        let running = k > 0 && tf.time < ev[k - 1].1;
                        gs.tw_until = if gs.tw < tf.time && !running {
                            ev.get(k).map_or(f32::INFINITY, |e| e.0)
                        } else {
                            tf.time
                        };
                    }
                }
                group_cache[g] = Some(gs);
                gs
            };
            let Some(key) = gs.assign else {
                cache[slot] = None;
                return None;
            };
            let a = assign_of(key);
            let pkey = (a.parent, a.ord);
            let pw = parents.now(pkey, || {
                crate::heck::noodle::parent_world(&view, a, false, 0)
            });
            let attach = a.t.max(0.0);
            let tw = gs.tw;
            let mut st = match cache[slot] {
                Some(s) if s.assign == key => s,
                _ => Adopt {
                    assign: key,
                    tw: f32::NAN,
                    local: glam::Mat4::IDENTITY,
                    pw: glam::Mat4::from_cols_array(&[f32::NAN; 16]),
                    out: Trs::IDENTITY,
                },
            };
            let live = kept.iter().any(|&k| k);
            if st.tw == tw && tw < tf.time {
                if st.pw == pw && !live {
                    cache[slot] = Some(st);
                    return Some(st.out);
                }
            } else {
                st.tw = tw;
                st.local = {
                    let local0 = start_mat(start);
                    // every assignment takes the objects in its ParentObject.Init
                    let (pa, pa_inv) =
                        parents.attach(pkey, || creation_world(heck, a, &tf.providers));
                    let start_new = if a.world_position_stays {
                        pa_inv * orig.unwrap_or(glam::Mat4::IDENTITY) * local0
                    } else {
                        local0
                    };
                    let (s0, r0, p0) = start_new.to_scale_rotation_translation();
                    let start_t = StartTransform {
                        position: None,
                        local_position: Some(p0),
                        rotation: None,
                        local_rotation: Some(r0),
                        scale: Some(s0),
                    };
                    let (p, r, s) = if tw >= tf.time {
                        transform_controller_local_with(
                            &start_t,
                            &|p| get(ids, p),
                            Some(parents.now_inverse(pkey)),
                        )
                    } else {
                        let at = crate::heck::noodle::AtTime {
                            heck,
                            t: tw,
                            providers: &tf.providers,
                        };
                        let pwt = if tw <= attach {
                            pa
                        } else {
                            crate::heck::noodle::parent_world(&at, a, false, 0)
                        };
                        let get_at = |p: Prop| -> Option<PValue> {
                            controller_value(ids, p, self.v2, |t| {
                                heck.value_at(t, p, tw, &tf.providers)
                            })
                        };
                        transform_controller_local_with(
                            &start_t,
                            &get_at,
                            Some(crate::heck::transform::ParentInverse::of(pwt)),
                        )
                    };
                    glam::Mat4::from_scale_rotation_translation(s, r, p)
                };
            }
            // a component the light show writes each frame is relative to the ParentObject now
            let under = if live {
                let (s, r, p) = st.local.to_scale_rotation_translation();
                glam::Mat4::from_scale_rotation_translation(
                    if kept[2] { now.scale } else { s },
                    if kept[1] { now.rotation } else { r },
                    if kept[0] { now.translation } else { p },
                )
            } else {
                st.local
            };
            let world = pw * under;
            let local = orig.map_or(world, |o| o.inverse() * world);
            let (s, r, p) = local.to_scale_rotation_translation();
            st.pw = pw;
            st.out = Trs {
                translation: p,
                rotation: r,
                scale: s,
            };
            cache[slot] = Some(st);
            Some(st.out)
        };
        let n_entries = self.entries.len();
        let parent_at = |chain: &[(Option<usize>, Trs)], tw: f32| -> glam::Mat4 {
            let mut w = glam::Mat4::IDENTITY;
            for (e, rest) in chain {
                w = w * match e {
                    Some(k) => {
                        let ids_k = &resolved.entries[*k].0;
                        let get_k = |p: Prop| {
                            controller_value(ids_k, p, self.v2, |t| {
                                heck.value_at(t, p, tw, &tf.providers)
                            })
                        };
                        let (p, r, s) = transform_controller_local_with(
                            &start_of(&self.entries[*k].2),
                            &get_k,
                            Some(crate::heck::transform::ParentInverse::of(w)),
                        );
                        glam::Mat4::from_scale_rotation_translation(s, r, p)
                    }
                    None => start_mat(rest),
                };
            }
            w
        };
        for (slot, ((i, _, start, orig), (ids, parent))) in
            self.entries.iter().zip(&resolved.entries).enumerate()
        {
            if let Some(link) = self.rings.get(slot).copied().flatten() {
                let (rot_z, pos_z) = ring_raw
                    .get(link.system)
                    .and_then(|v| v.get(link.ring))
                    .copied()
                    .unwrap_or((0.0, 0.0));
                let has = |l: Prop, w: Prop| get(ids, l).is_some() || get(ids, w).is_some();
                let (p, r, s) =
                    transform_controller_local_with(&start_of(start), &|p| get(ids, p), *parent);
                let offset = super::super::rings::RingOffset {
                    position: if has(Prop::LocalPosition, Prop::Position) {
                        p
                    } else {
                        link.offset.position
                    },
                    rotation: if has(Prop::LocalRotation, Prop::Rotation) {
                        r
                    } else {
                        link.offset.rotation
                    },
                    ..link.offset
                };
                let pose = offset.pose(rot_z, pos_z, s);
                // under an adopting ParentObject the pose is local to it
                let trs = adopt(slot, start, *orig, &pose, [true, true, false]).unwrap_or(pose);
                if let Some(t) = transforms.get_mut(*i) {
                    *t = trs;
                }
                continue;
            }
            let now = transforms.get(*i).copied().unwrap_or(*start);
            let kept = keep(slot, ids, &now);
            let trs = adopt(slot, start, *orig, &now, kept).unwrap_or_else(|| {
                let world_valued =
                    |w: Prop, l: Prop| get(ids, w).is_some() && get(ids, l).is_none();
                let parent = match self.chains.get(slot).filter(|c| !c.is_empty()) {
                    Some(chain)
                        if world_valued(Prop::Position, Prop::LocalPosition)
                            || world_valued(Prop::Rotation, Prop::LocalRotation) =>
                    {
                        let tw = ids
                            .iter()
                            .map(|&t| heck.last_update_time(t, tf.time))
                            .fold(f32::NEG_INFINITY, f32::max)
                            .min(tf.time);
                        Some(crate::heck::transform::ParentInverse::of(parent_at(
                            chain, tw,
                        )))
                    }
                    _ => *parent,
                };
                let base = Trs {
                    translation: if kept[0] {
                        now.translation
                    } else {
                        start.translation
                    },
                    rotation: if kept[1] {
                        now.rotation
                    } else {
                        start.rotation
                    },
                    scale: if kept[2] { now.scale } else { start.scale },
                };
                let (p, r, s) =
                    transform_controller_local_with(&start_of(&base), &|p| get(ids, p), parent);
                Trs {
                    translation: p,
                    rotation: r,
                    scale: s,
                }
            });
            if let Some(t) = transforms.get_mut(*i) {
                *t = trs;
            }
        }
        for (k, ((i, _, start), ids)) in self.geometry.iter().zip(&resolved.geometry).enumerate() {
            if !resolved.geometry_posed[k] && resolved.group[n_entries + k] == u32::MAX {
                continue;
            }
            let trs = adopt(n_entries + k, start, None, start, [false; 3]).unwrap_or_else(|| {
                let (p, r, s) =
                    transform_controller_local_with(&start_of(start), &|p| get(ids, p), None);
                Trs {
                    translation: p,
                    rotation: r,
                    scale: s,
                }
            });
            if let Some(t) = geometry.get_mut(*i) {
                *t = trs;
            }
        }
        // Cinema's screens: world poses like the geometry objects'
        let n_before = n_entries + self.geometry.len();
        for (k, ((i, _, start), ids)) in self.cinema.iter().zip(&resolved.cinema).enumerate() {
            if !resolved.cinema_posed[k] && resolved.group[n_before + k] == u32::MAX {
                continue;
            }
            let trs = adopt(n_before + k, start, None, start, [false; 3]).unwrap_or_else(|| {
                let (p, r, s) =
                    transform_controller_local_with(&start_of(start), &|p| get(ids, p), None);
                Trs {
                    translation: p,
                    rotation: r,
                    scale: s,
                }
            });
            if let Some(t) = cinema.get_mut(*i) {
                t.0 = trs;
            }
        }
    }
}

/// TransformController.UpdatePos's value of a property over its tracks in track order
pub(crate) fn controller_value(
    ids: &[u32],
    p: Prop,
    v2: bool,
    value: impl Fn(u32) -> Option<PValue>,
) -> Option<PValue> {
    let mut acc: Option<PValue> = None;
    for &t in ids {
        let Some(v) = value(t) else { continue };
        acc = Some(match (acc, v) {
            (None, v) => v,
            (Some(PValue::Q(a)), PValue::Q(b)) => PValue::Q(a * b),
            (Some(PValue::V3(a)), PValue::V3(b)) if matches!(p, Prop::Scale) => PValue::V3(a * b),
            (Some(PValue::V3(a)), PValue::V3(b)) => PValue::V3(a + b),
            (Some(a), _) => a,
        });
    }
    acc.map(|v| match v {
        PValue::V3(x) if v2 && matches!(p, Prop::Position | Prop::LocalPosition) => {
            PValue::V3(x * NOTE_LINES_DISTANCE)
        }
        v => v,
    })
}

pub(super) fn start_mat(t: &Trs) -> glam::Mat4 {
    glam::Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.translation)
}

/// A new ParentObject's world matrix when its Init hands the objects over
pub(crate) fn creation_world(
    heck: &Heck,
    a: &crate::heck::ParentAssign,
    providers: &crate::heck::providers::ProviderFrame,
) -> glam::Mat4 {
    let outer = heck.parents.get(&a.parent).and_then(|list| {
        list.iter()
            .filter(|o| o.t < a.t || (o.t == a.t && o.ord < a.ord))
            .last()
    });
    match outer {
        Some(o) if !o.world_position_stays => crate::heck::noodle::parent_world(
            &crate::heck::noodle::AtTime {
                heck,
                t: a.t,
                providers,
            },
            o,
            false,
            0,
        ),
        _ => glam::Mat4::IDENTITY,
    }
}

/// A track group's adoption as last evaluated: the assignments fired then, the owning one
#[derive(Clone, Copy, Debug)]
pub(super) struct GroupAdopt {
    pub(super) fired: usize,
    pub(super) assign: Option<(u32, u32)>,
    pub(super) tw: f32,
    pub(super) tw_at: f32,
    pub(super) tw_until: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Adopt {
    pub(super) assign: (u32, u32),
    pub(super) tw: f32,
    pub(super) local: glam::Mat4,
    pub(super) pw: glam::Mat4,
    pub(super) out: Trs,
}

/// Per frame and assignment: each ParentObject's world matrix now
#[derive(Default)]
pub(super) struct ParentCache {
    pub(super) now: Vec<(
        (u32, u32),
        glam::Mat4,
        Option<crate::heck::transform::ParentInverse>,
    )>,
    pub(super) attach: Vec<((u32, u32), glam::Mat4, glam::Mat4)>,
}

impl ParentCache {
    pub(super) fn now(&mut self, key: (u32, u32), f: impl FnOnce() -> glam::Mat4) -> glam::Mat4 {
        if let Some(m) = self.now.iter().find(|x| x.0 == key) {
            return m.1;
        }
        let m = f();
        self.now.push((key, m, None));
        m
    }

    pub(super) fn now_inverse(&mut self, key: (u32, u32)) -> crate::heck::transform::ParentInverse {
        let e = self
            .now
            .iter_mut()
            .find(|x| x.0 == key)
            .expect("parent evaluated this frame");
        *e.2.get_or_insert_with(|| crate::heck::transform::ParentInverse::of(e.1))
    }

    pub(super) fn attach(
        &mut self,
        key: (u32, u32),
        f: impl FnOnce() -> glam::Mat4,
    ) -> (glam::Mat4, glam::Mat4) {
        if let Some(m) = self.attach.iter().find(|x| x.0 == key) {
            return (m.1, m.2);
        }
        let m = f();
        let inv = m.inverse();
        self.attach.push((key, m, inv));
        (m, inv)
    }
}
