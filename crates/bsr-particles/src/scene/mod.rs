//! A node tree's ParticleSystems (node extras `psys`, `psysEmit`) as GPU-ready records.

mod clock;
mod controls;
mod frame;
mod lag;
mod records;
mod simulate;
mod speed_steps;
mod system;
mod trails;

pub use clock::{ClockParams, DumpAnchor, FrameTimes, SeedRef, ENV_SCENE_LEAD};
pub use controls::FieldInstance;
pub use records::ParticleInstance;
pub use system::{EventSpawn, RenderInfo, System};

use crate::rng::GameStreams;
use crate::sim::{Alive, State};
use crate::trail::TRAIL_POINTS;
use crate::vecmath::Vector3;
use frame::Placement;
use glam::{Mat4, Vec3};
use serde_json::Value;
use std::collections::HashMap;
use std::rc::Rc;

/// The viewer's limits on the particles drawn per system; a mesh particle draws its whole mesh.
pub const MAX_CAPACITY: usize = 65536;
pub const MESH_MAX_CAPACITY: usize = 4096;

pub struct NodeView<'a> {
    pub name: &'a str,
    pub parent: Option<u32>,
    pub extras: &'a Value,
}

#[derive(Clone, Copy, Debug)]
pub struct NodePose {
    pub world: Mat4,
    pub local_scale: Vec3,
    pub visible: bool,
}

/// World-space particles and worldSpace trails stay in the frame of their birth.
pub type History<'a> = &'a dyn Fn(u32, f64) -> Option<NodePose>;

pub const HISTORY_STEP: f64 = 1.0 / 120.0;

pub const TRAIL_POINTS_MAX: usize = 4 * (TRAIL_POINTS - 1) + 1;

pub const TRAIL_POINTS_STEPPED: usize = 16 * (TRAIL_POINTS - 1) + 1;

/// (velocity, age), randoms, (size, 1 / life), (rotation, frame + blend).
pub const EXTRA_VEC4S: u32 = 4;

pub struct ParticleScene {
    pub systems: Vec<System>,
    streams: Rc<GameStreams>,
    pub clock: ClockParams,
    time_scale: f64,
    harness: bool,
    tick_seed: Option<u32>,
    session_random: u32,
    anchored: bool,
    systems_by_node: HashMap<u32, Vec<usize>>,
    alive_scratch: Vec<Alive>,
    parents_born: Vec<(u64, f64, f64, f64)>,
    collisions_enabled: bool,
    hit_scratch: Vec<(f64, Vector3, Vector3)>,
    /// Diagnostics: the drawn particles of the next frames.
    pub debug: Option<Vec<(usize, Alive, State, Vector3)>>,
    pub trail_out: Vec<[f32; 4]>,
    pub trail_ranges: Vec<(u32, u32)>,
    ribbon_particles: Vec<(f64, Vector3, f64, [u8; 4], f64)>,
    pub warnings: Vec<String>,
    history_cache: HashMap<(u32, i64), Option<Placement>>,
}

fn number_or(v: &Value, default: f64) -> f64 {
    v.as_f64().unwrap_or(default)
}

fn prefab_nodes(nodes: &[NodeView]) -> Vec<bool> {
    let mut prefab = vec![false; nodes.len()];
    for (i, in_prefab) in prefab.iter_mut().enumerate() {
        let mut node = Some(i as u32);
        while let Some(k) = node {
            if nodes[k as usize].extras["prefabRoot"].as_bool() == Some(true) {
                *in_prefab = true;
                break;
            }
            node = nodes[k as usize].parent;
        }
    }
    prefab
}

fn node_path(nodes: &[NodeView], i: usize) -> String {
    let mut parts = Vec::new();
    let mut node = Some(i as u32);
    while let Some(k) = node {
        parts.push(nodes[k as usize].name);
        node = nodes[k as usize].parent;
    }
    parts.reverse();
    parts.join("/")
}

