use crate::editor::{box_row, ray_box};
use crate::Player;
use bsr_engine::env::EnvBox;
use bsr_game::NodeRef;
use glam::Vec3;
use serde_json::{json, Value};
use std::collections::HashMap;

/// (group, element)
type Element = (i32, i32);

#[derive(Clone, Copy)]
struct Hit {
    near: f32,
    far: f32,
    size: f32,
}

impl Player {
    /// Nodes holding the elements' rotation, translation and fx tags, and their lights' renderers.
    fn light_nodes(&self) -> Vec<(NodeRef, Vec<Element>)> {
        let (Some(session), Some(tables)) = (self.session.as_ref(), self.renderer.env_tables())
        else {
            return Vec::new();
        };
        let mut out: Vec<(NodeRef, Vec<Element>)> = Vec::new();
        let mut at: HashMap<NodeRef, usize> = HashMap::new();
        let mut push = |node: NodeRef, ge: Element| {
            let k = *at.entry(node).or_insert_with(|| {
                out.push((node, Vec::new()));
                out.len() - 1
            });
            if !out[k].1.contains(&ge) {
                out[k].1.push(ge);
            }
        };
        let int = |v: &Value| v.as_i64().unwrap_or(0) as i32;
        for node in 0..tables.nodes.len() {
            let ex = tables.extras(node);
            for key in ["rot", "trans", "fx"] {
                for tag in ex[key].as_array().into_iter().flatten() {
                    push(
                        NodeRef::scene(node as u32),
                        (int(&tag["groupId"]), int(&tag["elementId"])),
                    );
                }
            }
        }
        let groups: Vec<(i32, i32, i32)> = tables.lighting["groups"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|g| {
                (
                    int(&g["groupId"]),
                    int(&g["startLightId"]),
                    int(&g["count"]),
                )
            })
            .collect();
        let element_of = |id: i32| {
            groups
                .iter()
                .filter(move |g| id >= g.1 && id < g.1 + g.2)
                .map(move |g| (g.0, id - g.1))
        };
        if let Some((show, _)) = &session.lights {
            let rig = show.rig();
            for u in &rig.units {
                for id in std::iter::once(u.light_id).chain(u.light_ids.iter().copied()) {
                    for ge in element_of(id) {
                        push(u.target, ge);
                    }
                }
            }
            for e in &rig.entries {
                if let Some(node) = e.node {
                    for ge in element_of(e.id) {
                        push(
                            NodeRef {
                                instance: e.instance,
                                node,
                            },
                            ge,
                        );
                    }
                }
            }
        }
        out
    }

    /// Each renderer with the elements of the deepest light node above it, switched-off ones too.
    fn light_renderers(&self) -> Vec<(Element, EnvBox)> {
        let mut owner: HashMap<(u32, u32), (usize, Vec<Element>, EnvBox)> = HashMap::new();
        for (node, elements) in self.light_nodes() {
            let boxes = self
                .renderer
                .editor_env_subtree_light_boxes(node.instance, node.node);
            let n = boxes.len();
            for b in boxes {
                match owner.get_mut(&(b.instance, b.node)) {
                    None => {
                        owner.insert((b.instance, b.node), (n, elements.clone(), b));
                    }
                    Some(o) if n < o.0 => *o = (n, elements.clone(), b),
                    Some(o) if n == o.0 => {
                        for ge in &elements {
                            if !o.1.contains(ge) {
                                o.1.push(*ge);
                            }
                        }
                    }
                    Some(_) => {}
                }
            }
        }
        let mut out: Vec<(Element, EnvBox)> = owner
            .into_values()
            .flat_map(|(_, elements, b)| elements.into_iter().map(move |ge| (ge, b)))
            .collect();
        out.sort_by_key(|(ge, b)| (*ge, b.instance, b.node));
        out
    }

    /// `ray`: origin and direction (Unity space). [[group, element, distance]] nearest first, one
    /// per element; first the smallest box entered before the nearer ones are left (a light inside
    /// a big object's box).
    pub fn editor_light_pick(&self, ray: &[f32], max: u32) -> String {
        let [ox, oy, oz, dx, dy, dz] = ray else {
            return "[]".into();
        };
        let (origin, dir) = (Vec3::new(*ox, *oy, *oz), Vec3::new(*dx, *dy, *dz));
        let mut best: HashMap<Element, Hit> = HashMap::new();
        for (ge, b) in self.light_renderers() {
            let Some((near, far)) = ray_box(&b.world, b.min, b.max, origin, dir) else {
                continue;
            };
            let size = b.world.transform_vector3(b.max - b.min).length();
            let hit = Hit { near, far, size };
            let e = best.entry(ge).or_insert(hit);
            if near < e.near {
                *e = hit;
            }
        }
        let mut hits: Vec<(Element, Hit)> = best.into_iter().collect();
        hits.sort_by(|a, b| a.1.near.total_cmp(&b.1.near).then(a.0.cmp(&b.0)));
        let mut first = 0;
        for j in 1..hits.len() {
            let (c, h) = (hits[first].1, hits[j].1);
            if h.near <= c.far && h.size < c.size {
                first = j;
            }
        }
        if first > 0 {
            let h = hits.remove(first);
            hits.insert(0, h);
        }
        Value::Array(
            hits.iter()
                .take(max as usize)
                .map(|((g, e), hit)| json!([g, e, hit.near]))
                .collect(),
        )
        .to_string()
    }

    /// [[group, element, world x 16, min x 3, max x 3]] of the renderers of the elements of `groups`.
    pub fn editor_light_boxes(&self, groups: &[i32]) -> String {
        let out: Vec<Value> = self
            .light_renderers()
            .into_iter()
            .filter(|((g, _), _)| groups.contains(g))
            .map(|((g, e), b)| box_row([g.into(), e.into()], &b.world, b.min, b.max))
            .collect();
        Value::Array(out).to_string()
    }
}
