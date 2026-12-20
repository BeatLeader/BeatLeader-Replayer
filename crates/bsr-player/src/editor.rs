use crate::Player;
use bsr_engine::env::EnvBox;
use bsr_game::lights::environment::{self, EnvObject};
use bsr_game::lights::GEOMETRY_INSTANCE;
use bsr_game::NodeRef;
use glam::{Mat4, Quat, Vec3};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Chroma's ids.
pub(crate) struct EnvIds {
    /// (env epoch, light epoch, from the show)
    key: (u64, u64, bool),
    objects: Vec<EnvObject>,
    index: HashMap<NodeRef, usize>,
}

#[derive(Default)]
pub(crate) struct EditorView {
    /// Position, rotation, vertical fov (degrees).
    pub(crate) camera: Option<(Vec3, Quat, f32)>,
    pub(crate) objects: Option<EnvIds>,
    /// (node, what it was, what it shows) during a drag; a new session drops them.
    pub(crate) held: Vec<(NodeRef, Mat4, Mat4)>,
    pub(crate) track: Option<bsr_game::editor::TrackLayout>,
}

/// Before the light frame is applied.
pub(crate) fn hold_geometry(view: &EditorView, lf: &mut bsr_game::LightFrame) {
    for (node, _, now) in view
        .held
        .iter()
        .filter(|h| h.0.instance == GEOMETRY_INSTANCE)
    {
        if let Some(t) = lf.geometry.get_mut(node.node as usize) {
            let (scale, rotation, translation) = now.to_scale_rotation_translation();
            *t = bsr_game::Trs {
                translation,
                rotation,
                scale,
            };
        }
    }
}

fn mat(m: &Mat4) -> Vec<f32> {
    m.to_cols_array().to_vec()
}

/// [a, b, world x 16, min x 3, max x 3]
pub(crate) fn box_row(ids: [i64; 2], world: &Mat4, min: Vec3, max: Vec3) -> Value {
    let mut v = vec![json!(ids[0]), json!(ids[1])];
    v.extend(
        mat(world)
            .into_iter()
            .chain(min.to_array())
            .chain(max.to_array())
            .map(|x| json!(x)),
    );
    Value::Array(v)
}

/// A Unity primitive's local bounds.
fn shape_bounds(shape: &str) -> (Vec3, Vec3) {
    match shape {
        "Plane" => (Vec3::new(-5.0, 0.0, -5.0), Vec3::new(5.0, 0.0, 5.0)),
        "Quad" | "Triangle" => (Vec3::new(-0.5, -0.5, 0.0), Vec3::new(0.5, 0.5, 0.0)),
        "Capsule" | "Cylinder" => (Vec3::new(-0.5, -1.0, -0.5), Vec3::new(0.5, 1.0, 0.5)),
        _ => (Vec3::splat(-0.5), Vec3::splat(0.5)),
    }
}

