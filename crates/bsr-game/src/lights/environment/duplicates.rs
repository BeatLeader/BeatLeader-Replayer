use super::super::cinema::TheaterScreen;
use super::super::env::Env;
use super::super::{NodeRef, RingInstance, Trs};
use super::lookup::subtree_ids;
use super::plan::{Plan, RingCopy};
use super::{CinemaCopy, EnvObject, TheaterPart, THEATER_INSTANCE};
use crate::unity_math::euler_deg;
use glam::Vec3;
use std::collections::HashMap;

/// The rings a duplicate of `src` copies ([`RingCopy`])
pub(super) fn copy_rings(
    env: &mut Env,
    out: &mut Plan,
    src: NodeRef,
    dup: u32,
    name: &str,
    ring_managers: usize,
) -> HashMap<u32, Vec<u32>> {
    let sub: std::collections::HashSet<u32> = env.subtree(src.node).into_iter().collect();
    let found: Vec<usize> = (0..env.instances.len())
        .filter(|&k| {
            let i = &env.instances[k];
            i.manager != u32::MAX
                && i.parent_instance == src.instance
                && i.parent.is_some_and(|p| sub.contains(&p))
        })
        .collect();
    let mut by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut copy_of: HashMap<u32, u32> = HashMap::new();
    for k in found {
        let ring = env.instances[k].clone();
        let Some(parent) = ring.parent else { continue };
        let manager = *copy_of.entry(ring.manager).or_insert_with(|| {
            // the copy's GameObject: the duplicated object itself
            let copy_name = if parent == src.node {
                format!("{name}(Clone)")
            } else {
                env.nodes[parent as usize].name.clone()
            };
            out.ring_copies.push(RingCopy {
                source: ring.manager,
                instances: Vec::new(),
                name: copy_name,
            });
            (ring_managers + out.ring_copies.len() - 1) as u32
        });
        env.instances.push(RingInstance {
            manager,
            index: ring.index,
            template: ring.template,
            parent: Some(parent),
            parent_instance: dup,
        });
        let copy = env.instances.len() as u32;
        out.ring_copies[manager as usize - ring_managers]
            .instances
            .push(copy);
        for n in env.subtree(ring.template) {
            let (a, b) = (
                NodeRef {
                    instance: k as u32 + 1,
                    node: n,
                },
                NodeRef {
                    instance: copy,
                    node: n,
                },
            );
            if let Some(t) = out.rest.get(&a).copied() {
                out.rest.insert(b, t);
            }
            if let Some(&on) = out.active.get(&a) {
                out.active.insert(b, on);
            }
            if let Some(&s) = out.ring_sets.get(&a) {
                out.ring_sets.insert(b, s);
            }
        }
        by_parent.entry(parent).or_default().push(copy);
    }
    by_parent
}

pub(super) fn copy_ids(
    env: &Env,
    instance: u32,
    node: u32,
    prefix: &str,
    rings: &HashMap<u32, Vec<u32>>,
    out: &mut Vec<EnvObject>,
) {
    let children = &env.nodes[node as usize].children;
    for (s, &c) in children.iter().enumerate() {
        let id = format!("{prefix}.[{s}]{}", env.nodes[c as usize].name);
        out.push(EnvObject {
            id: id.clone(),
            node: NodeRef { instance, node: c },
        });
        copy_ids(env, instance, c, &id, rings, out);
    }
    for (j, &ring) in rings.get(&node).into_iter().flatten().enumerate() {
        let t = env.instances[ring as usize - 1].template;
        let id = format!(
            "{prefix}.[{}]{}(Clone)",
            children.len() + j,
            env.nodes[t as usize].name
        );
        out.push(EnvObject {
            id: id.clone(),
            node: NodeRef {
                instance: ring,
                node: t,
            },
        });
        subtree_ids(env, ring, t, &id, out);
    }
}

/// Cinema's GameObjects as GetAllGameObjects lists them: "PlaybackManager" with "CinemaScreen"
pub(super) fn add_theater(
    out: &mut Plan,
    objs: &mut Vec<EnvObject>,
    scene: &str,
    root_index: u32,
    t: TheaterScreen,
) -> (String, Trs) {
    let root = format!("{scene}.[{root_index}]PlaybackManager");
    let screen = format!("{root}.[0]CinemaScreen");
    let placement = Trs {
        translation: t.position,
        rotation: euler_deg(t.rotation.x, t.rotation.y, t.rotation.z),
        scale: Vec3::ONE,
    };
    out.cinema.push(CinemaCopy {
        transform: placement,
        tracks: Vec::new(),
        active: true,
    });
    out.theater_root_active = true;
    let mut add = Vec::new();
    for (part, id) in [
        (
            TheaterPart::Light,
            format!("{screen}.[1]TheaterDirectionalLight"),
        ),
        (TheaterPart::Body, format!("{screen}.[0]Body")),
        (TheaterPart::Screen, screen.clone()),
        (TheaterPart::Root, root.clone()),
    ] {
        add.push(EnvObject {
            id,
            node: NodeRef {
                instance: THEATER_INSTANCE,
                node: out.theater.len() as u32,
            },
        });
        out.theater.push((part, 0));
    }
    let at = objs
        .iter()
        .position(|o| o.node.instance == 0)
        .unwrap_or(objs.len());
    objs.splice(at..at, add);
    (root, placement)
}

/// Chroma's duplicate of screen copy `src`
pub(super) fn add_theater_copy(
    out: &mut Plan,
    objs: &mut Vec<EnvObject>,
    root: &str,
    src: usize,
    name: &str,
) -> NodeRef {
    let k = out.cinema.len();
    let copy = CinemaCopy {
        tracks: Vec::new(),
        ..out.cinema[src].clone()
    };
    out.cinema.push(copy);
    let id = format!("{root}.[{k}]{name}(Clone)");
    let screen = NodeRef {
        instance: THEATER_INSTANCE,
        node: out.theater.len() as u32,
    };
    for (part, id) in [
        (TheaterPart::Screen, id.clone()),
        (TheaterPart::Body, format!("{id}.[0]Body")),
        (
            TheaterPart::Light,
            format!("{id}.[1]TheaterDirectionalLight"),
        ),
    ] {
        objs.push(EnvObject {
            id,
            node: NodeRef {
                instance: THEATER_INSTANCE,
                node: out.theater.len() as u32,
            },
        });
        out.theater.push((part, k));
    }
    screen
}
