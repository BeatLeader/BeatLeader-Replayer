use super::super::env::Env;
use crate::heck::{Heck, PValue, Prop, TrackFrame};

/// Whether a node or a descendant carries a BloomFogEnvironment.
pub(crate) fn has_fog_component(env: &Env, node: u32) -> bool {
    env.subtree(node)
        .iter()
        .any(|&n| env.ex(n)["bloomFogEnvironment"].as_bool() == Some(true))
}

/// The BloomFogSO parameters Chroma changes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EnvFog {
    pub params: [Option<f32>; 4],
    /// FogAnimatorV2 took over (BloomFogSO._transition = 1)
    pub transition: bool,
}

/// Chroma's per-frame component state the renderer applies
#[derive(Clone, Debug, Default)]
pub struct EnvComponents {
    pub v2: bool,
    /// Per geometry material: its tracks and the ≥1.40.8 empty-keywords quirk (alpha 0).
    pub materials: Vec<(Vec<String>, bool)>,
    pub fog_static: [Option<f32>; 4],
    /// Tracks of objects with a BloomFogEnvironment below them.
    pub fog_tracks: Vec<String>,
    pub tube_static: Vec<(u32, Option<f32>, Option<f32>)>,
    pub tube_tracks: Vec<(String, Vec<u32>)>,
}

impl EnvComponents {
    pub fn is_empty(&self) -> bool {
        self.materials.iter().all(|m| m.0.is_empty())
            && self.fog_static.iter().all(Option::is_none)
            && self.fog_tracks.is_empty()
            && self.tube_static.is_empty()
            && self.tube_tracks.is_empty()
    }

    pub fn write_static(
        &self,
        materials: &mut Vec<Option<[f32; 4]>>,
        fog: &mut EnvFog,
        tubes: &mut Vec<(u32, Option<f32>, Option<f32>)>,
    ) {
        materials.clear();
        materials.resize(self.materials.len(), None);
        *fog = EnvFog {
            params: self.fog_static,
            transition: false,
        };
        tubes.clear();
        tubes.extend(self.tube_static.iter().copied());
        tubes.sort_by_key(|x| x.0);
    }

    pub fn write(
        &self,
        heck: &Heck,
        tf: &TrackFrame,
        materials: &mut Vec<Option<[f32; 4]>>,
        fog: &mut EnvFog,
        tubes: &mut Vec<(u32, Option<f32>, Option<f32>)>,
    ) {
        let id = |n: &str| heck.track_ids.get(n).copied();
        let t = tf.time;
        // MaterialColorAnimator.Tick: GetColorOffset(null, tracks, 0)
        materials.clear();
        for (names, glowing) in &self.materials {
            let ids: Vec<u32> = names.iter().filter_map(|n| id(n)).collect();
            if ids.is_empty() {
                materials.push(None);
                continue;
            }
            let mul = |a: Option<glam::Vec4>, b: Option<glam::Vec4>| match (a, b) {
                (Some(a), Some(b)) => Some(a * b),
                (a, None) => a,
                (None, b) => b,
            };
            let v4 = |v: Option<PValue>| match v {
                Some(PValue::V4(c)) => Some(c),
                _ => None,
            };
            let mut prop = None;
            let mut path = None;
            for &tr in &ids {
                prop = mul(prop, v4(heck.value(tf, tr, Prop::Color)));
                path = mul(
                    path,
                    v4(heck.path(tf, tr, crate::heck::PathProp::Color, 0.0)),
                );
            }
            materials.push(mul(prop, path).map(|c| {
                let a = if *glowing { 0.0 } else { c.w };
                [c.x, c.y, c.z, a]
            }));
        }
        *fog = EnvFog {
            params: self.fog_static,
            transition: false,
        };
        if self.v2 {
            // FogAnimatorV2.Tick: once an AssignFogTrack fired
            let n = heck.fog.partition_point(|a| a.0 <= t);
            if n > 0 {
                fog.transition = true;
                let props = [
                    Prop::FogAttenuation,
                    Prop::FogOffset,
                    Prop::FogStartY,
                    Prop::FogHeight,
                ];
                for (i, p) in props.iter().enumerate() {
                    for k in (0..n).rev() {
                        let track = heck.fog[k].1;
                        let v = if k + 1 == n {
                            heck.value(tf, track, *p)
                        } else {
                            heck.value_at(track, *p, heck.fog[k + 1].0, &tf.providers)
                        };
                        if let Some(v) = v {
                            fog.params[i] = Some(v.f());
                            break;
                        }
                    }
                }
            }
        } else if !self.fog_tracks.is_empty() {
            // AnimateComponent BloomFogEnvironment.*
            let props = [
                Prop::CompFogAttenuation,
                Prop::CompFogOffset,
                Prop::CompFogStartY,
                Prop::CompFogHeight,
            ];
            for (i, p) in props.iter().enumerate() {
                let mut best: Option<(f32, f32, f32)> = None;
                for n in &self.fog_tracks {
                    if let Some(w) =
                        id(n).and_then(|tr| heck.component_write(tr, *p, t, &tf.providers))
                    {
                        if best.is_none_or(|b| (w.1, w.2) >= (b.1, b.2)) {
                            best = Some(w);
                        }
                    }
                }
                if let Some(b) = best {
                    fog.params[i] = Some(b.0);
                }
            }
        }
        // the tubes' multipliers: the static customization
        tubes.clear();
        tubes.extend(self.tube_static.iter().copied());
        if !self.tube_tracks.is_empty() {
            for (pi, p) in [Prop::CompTubeColorAlphaMul, Prop::CompTubeBloomFogMul]
                .iter()
                .enumerate()
            {
                let mut writes: Vec<((f32, f32), f32, &Vec<u32>)> = Vec::new();
                for (n, units) in &self.tube_tracks {
                    if let Some(w) =
                        id(n).and_then(|tr| heck.component_write(tr, *p, t, &tf.providers))
                    {
                        writes.push(((w.1, w.2), w.0, units));
                    }
                }
                writes.sort_by(|a, b| a.0 .0.total_cmp(&b.0 .0).then(a.0 .1.total_cmp(&b.0 .1)));
                for (_, v, units) in writes {
                    for &u in units {
                        match tubes.iter_mut().find(|x| x.0 == u) {
                            Some(x) => {
                                if pi == 0 {
                                    x.1 = Some(v)
                                } else {
                                    x.2 = Some(v)
                                }
                            }
                            None => tubes.push(if pi == 0 {
                                (u, Some(v), None)
                            } else {
                                (u, None, Some(v))
                            }),
                        }
                    }
                }
            }
        }
        tubes.sort_by_key(|x| x.0);
    }
}
