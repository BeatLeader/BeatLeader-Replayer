use super::simulate::{ChildSpawn, TwinKey};
use super::{number_or, NodeView, ParticleScene};
use crate::rng::seed_from_string;
use crate::sim::{Alive, Sim, State};
use crate::trail::Trail;
use serde_json::Value;
use std::collections::HashMap;

const HARNESS_SEED: u32 = 0x5eed_1234;

/// ParticleSystemRenderer.
#[derive(Clone, Debug)]
pub struct RenderInfo {
    /// 0 Billboard, 1 Stretched, 2 Horizontal, 3 Vertical, 4 Mesh, 5 None.
    pub mode: i64,
    /// 0 View, 1 World, 2 Local, 3 Facing, 4 Velocity.
    pub align: i64,
    pub material: Option<String>,
    pub mesh: Option<String>,
    pub enabled: bool,
    pub min_size: f32,
    pub max_size: f32,
    pub length_scale: f32,
    pub velocity_scale: f32,
    pub pivot: [f32; 3],
    pub sorting_order: i64,
    pub apply_color_space: bool,
    pub layer: u32,
    /// BloomPrePassBackgroundParticleSystemRenderer without keepDefaultRendering (not reproduced).
    pub prepass_only: bool,
    pub tiles: [i64; 2],
    /// ParticleSystemVertexStream values.
    pub custom_streams: Option<Vec<u8>>,
    /// Sprite mode: each frame's (u0, v0, u1, v1).
    pub sprite_rects: Vec<[f32; 4]>,
}

impl RenderInfo {
    fn parse(tag: &Value, layer: u32) -> RenderInfo {
        let renderer = &tag["renderer"];
        let pivot = renderer["m_Pivot"].as_array();
        let uv = &tag["modules"]["UVModule"];
        let custom_streams = renderer["m_UseCustomVertexStreams"].as_bool() == Some(true)
            || renderer["m_UseCustomVertexStreams"]
                .as_i64()
                .is_some_and(|v| v != 0);
        RenderInfo {
            mode: renderer["m_RenderMode"].as_i64().unwrap_or(0),
            align: renderer["m_RenderAlignment"].as_i64().unwrap_or(0),
            material: renderer["materials"][0].as_str().map(str::to_string),
            mesh: renderer["meshes"][0].as_str().map(str::to_string),
            enabled: renderer["m_Enabled"].as_bool() != Some(false),
            min_size: number_or(&renderer["m_MinParticleSize"], 0.0) as f32,
            max_size: number_or(&renderer["m_MaxParticleSize"], 0.5) as f32,
            length_scale: number_or(&renderer["m_LengthScale"], 2.0) as f32,
            velocity_scale: number_or(&renderer["m_VelocityScale"], 0.0) as f32,
            pivot: [0, 1, 2].map(|i| {
                pivot
                    .and_then(|a| a.get(i))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32
            }),
            sorting_order: renderer["m_SortingOrder"].as_i64().unwrap_or(0),
            apply_color_space: renderer["m_ApplyActiveColorSpace"]
                .as_bool()
                .unwrap_or(false),
            layer,
            prepass_only: tag["bg"].is_object() && tag["bg"]["keep"].as_bool() != Some(true),
            tiles: if uv.is_object() {
                [
                    uv["tilesX"].as_i64().unwrap_or(1).max(1),
                    uv["tilesY"].as_i64().unwrap_or(1).max(1),
                ]
            } else {
                [1, 1]
            },
            custom_streams: custom_streams.then(|| {
                renderer["m_VertexStreams"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_u64)
                            .map(|v| v as u8)
                            .collect()
                    })
                    .unwrap_or_default()
            }),
            sprite_rects: crate::sim::sprite_rects(uv),
        }
    }

    fn drawn_vec4s(&self) -> u32 {
        if (self.mode == 0 && !matches!(self.align, 1 | 2)) || self.mode == 2 || self.mode == 3 {
            2
        } else {
            4
        }
    }
}

pub struct EventSpawn {
    pub event_type: i32,
    pub max_spawned: usize,
    pub index: usize,
    pub start_times: Vec<f64>,
}

pub struct System {
    pub node: u32,
    pub name: String,
    /// The probe dump's scene path.
    pub path: String,
    pub sim: Sim,
    pub render: RenderInfo,
    pub parent: Option<usize>,
    pub(super) inherit_color: bool,
    pub game_seed: u32,
    pub event_spawn: Option<EventSpawn>,
    /// Timeline ParticleControlPlayable: Some(None) outside the clip.
    pub(super) control_time: Option<Option<f64>>,
    pub(super) gate_events: Option<Vec<(f64, bool)>>,
    pub(super) speed_profile: Option<(f64, Vec<f64>, Vec<f64>)>,
    pub(super) speed_frames: Option<(Vec<f64>, Vec<f64>)>,
    pub(super) sub_emitter_link: Option<i64>,
    pub drawn: bool,
    /// An earlier system with the same tag and seed: its local states are reused when keys match.
    pub(super) twin_of: Option<usize>,
    pub(super) twin_states: Option<(TwinKey, Vec<(Alive, State)>)>,
    pub(super) has_twins: bool,
    pub capacity: usize,
    pub stride: u32,
    pub(super) child_spawns: HashMap<u64, ChildSpawn>,
    pub trail: Option<Trail>,
    pub(super) trails_enabled: bool,
    pub stream_data: bool,
    pub(super) limit_reported: bool,
    pub(super) run_frames: Vec<f64>,
    pub(super) dump_burst: bool,
    pub(super) animator_inputs: super::lag::AnimatorInputs,
}