impl ParticleScene {
    /// `session_seed`: Environment.TickCount / autoRandomSeed stand-in; `harness`: a fixed one.
    pub fn new(nodes: &[NodeView], harness: bool, session_seed: u32) -> ParticleScene {
        let mut scene = ParticleScene {
            systems: Vec::new(),
            streams: Rc::new(GameStreams::default()),
            clock: ClockParams::default(),
            time_scale: 1.0,
            harness,
            tick_seed: None,
            session_random: session_seed | 1,
            anchored: false,
            systems_by_node: HashMap::new(),
            alive_scratch: Vec::new(),
            parents_born: Vec::new(),
            collisions_enabled: false,
            hit_scratch: Vec::new(),
            debug: None,
            trail_out: Vec::new(),
            trail_ranges: Vec::new(),
            ribbon_particles: Vec::new(),
            warnings: Vec::new(),
            history_cache: HashMap::new(),
        };
        let prefab = prefab_nodes(nodes);
        let mut by_link: HashMap<i64, usize> = HashMap::new();
        for (i, node) in nodes.iter().enumerate() {
            let tag = &node.extras["psys"];
            if !tag["modules"].is_object() || prefab[i] {
                continue;
            }
            let layer = node.extras["layer"].as_u64().unwrap_or(0) as u32;
            let system = scene.build_system(i as u32, node.name, node_path(nodes, i), tag, layer);
            if let Some(link) = system.sub_emitter_link {
                by_link.insert(link, scene.systems.len());
            }
            scene.systems.push(system);
        }
        // ParticleSystemEmitEventEffect: one simulation per tag, the instances are its clocks
        for (i, node) in nodes.iter().enumerate() {
            let Some(effects) = node.extras["psysEmit"].as_array() else {
                continue;
            };
            if prefab[i] {
                continue;
            }
            for (index, effect) in effects.iter().enumerate() {
                if !effect["psys"]["modules"].is_object() {
                    continue;
                }
                // the prefab ships playOnAwake off; every spawned instance plays from its start
                let mut tag = effect["psys"].clone();
                tag["playOnAwake"] = Value::Bool(true);
                let layer = effect["layer"].as_u64().unwrap_or(0) as u32;
                let mut system =
                    scene.build_system(i as u32, node.name, node_path(nodes, i), &tag, layer);
                system.event_spawn = Some(EventSpawn {
                    event_type: effect["eventType"].as_i64().unwrap_or(-1) as i32,
                    max_spawned: effect["maxSpawned"].as_u64().unwrap_or(1).max(1) as usize,
                    index,
                    start_times: Vec::new(),
                });
                scene.systems.push(system);
            }
        }
        scene.link_sub_emitters(nodes, &by_link);
        scene.update_capacities();
        for (i, system) in scene.systems.iter().enumerate() {
            scene
                .systems_by_node
                .entry(system.node)
                .or_default()
                .push(i);
        }
        scene.find_twins(nodes);
        scene
    }

    fn next_random(&mut self) -> u32 {
        // a stand-in for a per-run random
        let mut x = self.session_random;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.session_random = x;
        x
    }

    pub fn systems_of(&self, node: u32) -> &[usize] {
        self.systems_by_node
            .get(&node)
            .map_or(&[], |v| v.as_slice())
    }

    pub fn set_drawn(&mut self, i: usize, drawn: bool) {
        self.systems[i].drawn = drawn;
    }

    pub fn set_trails(&mut self, i: usize, on: bool) {
        let system = &mut self.systems[i];
        system.trails_enabled = on && system.trail.is_some();
    }

    pub fn set_stream_data(&mut self, i: usize, on: bool) {
        let system = &mut self.systems[i];
        if system.stream_data != on {
            system.stream_data = on;
            system.stride = if on {
                system.stride + EXTRA_VEC4S
            } else {
                system.stride - EXTRA_VEC4S
            };
        }
    }
}