/// The ray's entry and exit distances through a local box (None: missed, or the origin inside).
pub(crate) fn ray_box(
    world: &Mat4,
    min: Vec3,
    max: Vec3,
    origin: Vec3,
    dir: Vec3,
) -> Option<(f32, f32)> {
    if world.determinant().abs() < 1e-12 {
        return None;
    }
    let inv = world.inverse();
    let o = inv.transform_point3(origin);
    let d = inv.transform_vector3(dir);
    // flat boxes (planes, quads) still take a hit
    let pad = (max - min).max_element() * 1e-3 + 1e-4;
    let (min, max) = (min - Vec3::splat(pad), max + Vec3::splat(pad));
    let (mut near, mut far) = (f32::NEG_INFINITY, f32::INFINITY);
    for k in 0..3 {
        if d[k].abs() < 1e-12 {
            if o[k] < min[k] || o[k] > max[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((min[k] - o[k]) / d[k], (max[k] - o[k]) / d[k]);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near <= far && near > 0.0).then_some((near, far))
}

impl Player {
    /// [x, y, z, qx, qy, qz, qw, fov] (Unity space): the editor's camera replaces every other; empty gives it back.
    pub fn set_editor_camera(&mut self, pose: &[f32]) {
        self.editor.camera = match pose {
            [x, y, z, qx, qy, qz, qw, fov] => Some((
                Vec3::new(*x, *y, *z),
                Quat::from_xyzw(*qx, *qy, *qz, *qw).normalize(),
                fov.clamp(5.0, 150.0),
            )),
            _ => None,
        };
        self.apply_editor();
    }

    /// After the frame's light show: the camera, and the held locals over what the show set.
    pub(crate) fn apply_editor(&mut self) {
        if let Some((position, rotation, fov)) = self.editor.camera {
            let camera = &mut self.renderer.camera;
            camera.position = position;
            camera.rotation = rotation;
            camera.fov_y = fov;
        }
        let mut changed = false;
        for (node, _, now) in &self.editor.held {
            if node.instance == GEOMETRY_INSTANCE {
                continue;
            }
            if self.renderer.editor_env_local(node.instance, node.node) != Some(*now) {
                changed |= self
                    .renderer
                    .editor_env_set_local(node.instance, node.node, *now);
            }
        }
        if changed {
            self.renderer.editor_env_flush(&self.gpu.queue);
        }
    }

    /// [beat length, ahead, behind] (metres, beats); empty gives the game's jumps back.
    pub fn set_editor_track(&mut self, layout: &[f32]) {
        self.editor.track = match layout {
            [length, ahead, behind] => Some(bsr_game::editor::TrackLayout {
                beat_length: length.max(0.01),
                ahead: ahead.max(0.0),
                behind: behind.max(0.0),
            }),
            _ => None,
        };
        if let Some(session) = &mut self.session {
            session.game.set_editor_track(self.editor.track);
        }
    }

    /// {time, grid: {beat, cells: [x, y, z] x 12 (x + 4 y), rotation, njs, hjd, spb, perBeat}, objects: [[kind, beat, x, y, a,
    /// tail beat, world x 16, center x 3, half x 3, points...]]} for the last frame; kinds as `set_editor_marks`.
    pub fn editor_scene(&self) -> String {
        let Some(session) = &self.session else {
            return "null".into();
        };
        let level = session.game.level();
        let frame = &session.frame;
        let grid = bsr_game::editor::grid(level, frame.song_time);
        let objects: Vec<Value> = bsr_game::editor::scene_objects(level, frame)
            .iter()
            .map(|o| {
                let mut v: Vec<f32> = vec![
                    o.kind.code() as f32,
                    o.beat,
                    o.x as f32,
                    o.y as f32,
                    o.a,
                    o.tail_beat,
                ];
                v.extend(mat(&o.world));
                v.extend(o.center.to_array());
                v.extend(o.half.to_array());
                for p in &o.points {
                    v.extend(p.to_array());
                }
                json!(v)
            })
            .collect();
        json!({
            "time": frame.song_time,
            "grid": {
                "beat": grid.beat,
                "cells": grid.cells.iter().flat_map(|c| c.to_array()).collect::<Vec<f32>>(),
                "rotation": grid.rotation.to_array(),
                "njs": grid.njs,
                "hjd": grid.half_jump_duration,
                "spb": grid.seconds_per_beat,
                "perBeat": self.editor.track.map_or(grid.njs * grid.seconds_per_beat, |t| t.beat_length),
            },
            "objects": objects,
        })
        .to_string()
    }

    fn env_ids(&mut self) -> Option<(&[EnvObject], &HashMap<NodeRef, usize>)> {
        let session = self.session.as_ref()?;
        let show = session.lights.as_ref().map(|(s, _)| s);
        let from_show = show.is_some_and(|s| !s.env_objects().0.is_empty());
        let key = (self.env_epoch, self.light_epoch, from_show);
        if self.editor.objects.as_ref().is_none_or(|o| o.key != key) {
            let objects = match show.filter(|_| from_show) {
                Some(s) => s.env_objects().0.to_vec(),
                None => {
                    let tables = self.renderer.env_tables()?;
                    let chroma = session.game.level().mods.chroma;
                    environment::base_objects(&tables, &self.quality, chroma)
                }
            };
            let index = objects
                .iter()
                .enumerate()
                .map(|(i, o)| (o.node, i))
                .rev()
                .collect();
            self.editor.objects = Some(EnvIds {
                key,
                objects,
                index,
            });
        }
        self.editor
            .objects
            .as_ref()
            .map(|o| (&o.objects[..], &o.index))
    }

    /// [[id, instance, node]] in Chroma's order.
    pub fn editor_env_objects(&mut self) -> String {
        let Some((objects, _)) = self.env_ids() else {
            return "[]".into();
        };
        Value::Array(
            objects
                .iter()
                .map(|o| json!([o.id, o.node.instance, o.node.node]))
                .collect(),
        )
        .to_string()
    }

    /// The object indices (Chroma's order) an entry's id finds; null for an unknown method or a bad regex.
    pub fn editor_env_match(&mut self, id: &str, method: &str) -> String {
        let Some((objects, _)) = self.env_ids() else {
            return "[]".into();
        };
        environment::matching(objects, id, method)
            .map_or("null".into(), |found| json!(found).to_string())
    }

    fn geometry_boxes(&self) -> Vec<EnvBox> {
        let Some((show, lf)) = self.session.as_ref().and_then(|s| s.lights.as_ref()) else {
            return Vec::new();
        };
        show.geometry()
            .iter()
            .zip(&lf.geometry)
            .enumerate()
            .filter(|(_, (g, _))| g.active)
            .map(|(k, (g, t))| {
                let (min, max) = shape_bounds(&g.shape);
                EnvBox {
                    instance: GEOMETRY_INSTANCE,
                    node: k as u32,
                    world: Mat4::from_scale_rotation_translation(
                        t.scale,
                        t.rotation,
                        t.translation,
                    ),
                    min,
                    max,
                }
            })
            .collect()
    }

    /// `ray`: origin and direction (Unity space). [[object index, id, instance, node, distance]] nearest first, the
    /// renderers with an id only.
    pub fn editor_env_pick(&mut self, ray: &[f32], max: u32) -> String {
        let [ox, oy, oz, dx, dy, dz] = ray else {
            return "[]".into();
        };
        let (origin, dir) = (Vec3::new(*ox, *oy, *oz), Vec3::new(*dx, *dy, *dz));
        let mut hits: Vec<(f32, NodeRef)> = self
            .renderer
            .editor_env_boxes()
            .into_iter()
            .chain(self.geometry_boxes())
            .filter_map(|b| {
                ray_box(&b.world, b.min, b.max, origin, dir).map(|(near, _)| {
                    (
                        near,
                        NodeRef {
                            instance: b.instance,
                            node: b.node,
                        },
                    )
                })
            })
            .collect();
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let Some((objects, index)) = self.env_ids() else {
            return "[]".into();
        };
        let mut out = Vec::new();
        for (t, r) in hits {
            if out.len() >= max as usize {
                break;
            }
            if let Some(&i) = index.get(&r) {
                out.push(json!([i, objects[i].id, r.instance, r.node, t]));
            }
        }
        Value::Array(out).to_string()
    }

    /// `refs`: [instance, node] pairs. [[instance, node, world x 16, min x 3, max x 3]] of the renderers in each one's
    /// subtree.
    pub fn editor_env_boxes(&self, refs: &[u32]) -> String {
        let row = |b: &EnvBox| box_row([b.instance.into(), b.node.into()], &b.world, b.min, b.max);
        let mut out = Vec::new();
        let geometry = self.geometry_boxes();
        for &[instance, node] in refs.as_chunks::<2>().0 {
            if instance == GEOMETRY_INSTANCE {
                out.extend(geometry.iter().filter(|g| g.node == node).map(row));
                continue;
            }
            let boxes = self.renderer.editor_env_subtree_boxes(instance, node);
            out.extend(boxes.iter().map(row));
        }
        Value::Array(out).to_string()
    }

    /// World x 16, parent world x 16, local x 16; empty when there is no such node.
    pub fn editor_env_node(&self, instance: u32, node: u32) -> Vec<f32> {
        if instance == GEOMETRY_INSTANCE {
            return self
                .geometry_boxes()
                .iter()
                .find(|g| g.node == node)
                .map_or_else(Vec::new, |g| {
                    let mut v = mat(&g.world);
                    v.extend(mat(&Mat4::IDENTITY));
                    v.extend(mat(&g.world));
                    v
                });
        }
        let (Some((world, parent)), Some(local)) = (
            self.renderer.editor_env_node(instance, node),
            self.renderer.editor_env_local(instance, node),
        ) else {
            return Vec::new();
        };
        let mut v = mat(&world);
        v.extend(mat(&parent));
        v.extend(mat(&local));
        v
    }

    /// Per entry of the loaded enhancement: [[instance, node]] of what it moves.
    pub fn editor_env_entries(&self) -> String {
        let Some((show, _)) = self.session.as_ref().and_then(|s| s.lights.as_ref()) else {
            return "[]".into();
        };
        Value::Array(
            show.env_entry_targets()
                .iter()
                .map(|t| json!(t.iter().map(|r| [r.instance, r.node]).collect::<Vec<_>>()))
                .collect(),
        )
        .to_string()
    }

    /// `items`: per node [instance, node, local x 16]: shown in place of its local until `editor_env_release`.
    pub fn editor_env_hold(&mut self, items: &[f32]) {
        for r in items.as_chunks::<18>().0 {
            let node = NodeRef {
                instance: r[0] as u32,
                node: r[1] as u32,
            };
            let before = if node.instance == GEOMETRY_INSTANCE {
                self.geometry_boxes()
                    .iter()
                    .find(|g| g.node == node.node)
                    .map(|g| g.world)
            } else {
                self.renderer.editor_env_local(node.instance, node.node)
            };
            let Some(before) = before else {
                continue;
            };
            let local = Mat4::from_cols_slice(&r[2..18]);
            match self.editor.held.iter_mut().find(|h| h.0 == node) {
                Some(h) => h.2 = local,
                None => self.editor.held.push((node, before, local)),
            }
        }
        self.apply_editor();
    }

    pub fn editor_env_release(&mut self) {
        for (node, local, _) in std::mem::take(&mut self.editor.held) {
            if node.instance == GEOMETRY_INSTANCE {
                continue;
            }
            self.renderer
                .editor_env_set_local(node.instance, node.node, local);
        }
        self.renderer.editor_env_flush(&self.gpu.queue);
    }

    /// [{node, name, world, parent, rest: [t x 3, r x 4, s x 3], now, axes: [[group, element, axis, translation, mirror,
    /// value, limits x 4]]}] of the v3 groups' moving nodes.
    pub fn editor_light_elements(&self) -> String {
        let (Some(session), Some(tables)) = (self.session.as_ref(), self.renderer.env_tables())
        else {
            return "[]".into();
        };
        let Some((show, lf)) = session.lights.as_ref() else {
            return "[]".into();
        };
        let trs = |t: &bsr_game::Trs| {
            let mut v = t.translation.to_array().to_vec();
            v.extend(t.rotation.to_array());
            v.extend(t.scale.to_array());
            v
        };
        let elements = show.light_elements(&tables, &lf.transforms, session.frame.song_time);
        Value::Array(
            elements
                .iter()
                .map(|e| {
                    let (world, parent) = self
                        .renderer
                        .editor_env_node(e.node.instance, e.node.node)
                        .unwrap_or((Mat4::IDENTITY, Mat4::IDENTITY));
                    json!({
                        "node": e.node.node,
                        "name": tables.nodes.get(e.node.node as usize).map_or("", |n| n.name.as_str()),
                        "world": mat(&world),
                        "parent": mat(&parent),
                        "rest": trs(&e.rest),
                        "now": trs(&e.now),
                        "axes": e.axes.iter().map(|a| json!([
                            a.group, a.element, a.axis, a.translation, a.mirror, a.value,
                            a.limits[0][0], a.limits[0][1], a.limits[1][0], a.limits[1][1],
                        ])).collect::<Vec<_>>(),
                    })
                })
                .collect(),
        )
        .to_string()
    }
}