impl ParticleScene {
    /// SetParticleSystemSeed: _useRandom (TickCount, shared per frame) or _seed; else randomSeed.
    fn system_seed(&mut self, tag: &Value) -> (u32, bool) {
        let seed_script = &tag["seedScript"];
        if seed_script.is_object() && seed_script["enabled"].as_bool() != Some(false) {
            let use_random = seed_script["useRandom"].as_bool().unwrap_or(false);
            if use_random && self.tick_seed.is_none() {
                let v = if self.harness {
                    HARNESS_SEED
                } else {
                    self.next_random()
                };
                self.tick_seed = Some(v);
            }
            (
                if use_random {
                    self.tick_seed.unwrap()
                } else {
                    seed_script["seed"].as_f64().unwrap_or(0.0) as i64 as u32
                },
                !use_random,
            )
        } else if tag["autoRandomSeed"].as_bool() != Some(true) {
            (
                tag["randomSeed"].as_f64().unwrap_or(0.0) as i64 as u32,
                true,
            )
        } else {
            (
                if self.harness {
                    HARNESS_SEED
                } else {
                    self.next_random()
                },
                false,
            )
        }
    }

    pub(super) fn build_system(
        &mut self,
        node: u32,
        name: &str,
        path: String,
        tag: &Value,
        layer: u32,
    ) -> System {
        let (seed, fixed) = self.system_seed(tag);
        // systems with the same seed and settings draw identical layouts in the game too
        let mut sim = Sim::new(tag, seed ^ seed_from_string("psys"), self.streams.clone());
        if fixed {
            sim.set_game_burst(Some(seed));
        }
        let mut render = RenderInfo::parse(tag, layer);
        // a View billboard with a 3D rotation turns in world axes, as World alignment does (seen with
        // alignToDirection; inferred for rotation3D and separate axes)
        if render.mode == 0
            && render.align == 0
            && (sim.rotation_3d || sim.shape.as_ref().is_some_and(|s| s.align_to_direction))
        {
            render.align = 1;
        }
        let stride = render.drawn_vec4s();
        System {
            node,
            name: name.to_string(),
            path,
            sim,
            render,
            parent: None,
            inherit_color: false,
            game_seed: seed,
            event_spawn: None,
            control_time: None,
            gate_events: None,
            speed_profile: None,
            speed_frames: None,
            sub_emitter_link: tag["link"].as_i64(),
            drawn: false,
            twin_of: None,
            twin_states: None,
            has_twins: false,
            capacity: 1,
            stride,
            child_spawns: HashMap::new(),
            trail: Trail::parse(&tag["modules"]["TrailModule"]),
            trails_enabled: false,
            stream_data: false,
            limit_reported: false,
            run_frames: Vec::new(),
            dump_burst: false,
            animator_inputs: Default::default(),
        }
    }

    /// SubModule.subEmitters[].link = the child tag's link.
    pub(super) fn link_sub_emitters(&mut self, nodes: &[NodeView], by_link: &HashMap<i64, usize>) {
        let mut links = Vec::new();
        for (si, system) in self.systems.iter().enumerate() {
            let sub = &nodes[system.node as usize].extras["psys"]["modules"]["SubModule"];
            if system.event_spawn.is_some() {
                continue;
            }
            for entry in sub["subEmitters"].as_array().into_iter().flatten() {
                if let Some(&child) = entry["link"].as_i64().and_then(|l| by_link.get(&l)) {
                    if child != si {
                        links.push((child, si, entry.clone()));
                    }
                }
            }
        }
        for (child, parent, entry) in links {
            let child = &mut self.systems[child];
            child.sim.attach_to_parent(&entry);
            child.parent = Some(parent);
            child.inherit_color = (entry["properties"].as_i64().unwrap_or(0) & 1) != 0;
        }
    }

    pub(super) fn find_twins(&mut self, nodes: &[NodeView]) {
        let plain = |s: &System| s.parent.is_none() && s.event_spawn.is_none();
        let children: Vec<usize> = self.systems.iter().filter_map(|s| s.parent).collect();
        for i in 0..self.systems.len() {
            if !plain(&self.systems[i]) || children.contains(&i) {
                continue;
            }
            let tag_i = &nodes[self.systems[i].node as usize].extras["psys"];
            let twin = (0..i).find(|&j| {
                let other = &self.systems[j];
                plain(other)
                    && other.twin_of.is_none()
                    && !children.contains(&j)
                    && other.game_seed == self.systems[i].game_seed
                    && &nodes[other.node as usize].extras["psys"] == tag_i
            });
            if let Some(j) = twin {
                self.systems[i].twin_of = Some(j);
                self.systems[j].has_twins = true;
            }
        }
    }

    pub(super) fn update_capacities(&mut self) {
        for i in 0..self.systems.len() {
            let limit = if self.systems[i].render.mode == 4 {
                super::MESH_MAX_CAPACITY
            } else {
                super::MAX_CAPACITY
            };
            self.systems[i].capacity = self.capacity_of(i).clamp(1, limit);
        }
    }

    pub(super) fn capacity_of(&self, i: usize) -> usize {
        let system = &self.systems[i];
        let sim = &system.sim;
        let mut n = sim.max_particles;
        if !sim.cap_binds && sim.emits && sim.rate_const > 0.0 {
            let mut per_parent = (sim.rate_const * (sim.slot_life_max() + 0.1)).ceil() as usize
                + 2
                + sim.burst_per_loop as usize;
            if let Some(parent) = system.parent {
                let parent = &self.systems[parent].sim;
                per_parent *= (if parent.cap_binds {
                    parent.max_particles
                } else {
                    (parent.rate_const * (parent.life_max + 0.1)).ceil() as usize + 2
                })
                .max(1);
            }
            n = n.min(per_parent);
        }
        match &system.event_spawn {
            Some(spawn) => n * spawn.max_spawned,
            None => n,
        }
    }
}
