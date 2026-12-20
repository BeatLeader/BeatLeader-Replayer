use super::super::env::{Env, EnvTables};
use super::super::runtime::Op;
use super::super::scene_setup::spawn_rings;
use super::super::{v3, GraphicsQuality, LightShow, NodeRef, Trs};
use super::lookup::{object_ids, Lookups};
use super::EnvObject;
use glam::Vec3;

/// GetAllGameObjects as DelayedStart finds the environment (`chroma`: the inactive ring managers start too).
pub fn base_objects(
    tables: &EnvTables<'_>,
    quality: &GraphicsQuality,
    chroma: bool,
) -> Vec<EnvObject> {
    let mut env = Env::with_quality(tables, quality);
    let lighting = env.lighting;
    spawn_rings(&mut env, lighting, chroma);
    let scene = lighting["sceneName"].as_str().unwrap_or("");
    object_ids(&env, scene)
}

/// LookupID.Get: the indices of the objects `id` finds; None for an unknown method or a bad regex.
pub fn matching(objects: &[EnvObject], id: &str, method: &str) -> Option<Vec<usize>> {
    Lookups::default()
        .get(objects, objects.len(), id, method)
        .map(<[usize]>::to_vec)
}

/// One axis of a v3 light group element on a node.
#[derive(Clone, Debug, PartialEq)]
pub struct ElementAxis {
    pub group: i32,
    pub element: i32,
    /// 0 x, 1 y, 2 z.
    pub axis: usize,
    pub translation: bool,
    pub mirror: bool,
    /// What the node takes on the axis at the time (the mirror applied): degrees, or metres.
    pub value: f32,
    /// A translation group's translation and distribution limits (metres).
    pub limits: [[f32; 2]; 2],
}

/// A node a v3 rotation or translation group moves.
#[derive(Clone, Debug, PartialEq)]
pub struct LightElement {
    pub node: NodeRef,
    pub axes: Vec<ElementAxis>,
    /// Its local transform at rest and as the show places it now.
    pub rest: Trs,
    pub now: Trs,
}

fn axis_of(v: &serde_json::Value) -> usize {
    match v.as_str() {
        Some("y") => 1,
        Some("z") => 2,
        _ => 0,
    }
}

impl LightShow {
    /// The scene nodes the v3 groups move, with each axis' value at song time `t`.
    pub fn light_elements(
        &self,
        tables: &EnvTables<'_>,
        frame_transforms: &[Trs],
        t: f32,
    ) -> Vec<LightElement> {
        let mut out = Vec::new();
        for node in 0..tables.nodes.len() as u32 {
            let ex = tables.extras(node as usize);
            let (rot, trans) = (ex["rot"].as_array(), ex["trans"].as_array());
            if rot.is_none() && trans.is_none() {
                continue;
            }
            let Some(&i) = self
                .driven_of_node
                .get(node as usize)
                .filter(|&&i| i != u32::MAX)
            else {
                continue;
            };
            let i = i as usize;
            let mut axes = Vec::new();
            let tag = |v: &serde_json::Value, translation: bool| ElementAxis {
                group: v["groupId"].as_i64().unwrap_or(0) as i32,
                element: v["elementId"].as_i64().unwrap_or(0) as i32,
                axis: axis_of(&v["axis"]),
                translation,
                mirror: v["mirror"].as_bool().unwrap_or(false),
                value: 0.0,
                limits: [[0.0; 2]; 2],
            };
            let mut rot_tags = rot.into_iter().flatten().map(|v| tag(v, false));
            let mut trans_tags: Vec<ElementAxis> =
                trans.into_iter().flatten().map(|v| tag(v, true)).collect();
            for op in &self.driven[i].ops {
                match op {
                    Op::V3Rot {
                        timeline, mirror, ..
                    } => {
                        if let Some(mut a) = rot_tags.next() {
                            let mut cursor = 0;
                            let r = timeline.map_or(0.0, |tl| {
                                v3::rotation_at(&self.rot_timelines[tl], t, &mut cursor)
                            });
                            a.value = if *mirror { -r } else { r };
                            axes.push(a);
                        }
                    }
                    Op::V3Trans { axes: list } => {
                        for (axis, tl, lt, ld, mirror, _) in list {
                            if let Some(k) = trans_tags.iter().position(|a| a.axis == *axis) {
                                let mut a = trans_tags.remove(k);
                                let mut cursor = 0;
                                a.value = tl.map_or(0.0, |tl| {
                                    v3::translation_at(
                                        &self.trans_timelines[tl],
                                        t,
                                        *lt,
                                        *ld,
                                        *mirror,
                                        &mut cursor,
                                    )
                                });
                                a.limits = [*lt, *ld];
                                axes.push(a);
                            }
                        }
                    }
                    _ => {}
                }
            }
            if axes.is_empty() {
                continue;
            }
            out.push(LightElement {
                node: NodeRef::scene(node),
                axes,
                rest: self.rig.transform_rest.get(i).copied().unwrap_or_default(),
                now: frame_transforms.get(i).copied().unwrap_or_default(),
            });
        }
        out
    }
}

pub fn axis_vector(axis: usize) -> Vec3 {
    [Vec3::X, Vec3::Y, Vec3::Z][axis.min(2)]
}
