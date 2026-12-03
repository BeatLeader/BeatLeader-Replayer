//! A node tree's Unity ParticleSystems (the exporter's node extras `psys` and `psysEmit`), simulated seek-pure by
//! [`Sim`] and written per frame as GPU-ready records ([`ParticleInstance`]).
//!
//! Clock: the systems play from the environment scene start, on game time (song time / the replay's timeScale), plus
//! an offset ([`ClockParams`]): the pcref harness's measured phase when given, else the scene's lead before song time 0
//! ([`ENV_SCENE_LEAD`]), phased by the default anchor.
//!
//! Event-spawned systems (ParticleSystemEmitEventEffect): gameplay never despawns, so only the first maxSpawned events of
//! the type spawn. One simulation per tag; every instance runs it on its own clock (song time − event time; the
//! instances share the prefab's fixed randomSeed, so they draw the same particles, like the game's).

use crate::collide::{CollisionWorld, Plane};
use crate::field::{ActingField, Affine, FieldParams};
use crate::rng::{ch, rnd, seed_from_string, GameStreams};
use crate::sim::{Alive, Ctx, Sim, State, GRAVITY};
use crate::trail::{push_chunked, Trail, TRAIL_POINTS, TRAIL_STRIDE};
use crate::vecmath::{cross, look_rotation, quat_conj, quat_from_euler_deg, quat_rotate, Q, V3};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use serde_json::Value;
use std::collections::HashMap;
use std::rc::Rc;

/// How long the environment scene (its playOnAwake systems) has been playing at song time 0, in game seconds: the
/// median measured on the harness runs' dumps. Not the shader clock (that counts from the app start).
pub const ENV_SCENE_LEAD: f64 = 0.476;
/// The default anchor (no dumped reference particles): the env systems' Play (the end of their prewarm, the particle
/// clock's zero) at song −0.45 s in undisturbed play; a later pcref capture moves it by the harness clock drift.
const ANCHOR_SYSTEM: &str = "BigSmokePS";
const SCENE_PLAY_SONG: f64 = -0.45;
/// The stand-in of a per-run seed in harness renders (until a dump names the run's seed).
const HARNESS_SEED: u32 = 0x5eed_1234;
/// The most particles one system draws.
pub const MAX_CAPACITY: usize = 4096;

/// One particle as the engine draws it (Unity world space; `a`, `b` or all four: [`System::stride`]). Billboards: `a` =
/// center, packed color; `b` = (width, height, roll radians, frame); `c` = the world velocity (stretched) or the
/// World-aligned quad's right axis; `d` = its up axis. Meshes: `a` = center, packed color; `b/c/d.xyz` = the columns of
/// the vertex transform (View / Facing add the camera's rotation in the shader); `b.w` = frame. Packed color: the
/// particle Color32, linearized first with applyActiveColorSpace.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct ParticleInstance {
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub d: [f32; 4],
}

pub struct NodeView<'a> {
    pub name: &'a str,
    pub parent: Option<u32>,
    pub extras: &'a Value,
}

/// A system node's pose this frame (Unity space); `visible`: active in the hierarchy.
#[derive(Clone, Copy, Debug)]
pub struct NodePose {
    pub world: Mat4,
    pub local_scale: Vec3,
    pub visible: bool,
}

/// A node's pose at an earlier song time: World-simulation-space particles stay in the frame of their birth, worldSpace
/// trails in the frame each vertex was dropped in.
pub type History<'a> = &'a dyn Fn(u32, f64) -> Option<NodePose>;

/// The pose history's sampling grid (seconds), cached across frames.
pub const HISTORY_STEP: f64 = 1.0 / 120.0;

/// A system's frame_of: position, rotation, scale, size scale, the simulation context.
type SimFrame = (V3, Q, V3, V3, Ctx);

/// The most points a long worldSpace trail gets (a point per minVertexDistance moved), in records sharing their ends.
pub const TRAIL_POINTS_MAX: usize = 4 * (TRAIL_POINTS - 1) + 1;
/// The most points a trail of a stepped path gets (a point per step: [`crate::sim::Sim::path_step`]).
pub const TRAIL_POINTS_STEPPED: usize = 16 * (TRAIL_POINTS - 1) + 1;

/// What the renderer needs of a system (ParticleSystemRenderer).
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
    /// The renderer's Unity layer (an event-spawned prefab instance: its own).
    pub layer: u32,
    /// A BloomPrePassBackgroundParticleSystemRenderer without keepDefaultRendering (not reproduced).
    pub prepass_only: bool,
    /// The texture sheet tiles (1, 1 without a UVModule).
    pub tiles: [i64; 2],
    /// m_UseCustomVertexStreams: the m_VertexStreams list (ParticleSystemVertexStream values).
    pub custom_streams: Option<Vec<u8>>,
}

pub struct Emit {
    pub event_type: i32,
    pub max_spawned: usize,
    pub index: usize,
    /// The song times of the events that spawn an instance.
    pub starts: Vec<f64>,
}

pub struct System {
    pub node: u32,
    pub name: String,
    /// "Environment/…/System": the probe dump's scene path.
    pub path: String,
    pub sim: Sim,
    pub render: RenderInfo,
    pub parent: Option<usize>,
    inherit_color: bool,
    /// The game sequence's seed (a dump's seed replaces a per-run one).
    pub game_seed: u32,
    pub emit: Option<Emit>,
    /// Timeline ControlTrack (ParticleControlPlayable): Some(local time) inside the clip, Some(None) outside.
    control: Option<Option<f64>>,
    gate_events: Option<Vec<(f64, bool)>>,
    /// An animated simulationSpeed: the sample step and the speed's integral at each sample.
    speed_profile: Option<(f64, Vec<f64>)>,
    link: Option<i64>,
    /// Only drawn systems update.
    pub drawn: bool,
    /// An earlier system with the same tag and seed: when its simulation key and frame match, this system reuses its
    /// particles' local states (only the color and the placement are its own).
    twin_of: Option<usize>,
    /// The local states of this frame, kept when a twin reuses them.
    shared: Option<(SharedKey, Vec<(Alive, State)>)>,
    has_twins: bool,
    pub capacity: usize,
    /// The record size in vec4s: 2 for the plain billboards, 4 for the stretched, World-aligned and mesh ones;
    /// [`EXTRA_VEC4S`] more with the vertex-stream data.
    pub stride: u32,
    spawn_cache: HashMap<u64, ([f64; 3], [f64; 4], f64)>,
    /// An enabled TrailModule, output only when asked ([`ParticleScene::set_trails`]).
    pub trail: Option<Trail>,
    trails_on: bool,
    /// The records carry the vertex-stream data after the drawn part.
    pub stream_data: bool,
    limit_reported: bool,
}

/// The vertex-stream data after a record's drawn part: (world velocity, normalized age), (four per-particle randoms:
/// stand-ins of the StableRandom streams), (size x, y, z as drawn, 1 / start lifetime), (3D rotation radians — z the 2D
/// roll —, the texture-sheet frame + the fraction toward the next one).
pub const EXTRA_VEC4S: u32 = 4;

/// A ParticleSystemForceField in the scene. `own_node`: its node when it belongs to the scene's own prefab instance (an
/// influence list names those); `id`: the caller's identity across frames.
#[derive(Clone, Debug)]
pub struct FieldInstance {
    pub params: Rc<FieldParams>,
    pub world: Mat4,
    pub layer: u32,
    pub own_node: Option<u32>,
    pub id: u64,
}

/// The particle clock's pcref handoffs (all None / 0 in normal viewing).
#[derive(Clone, Debug, Default)]
pub struct ClockParams {
    /// The env systems' measured phase (ParticleSystem.time) minus the song time.
    pub particle_clock_offset: Option<f64>,
    /// One live particle's age (s) of a reference system at this song time.
    pub reference: Option<(String, f64)>,
    /// The song time the reference age belongs to: every frame then snaps the clock to the anchor's grid step (None: the
    /// time asked; a frame a few ms past the capture could round to the other step).
    pub reference_time: Option<f64>,
    /// The game shaders' clock minus the song time.
    pub shader_clock_offset: Option<f64>,
    /// How much further the level clock has run than the song since the run's first capture.
    pub harness_drift: f64,
}

/// Dumped reference particles of one system ([age, life, size, rotDeg], any order) and the run's seed.
#[derive(Clone, Debug)]
pub struct SeedRef {
    pub seed: Option<u32>,
    pub parts: Vec<[f64; 4]>,
}

/// A pcref capture run's frames: their song times and recorded Time.deltaTime (NaN where unrecorded), the crossing
/// frame's exact song time.
#[derive(Clone, Debug, Default)]
pub struct FrameTimes {
    pub times: Vec<f64>,
    pub dts: Vec<f64>,
    pub freeze: Option<f64>,
}

pub struct ParticleScene {
    pub systems: Vec<System>,
    streams: Rc<GameStreams>,
    pub clock: ClockParams,
    /// The replay's timeScale: game seconds = song seconds / it.
    time_scale: f64,
    harness: bool,
    tick_seed: Option<u32>,
    rng: u32,
    /// The default game random anchors applied.
    anchored: bool,
    by_node: HashMap<u32, Vec<usize>>,
    scratch: Vec<Alive>,
    born: Vec<(u64, f64, f64, f64)>,
    /// Set by [`ParticleScene::set_collision_world`].
    collisions: bool,
    hits: Vec<(f64, V3, V3)>,
    /// Diagnostics: when Some, every drawn particle of the next frames as (system, particle, state, world position).
    pub debug: Option<Vec<(usize, Alive, State, V3)>>,
    /// The frame's [`crate::trail`] records: system i's at `trail_ranges[i]` = (first vec4, trail count),
    /// [`TRAIL_STRIDE`] vec4s each.
    pub trail_out: Vec<[f32; 4]>,
    pub trail_ranges: Vec<(u32, u32)>,
    /// One system's Ribbon-mode particles this frame: (birth, world position, size, Color32, normalized age).
    ribbon: Vec<(f64, V3, f64, [u8; 4], f64)>,
    /// Systems that went past the viewer's limits, one line each, for the caller's log (it takes them).
    pub warnings: Vec<String>,
    /// The pose history's frames by (node, song time in [`HISTORY_STEP`]s), kept while in the systems' reach.
    history_cache: HashMap<(u32, i64), Option<SimFrame>>,
}

type SharedKey = (u64, [u64; 3], [u64; 4], (u32, i64, u64, String, Option<u32>, bool, bool));

fn shared_key(tau: f64, ctx: &Ctx, sim: &Sim) -> SharedKey {
    (tau.to_bits(), ctx.gravity_local.map(f64::to_bits), ctx.sys_rot.map(f64::to_bits), sim.twin_key())
}

fn f(v: &Value, d: f64) -> f64 {
    v.as_f64().unwrap_or(d)
}

fn srgb_to_linear(x: f64) -> f64 {
    if x <= 0.04045 {
        x / 12.92
    } else if x < 1.0 {
        ((x + 0.055) / 1.055).powf(2.4)
    } else {
        x.powf(2.2)
    }
}

/// A Unity world matrix as (position, rotation, lossy scale); a negative determinant flips x.
fn decompose(m: &Mat4) -> (V3, Q, V3) {
    let (s, r, t) = m.to_scale_rotation_translation();
    ([t.x as f64, t.y as f64, t.z as f64], [r.x as f64, r.y as f64, r.z as f64, r.w as f64], [s.x as f64, s.y as f64, s.z as f64])
}

impl ParticleScene {
    /// `harness`: a pcref render (per-run seeds take a fixed stand-in); `session_seed` stands in for the per-run randoms
    /// otherwise (Environment.TickCount, autoRandomSeed).
    pub fn new(nodes: &[NodeView], harness: bool, session_seed: u32) -> ParticleScene {
        let mut scene = ParticleScene {
            systems: Vec::new(),
            streams: Rc::new(GameStreams::default()),
            clock: ClockParams::default(),
            time_scale: 1.0,
            harness,
            tick_seed: None,
            rng: session_seed | 1,
            anchored: false,
            by_node: HashMap::new(),
            scratch: Vec::new(),
            born: Vec::new(),
            collisions: false,
            hits: Vec::new(),
            debug: None,
            trail_out: Vec::new(),
            trail_ranges: Vec::new(),
            ribbon: Vec::new(),
            warnings: Vec::new(),
            history_cache: HashMap::new(),
        };
        // prefab source subtrees (spawner templates) never simulate
        let mut prefab = vec![false; nodes.len()];
        for i in 0..nodes.len() {
            let mut n = Some(i as u32);
            while let Some(k) = n {
                if nodes[k as usize].extras["prefabRoot"].as_bool() == Some(true) {
                    prefab[i] = true;
                    break;
                }
                n = nodes[k as usize].parent;
            }
        }
        let path_of = |i: usize| {
            let mut parts = Vec::new();
            let mut n = Some(i as u32);
            while let Some(k) = n {
                parts.push(nodes[k as usize].name);
                n = nodes[k as usize].parent;
            }
            parts.reverse();
            parts.join("/")
        };
        let mut by_link: HashMap<i64, usize> = HashMap::new();
        for (i, n) in nodes.iter().enumerate() {
            let tag = &n.extras["psys"];
            if !tag["modules"].is_object() || prefab[i] {
                continue;
            }
            let s = scene.make_system(i as u32, n.name, path_of(i), tag, n.extras["layer"].as_u64().unwrap_or(0) as u32);
            if let Some(l) = s.link {
                by_link.insert(l, scene.systems.len());
            }
            scene.systems.push(s);
        }
        // ParticleSystemEmitEventEffect: one simulation per effect tag; the instances are its clocks
        for (i, n) in nodes.iter().enumerate() {
            let Some(em) = n.extras["psysEmit"].as_array() else { continue };
            if prefab[i] {
                continue;
            }
            for (index, t) in em.iter().enumerate() {
                if !t["psys"]["modules"].is_object() {
                    continue;
                }
                // every spawned instance plays from its own start (the prefab ships playOnAwake off)
                let mut tag = t["psys"].clone();
                tag["playOnAwake"] = Value::Bool(true);
                let mut s = scene.make_system(i as u32, n.name, path_of(i), &tag, t["layer"].as_u64().unwrap_or(0) as u32);
                s.emit = Some(Emit { event_type: t["eventType"].as_i64().unwrap_or(-1) as i32, max_spawned: t["maxSpawned"].as_u64().unwrap_or(1).max(1) as usize, index, starts: Vec::new() });
                scene.systems.push(s);
            }
        }
        // sub-emitters: the child simulates per parent particle (SubModule.subEmitters[].link = the child tag's link)
        let mut links = Vec::new();
        for (si, s) in scene.systems.iter().enumerate() {
            let sub = &nodes[s.node as usize].extras["psys"]["modules"]["SubModule"];
            if s.emit.is_some() {
                continue;
            }
            for e in sub["subEmitters"].as_array().into_iter().flatten() {
                if let Some(&child) = e["link"].as_i64().and_then(|l| by_link.get(&l)) {
                    if child != si {
                        links.push((child, si, e.clone()));
                    }
                }
            }
        }
        for (child, parent, e) in links {
            let c = &mut scene.systems[child];
            c.sim.attach_to_parent(&e);
            c.parent = Some(parent);
            c.inherit_color = (e["properties"].as_i64().unwrap_or(0) & 1) != 0;
        }
        // capacities once the graph is complete (a sub-emitter's depends on its parent)
        for i in 0..scene.systems.len() {
            let cap = scene.capacity_of(i).clamp(1, MAX_CAPACITY);
            scene.systems[i].capacity = cap;
        }
        for (i, s) in scene.systems.iter().enumerate() {
            scene.by_node.entry(s.node).or_default().push(i);
        }
        // twins: plain systems (no parent, no event spawns, no sub-emitter children) of one tag and seed
        let plain = |s: &System| s.parent.is_none() && s.emit.is_none();
        let children: Vec<usize> = scene.systems.iter().filter_map(|s| s.parent).collect();
        for i in 0..scene.systems.len() {
            if !plain(&scene.systems[i]) || children.contains(&i) {
                continue;
            }
            let tag_i = &nodes[scene.systems[i].node as usize].extras["psys"];
            let twin = (0..i).find(|&j| {
                let sj = &scene.systems[j];
                plain(sj) && sj.twin_of.is_none() && !children.contains(&j) && sj.game_seed == scene.systems[i].game_seed && &nodes[sj.node as usize].extras["psys"] == tag_i
            });
            if let Some(j) = twin {
                scene.systems[i].twin_of = Some(j);
                scene.systems[j].has_twins = true;
            }
        }
        scene
    }

    fn next_random(&mut self) -> u32 {
        // xorshift32: a stand-in for a per-run random (any value is a valid game outcome)
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }

    fn make_system(&mut self, node: u32, name: &str, path: String, tag: &Value, layer: u32) -> System {
        let r = &tag["renderer"];
        // SetParticleSystemSeed: _useRandom (Environment.TickCount, shared by every system started in the same frame) or
        // its fixed _seed; else the serialized randomSeed (autoRandomSeed: per run). The per-run ones are drawn per load
        // like the game's; a pcref render keeps a known stand-in until its dump names the run's seed.
        let ss = &tag["seedScript"];
        let (seed, fixed) = if ss.is_object() && ss["enabled"].as_bool() != Some(false) {
            let use_random = ss["useRandom"].as_bool().unwrap_or(false);
            if use_random && self.tick_seed.is_none() {
                let v = if self.harness { HARNESS_SEED } else { self.next_random() };
                self.tick_seed = Some(v);
            }
            (if use_random { self.tick_seed.unwrap() } else { ss["seed"].as_f64().unwrap_or(0.0) as i64 as u32 }, !use_random)
        } else if tag["autoRandomSeed"].as_bool() != Some(true) {
            (tag["randomSeed"].as_f64().unwrap_or(0.0) as i64 as u32, true)
        } else {
            (if self.harness { HARNESS_SEED } else { self.next_random() }, false)
        };
        // systems with the same seed and settings draw identical layouts in the game too: nothing is mixed in
        let mut sim = Sim::new(tag, seed ^ seed_from_string("psys"), self.streams.clone());
        // a fixed-seed burst draws one layout in every instance
        if fixed {
            sim.set_game_burst(Some(seed));
        }
        let pv = r["m_Pivot"].as_array();
        let uv = &tag["modules"]["UVModule"];
        let render = RenderInfo {
            mode: r["m_RenderMode"].as_i64().unwrap_or(0),
            align: r["m_RenderAlignment"].as_i64().unwrap_or(0),
            material: r["materials"][0].as_str().map(str::to_string),
            mesh: r["meshes"][0].as_str().map(str::to_string),
            enabled: r["m_Enabled"].as_bool() != Some(false),
            min_size: f(&r["m_MinParticleSize"], 0.0) as f32,
            max_size: f(&r["m_MaxParticleSize"], 0.5) as f32,
            length_scale: f(&r["m_LengthScale"], 2.0) as f32,
            velocity_scale: f(&r["m_VelocityScale"], 0.0) as f32,
            pivot: [0, 1, 2].map(|i| pv.and_then(|a| a.get(i)).and_then(Value::as_f64).unwrap_or(0.0) as f32),
            sorting_order: r["m_SortingOrder"].as_i64().unwrap_or(0),
            apply_color_space: r["m_ApplyActiveColorSpace"].as_bool().unwrap_or(false),
            layer,
            prepass_only: tag["bg"].is_object() && tag["bg"]["keep"].as_bool() != Some(true),
            tiles: if uv.is_object() { [uv["tilesX"].as_i64().unwrap_or(1).max(1), uv["tilesY"].as_i64().unwrap_or(1).max(1)] } else { [1, 1] },
            custom_streams: (r["m_UseCustomVertexStreams"].as_bool() == Some(true) || r["m_UseCustomVertexStreams"].as_i64().is_some_and(|v| v != 0))
                .then(|| r["m_VertexStreams"].as_array().map(|a| a.iter().filter_map(Value::as_u64).map(|v| v as u8).collect()).unwrap_or_default()),
        };
        let stride = if (render.mode == 0 && render.align != 1) || render.mode == 2 || render.mode == 3 { 2 } else { 4 };
        System {
            node,
            name: name.to_string(),
            path,
            sim,
            render,
            parent: None,
            inherit_color: false,
            game_seed: seed,
            emit: None,
            control: None,
            gate_events: None,
            speed_profile: None,
            link: tag["link"].as_i64(),
            drawn: false,
            twin_of: None,
            shared: None,
            has_twins: false,
            capacity: 1,
            stride,
            spawn_cache: HashMap::new(),
            trail: Trail::parse(&tag["modules"]["TrailModule"]),
            trails_on: false,
            stream_data: false,
            limit_reported: false,
        }
    }

    /// Live-particle bound: maxParticles, or fewer when rate·lifetime can't reach it.
    fn capacity_of(&self, i: usize) -> usize {
        let s = &self.systems[i];
        let sim = &s.sim;
        let mut n = sim.max_particles;
        if !sim.cap_binds && sim.emits && sim.rate_const > 0.0 {
            let mut per_parent = (sim.rate_const * (sim.life_max + 0.1)).ceil() as usize + 2 + sim.burst_per_loop as usize;
            if let Some(p) = s.parent {
                let p = &self.systems[p].sim;
                per_parent *= (if p.cap_binds { p.max_particles } else { (p.rate_const * (p.life_max + 0.1)).ceil() as usize + 2 }).max(1);
            }
            n = n.min(per_parent);
        }
        match &s.emit {
            Some(e) => n * e.max_spawned,
            None => n,
        }
    }

    pub fn systems_of(&self, node: u32) -> &[usize] {
        self.by_node.get(&node).map_or(&[], |v| v.as_slice())
    }

    /// The replay's timeScale (game seconds = song seconds / it): re-maps the gates.
    pub fn set_time_scale(&mut self, ts: f64) {
        if ts > 0.0 && ts != self.time_scale {
            self.time_scale = ts;
            for i in 0..self.systems.len() {
                self.apply_gate(i);
            }
        }
    }

    /// ParticleSystemLightWithId[s] / ParticleSystemEventEffect: main.startColor AND every live particle's startColor
    /// (the 8-bit Color32 the particles carry from now on).
    pub fn set_start_color(&mut self, node: u32, c: [f32; 4]) {
        let q = |v: f32| (v.clamp(0.0, 1.0) as f64 * 255.0 + 0.5).floor() as u8;
        for &i in self.by_node.get(&node).into_iter().flatten() {
            if self.systems[i].emit.is_none() {
                self.systems[i].sim.driven = Some([q(c[0]), q(c[1]), q(c[2]), q(c[3])]);
            }
        }
    }

    /// ParticleSystemContinuousEventEffect: [(songTime, play)] → emission segments in the system clock.
    pub fn set_emission_gate(&mut self, node: u32, events: Vec<(f64, bool)>) {
        for i in self.by_node.get(&node).cloned().unwrap_or_default() {
            if self.systems[i].emit.is_none() {
                self.systems[i].gate_events = Some(events.clone());
                self.apply_gate(i);
            }
        }
    }

    /// ComputePrewarmStartParameters with the SubModule on: the prewarm lasts the start lifetime's maximum plus the longest
    /// chain of the children's maximum lifetimes (CalculateSubEmitterMaximumLifeTime). Opt-in (Vivify prefabs); call it
    /// before gates and speed profiles.
    pub fn set_subemitter_prewarm(&mut self) {
        for i in 0..self.systems.len() {
            if self.systems[i].sim.prewarm && self.systems[i].parent.is_none() {
                let chain = self.child_life_chain(i, 0);
                if chain > 0.0 {
                    let s = &mut self.systems[i].sim;
                    s.prewarm_span = s.life_max + chain;
                }
            }
        }
    }

    /// [`Sim::set_noise_stepped`] (opt-in: Vivify prefabs), after set_subemitter_prewarm.
    pub fn set_noise_stepped(&mut self, on: bool) {
        for s in self.systems.iter_mut() {
            s.sim.set_noise_stepped(on);
        }
    }

    /// The longest maximum-lifetime chain below system i's sub-emitters.
    fn child_life_chain(&self, i: usize, depth: usize) -> f64 {
        if depth > 8 {
            return 0.0;
        }
        (0..self.systems.len()).filter(|&c| c != i && self.systems[c].parent == Some(i)).map(|c| self.systems[c].sim.life_max + self.child_life_chain(c, depth + 1)).fold(0.0, f64::max)
    }

    /// Death sub-emitters emit (opt-in: Vivify prefabs).
    pub fn set_death_subemitters(&mut self, on: bool) {
        for s in self.systems.iter_mut() {
            s.sim.death_subs = on;
        }
    }

    /// VelocityModule orbital / radial velocity applied (opt-in: Vivify prefabs).
    pub fn set_orbital(&mut self, on: bool) {
        for s in self.systems.iter_mut() {
            s.sim.orbital_on = on;
        }
    }

    /// The ParticleSystemForceFields active this frame (every prefab instance's, `own_node` set for this scene's own
    /// nodes): each ExternalForcesModule gets the ones its filter selects. Without a call no field acts.
    pub fn set_force_fields(&mut self, fields: &[FieldInstance]) {
        for s in self.systems.iter_mut() {
            let Some(ext) = &s.sim.externals else { continue };
            let mut acting = Vec::new();
            let mut ids = Vec::new();
            for f in fields.iter().filter(|f| f.params.acts() && ext.selects(f.layer, f.own_node)) {
                let world = Affine::from_cols(&f.world.to_cols_array_2d());
                let Some(inv) = world.inverse() else { continue };
                acting.push(ActingField { params: f.params.clone(), world, inv });
                ids.push(f.id);
            }
            s.sim.set_fields(acting, ids);
        }
    }

    /// The frame's collision world for the World-type CollisionModules; turns the Planes type on too (its planes are the
    /// scene's own nodes). Without a call nothing collides.
    pub fn set_collision_world(&mut self, world: Option<Rc<CollisionWorld>>) {
        self.collisions = true;
        for s in self.systems.iter_mut() {
            s.sim.set_collision_world(world.clone());
        }
    }

    /// System i's collision frame and, for the Planes type, its planes in the system's state frame.
    fn prepare_collisions(&mut self, i: usize, ctx: &Ctx, pose: &dyn Fn(u32) -> NodePose) {
        if !self.collisions {
            return;
        }
        let sim = &mut self.systems[i].sim;
        let Some(c) = &sim.collision else { return };
        if !c.world {
            let nodes = c.planes.clone();
            let mut planes = Vec::with_capacity(nodes.len());
            for &n in &nodes {
                let m = pose(n).world;
                let (p, up) = (m.w_axis.truncate(), m.y_axis.truncate());
                let nl = ctx.normal_to_frame(&[up.x as f64, up.y as f64, up.z as f64]);
                let pl = ctx.point_to_frame(&[p.x as f64, p.y as f64, p.z as f64]);
                planes.push(Plane { n: nl, d: -(nl[0] * pl[0] + nl[1] * pl[1] + nl[2] * pl[2]) });
            }
            sim.set_planes(planes, nodes.iter().map(|&n| n as u64).collect());
        }
        sim.set_collision_frame(*ctx);
    }

    /// An emission gate in a controlled system's own time (an Animator driving EmissionModule.rateOverTime):
    /// [(local time, play)] sorted; before the first event the system plays from its start.
    pub fn set_emission_gate_local(&mut self, node: u32, events: &[(f64, bool)]) {
        for i in self.by_node.get(&node).cloned().unwrap_or_default() {
            let pre = self.systems[i].sim.prewarm_span;
            let mapped: Vec<(f64, bool)> = events.iter().map(|&(t, p)| (t + pre, p)).collect();
            self.systems[i].sim.set_gate(&mapped);
        }
    }

    /// An Animator-driven main.simulationSpeed: `speeds[i]` = the speed at `i * step` seconds of the controlling clock,
    /// integrated into the system's own time ([`ParticleScene::speed_clock`]).
    pub fn set_speed_profile(&mut self, node: u32, step: f64, speeds: &[f64]) {
        let mut prefix = Vec::with_capacity(speeds.len());
        let mut acc = 0.0;
        for (i, &v) in speeds.iter().enumerate() {
            if i > 0 {
                acc += 0.5 * (speeds[i - 1] + v) * step;
            }
            prefix.push(acc);
        }
        for i in self.by_node.get(&node).cloned().unwrap_or_default() {
            self.systems[i].speed_profile = (!prefix.is_empty() && step > 0.0).then(|| (step, prefix.clone()));
        }
    }

    /// An Animator-driven ForceModule: `forces[i]` = its x / y / z at `i * step` seconds of the controlling clock, in
    /// place of the module's constants; [`ParticleScene::set_force_origin`] places the system's clock on it.
    pub fn set_force_profile(&mut self, node: u32, step: f64, forces: &[[f64; 3]]) {
        for i in self.by_node.get(&node).cloned().unwrap_or_default() {
            self.systems[i].sim.force_profile = crate::sim::ForceProfile::new(step, forces.to_vec());
        }
    }

    /// The controlling clock's time at `node`'s system clock zero (its activation).
    pub fn set_force_origin(&mut self, node: u32, origin: f64) {
        for &i in self.by_node.get(&node).into_iter().flatten() {
            self.systems[i].sim.force_origin = origin;
        }
    }

    /// The system time of `node`'s system under its speed profile from controlling time `since` to `local`: the
    /// speed's integral over [since, local] (the last sample's speed past the profile's end), None without a profile.
    pub fn speed_clock(&self, node: u32, local: f64, since: f64) -> Option<f64> {
        let &i = self.by_node.get(&node)?.first()?;
        let (step, p) = self.systems[i].speed_profile.as_ref()?;
        let at = |t: f64| -> f64 {
            let x = (t / step).max(0.0);
            let j = x.floor() as usize;
            if j + 1 >= p.len() {
                let n = p.len() - 1;
                let last = if n > 0 { (p[n] - p[n - 1]) / step } else { 0.0 };
                return p[n] + last * (x - n as f64) * step;
            }
            p[j] + (p[j + 1] - p[j]) * (x - j as f64)
        };
        Some((at(local) - at(since)).max(0.0))
    }

    /// The gate's song times in the system clock (song time / timeScale + offset).
    fn apply_gate(&mut self, i: usize) {
        let Some(ev) = self.systems[i].gate_events.clone() else { return };
        let off = self.clock_offset(None);
        let pre = self.systems[i].sim.prewarm_span;
        let ts = self.time_scale;
        let mapped: Vec<(f64, bool)> = ev.iter().map(|&(t, p)| (t / ts + off + pre, p)).collect();
        self.systems[i].sim.set_gate(&mapped);
    }

    /// Timeline ControlTrack (ParticleControlPlayable): the system is simulated at `local` seconds after its restart (it
    /// plays as if playOnAwake), or shows nothing (None: before the clip, the graph's Initialize stops and clears it).
    pub fn set_control_time(&mut self, node: u32, local: Option<f64>) {
        for &i in self.by_node.get(&node).into_iter().flatten() {
            let s = &mut self.systems[i];
            if s.control.is_none() {
                s.sim.play_on_awake = true;
            }
            s.control = Some(local);
        }
    }

    /// The song times of the events that spawn an instance of the `index`-th emit system on `node`.
    pub fn set_emit_events(&mut self, node: u32, index: usize, times: &[f64]) {
        for &i in self.by_node.get(&node).into_iter().flatten() {
            if let Some(e) = &mut self.systems[i].emit {
                if e.index == index {
                    let mut s: Vec<f64> = times.iter().copied().take(e.max_spawned).collect();
                    s.sort_by(|a, b| a.total_cmp(b));
                    e.starts = s;
                }
            }
        }
    }

    fn find_named(&self, name: &str, rate_only: bool) -> Option<usize> {
        self.systems.iter().position(|s| s.name == name && s.parent.is_none() && s.emit.is_none() && (!rate_only || s.sim.rate_const > 0.0))
    }

    /// Particle clock = song time / timeScale + this offset. With a reference particle the offset moves to the nearest
    /// value that puts that system's emission grid (startDelay + k/rate) exactly that age behind the clock; with neither
    /// the default anchor phases it the same way.
    pub fn clock_offset(&self, song_time: Option<f64>) -> f64 {
        let c = &self.clock;
        let base = match c.particle_clock_offset {
            Some(b) => b,
            None => {
                if c.reference.is_none() && c.shader_clock_offset.is_none() {
                    return self.anchored_offset(ENV_SCENE_LEAD);
                }
                let base = c.shader_clock_offset.unwrap_or(0.0);
                if c.reference.is_none() {
                    return self.anchored_offset(base);
                }
                base
            }
        };
        let (Some((name, age)), Some(t)) = (&c.reference, c.reference_time.or(song_time)) else { return base };
        let Some(i) = self.find_named(name, true) else { return base };
        let s = &self.systems[i].sim;
        let step = 1.0 / s.rate_const;
        let off0 = age + s.start_delay - t / self.time_scale - s.prewarm_span;
        off0 + ((base - off0) / step + 0.5).floor() * step
    }

    /// The particle clock offset nearest `base` that puts the default-anchor system's emission grid on the scene's Play
    /// (its phase against the song is nearly fixed while the shader clock's lead varies per run).
    fn anchored_offset(&self, base: f64) -> f64 {
        let Some(i) = self.find_named(ANCHOR_SYSTEM, true) else { return base };
        let step = 1.0 / self.systems[i].sim.rate_const;
        let off0 = -self.scene_play_song();
        off0 + ((base - off0) / step + 0.5).floor() * step
    }

    /// Song time of the env systems' Play at this capture (the harness drift moves it earlier per freeze).
    fn scene_play_song(&self) -> f64 {
        SCENE_PLAY_SONG - self.clock.harness_drift
    }

    /// The game's random sequence for every eligible rate-emitted system (seed: the fixed or serialized one, the run's
    /// from `seeds`, else a stand-in). A clock phased away from the Play shifts the rate grid's stream indices by whole
    /// steps (init_offset). With dumped reference particles the anchor solves the system's true time and stream jumps. A
    /// rate over 30/s batches on the frames' timing: it takes the sequence only with the run's frames and a dump that
    /// anchors on them. Returns a log line per anchored system.
    pub fn setup_game_random(&mut self, song_time: f64, seeds: Option<&HashMap<String, SeedRef>>, frames: Option<&FrameTimes>) -> Vec<String> {
        let mut log = Vec::new();
        let off = self.clock_offset(Some(song_time));
        let play = -self.scene_play_song();
        for i in 0..self.systems.len() {
            let s = &self.systems[i];
            if s.parent.is_some() || s.emit.is_some() || s.control.is_some() {
                continue;
            }
            // same-named systems (dragons2's lanes) with one seed draw the same layout: one dumped reference serves them all
            let r = seeds.and_then(|m| m.get(&s.path)).filter(|r| !r.parts.is_empty()).cloned();
            let ages = if s.sim.fast_candidate() && r.is_some() { frames.and_then(|f| self.frame_ages(i, song_time, f)) } else { None };
            let s = &mut self.systems[i];
            s.sim.fast_anchored = ages.is_some();
            if !s.sim.game_eligible() {
                continue;
            }
            let seed = r.as_ref().and_then(|r| r.seed).unwrap_or(s.game_seed);
            let rate = s.sim.rate_const;
            let init_offset = ((play - off) * rate + 0.5).floor() as i64;
            s.sim.set_game_random(Some((seed, init_offset)));
            if let Some(r) = r {
                s.sim.set_game_random(Some((seed, 0)));
                let mut parts = r.parts.clone();
                parts.sort_by(|a, b| a[0].total_cmp(&b[0]));
                let tau = song_time / self.time_scale + off + s.sim.prewarm_span;
                let win = (240.0 * rate).ceil() as i64 + 64;
                let a = match &ages {
                    Some((ages, proof)) => s.sim.game_anchor_frames(&parts, tau, win, ages, *proof),
                    None => s.sim.game_anchor(&parts, tau, win),
                };
                if a.is_none() && ages.is_some() {
                    // not shown on this run's frames: hashed
                    s.sim.set_game_random(None);
                    s.sim.fast_anchored = false;
                } else if a.is_none() {
                    s.sim.set_game_random(Some((seed, init_offset)));
                }
                log.push(format!(
                    "{}: game sequence seed {seed}, {}, {} reference particle(s)",
                    s.path,
                    match a {
                        Some(i) => format!("emission {i}, time shift {:.3} s, jumps {:?}", s.sim.tau_shift, s.sim.game.as_ref().and_then(|g| g.jumps.clone())),
                        None => "no anchor".into(),
                    },
                    parts.len()
                ));
            }
        }
        self.anchored = true;
        log
    }

    /// Comparison-only (bsr-shot's pcref renders): a controlled system's game random sequence from a freeze dump: Some((the
    /// dumped randomSeed, the system's control clock at the dump, its listed particles)) anchors it
    /// ([`Sim::anchor_dump`]); None puts it back on the hashed draws. Returns a log line.
    pub fn anchor_dump(&mut self, i: usize, dump: Option<(u32, f64, &[crate::sim::DumpParticle])>) -> String {
        let s = &mut self.systems[i];
        let Some((seed, clock, parts)) = dump else {
            s.sim.set_game_random(None);
            return format!("{}: hashed draws", s.path);
        };
        let tau = clock + s.sim.prewarm_span;
        match s.sim.anchor_dump(seed, tau, parts) {
            Ok(l) => format!("{}: {l}", s.path),
            Err(e) => format!("{}: hashed draws ({e})", s.path),
        }
    }

    /// The run's frames back from the capture as particle ages: ages[j] = the age of the end of the j-th frame back
    /// (ages[0] = 0: the crossing frame's full Time.deltaTime counts), over the system's lifetime. The recorded deltaTime
    /// where it exists, the song step / timeScale before it; the proof age = where the recorded ones end.
    fn frame_ages(&self, i: usize, song_time: f64, ft: &FrameTimes) -> Option<(Vec<f64>, f64)> {
        let f = &ft.times;
        if f.len() < 2 {
            return None;
        }
        let t = ft.freeze.unwrap_or(song_time);
        let lo = f.partition_point(|&x| x < t);
        let life_max = self.systems[i].sim.life_max;
        let mut ages = vec![0.0];
        let (mut a, mut proof, mut exact) = (0.0, 0.0, true);
        let mut k = lo.min(f.len() - 1);
        while k >= 1 && a < life_max + 1.0 {
            let dt = ft.dts.get(k).copied().unwrap_or(f64::NAN);
            exact = exact && dt.is_finite();
            a += if dt.is_finite() { dt } else { (f[k] - f[k - 1]) / self.time_scale };
            ages.push(a);
            if exact {
                proof = a;
            }
            k -= 1;
        }
        Some((ages, proof))
    }

    pub fn set_drawn(&mut self, i: usize, drawn: bool) {
        self.systems[i].drawn = drawn;
    }

    /// Outputs system i's trails ([`ParticleScene::trail_out`]) when it has an enabled TrailModule.
    pub fn set_trails(&mut self, i: usize, on: bool) {
        let s = &mut self.systems[i];
        s.trails_on = on && s.trail.is_some();
    }

    /// Appends the vertex-stream data ([`EXTRA_VEC4S`]) to system i's records (a renderer with custom vertex streams).
    pub fn set_stream_data(&mut self, i: usize, on: bool) {
        let s = &mut self.systems[i];
        if s.stream_data != on {
            s.stream_data = on;
            s.stride = if on { s.stride + EXTRA_VEC4S } else { s.stride - EXTRA_VEC4S };
        }
    }

    /// One frame at `song_time`: every drawn, visible system's live particles as records appended to `out` (system i's at
    /// `ranges[i]` = (first vec4 of `out`, particle count), `stride` vec4s each). `pose(node)` = the node's pose now.
    pub fn frame(&mut self, song_time: f64, pose: &dyn Fn(u32) -> NodePose, out: &mut Vec<[f32; 4]>, ranges: &mut Vec<(u32, u32)>) {
        self.frame_history(song_time, pose, None, out, ranges);
    }

    /// [`ParticleScene::frame`] with a pose [`History`]; a TrailModule with dieWithParticles off then keeps a dead
    /// particle's trail until it expires. The systems' clock is taken to run with the song (a particle of age a was born
    /// at song time - a).
    pub fn frame_history(&mut self, song_time: f64, pose: &dyn Fn(u32) -> NodePose, history: Option<History>, out: &mut Vec<[f32; 4]>, ranges: &mut Vec<(u32, u32)>) {
        if history.is_some() {
            // the history reaches back a particle's life (and a dead one's trail)
            let reach: f64 = self.systems.iter().filter(|s| s.drawn).map(|s| s.sim.life_max + s.trail.as_ref().map_or(0.0, |t| t.max_duration(s.sim.life_max))).fold(0.0, f64::max);
            let oldest = ((song_time - reach - 1.0) / HISTORY_STEP).floor() as i64;
            let newest = (song_time / HISTORY_STEP).ceil() as i64 + 1;
            self.history_cache.retain(|k, _| k.1 >= oldest && k.1 <= newest);
        }
        // the records append to `out` (the caller may keep a head in front of them)
        ranges.clear();
        ranges.resize(self.systems.len(), (0, 0));
        self.trail_out.clear();
        self.trail_ranges.clear();
        self.trail_ranges.resize(self.systems.len(), (0, 0));
        if self.systems.iter().any(|s| s.drawn) && !self.anchored {
            self.setup_game_random(song_time, None, None);
        }
        let clock = song_time / self.time_scale + self.clock_offset(Some(song_time));
        for i in 0..self.systems.len() {
            let s = &self.systems[i];
            if !s.drawn {
                continue;
            }
            let p = pose(s.node);
            if !p.visible {
                continue;
            }
            let first = out.len() as u32;
            let trail_first = self.trail_out.len() as u32;
            match s.control {
                Some(None) => continue,
                Some(Some(local)) => self.update_system(i, local, &p, pose, out, song_time, history),
                // event-spawned instances run on the song clock
                None => self.update_system(i, if s.emit.is_some() { song_time } else { clock }, &p, pose, out, song_time, history),
            }
            ranges[i] = (first, (out.len() as u32 - first) / self.systems[i].stride);
            self.trail_ranges[i] = (trail_first, (self.trail_out.len() as u32 - trail_first) / TRAIL_STRIDE);
            let s = &mut self.systems[i];
            if let (Some(why), false) = (&s.sim.over_limit, s.limit_reported) {
                s.limit_reported = true;
                self.warnings.push(format!("particle system {}: {why}; not drawn", s.path));
            }
        }
    }

    /// The simulation frame of a system node: position, rotation, the scaling mode's scale, gravity in its local frame.
    fn frame_of(&self, i: usize, p: &NodePose) -> SimFrame {
        let s = &self.systems[i];
        let (pos, rot, lossy) = decompose(&p.world);
        let local = [p.local_scale.x as f64, p.local_scale.y as f64, p.local_scale.z as f64];
        // Local: the system's own scale only; Hierarchy / Shape: lossy
        let sc = if s.sim.scaling == 1 { local } else { lossy };
        let scale_size = if s.sim.scaling == 2 { [1.0; 3] } else { sc };
        // Physics.gravity in the simulation's local frame
        let mut g = [0.0, -GRAVITY, 0.0];
        quat_rotate(&quat_conj(&rot), &mut g);
        for a in 0..3 {
            g[a] /= if sc[a] != 0.0 { sc[a] } else { 1.0 };
        }
        (pos, rot, sc, scale_size, Ctx { gravity_local: g, sys_rot: rot, sys_pos: pos, sys_scale: sc })
    }

    /// System i's simulation frame at an earlier song time `t` from the pose history (cached on its grid); None when
    /// the history has no pose then (the current frame stands in).
    fn frame_at(&mut self, i: usize, t: f64, history: History) -> Option<SimFrame> {
        let node = self.systems[i].node;
        let key = (node, (t / HISTORY_STEP).round() as i64);
        if let Some(f) = self.history_cache.get(&key) {
            return *f;
        }
        let f = history(node, key.1 as f64 * HISTORY_STEP).map(|p| self.frame_of(i, &p));
        self.history_cache.insert(key, f);
        f
    }

    #[allow(clippy::too_many_arguments)]
    fn update_system(&mut self, i: usize, clock: f64, p: &NodePose, pose: &dyn Fn(u32) -> NodePose, out: &mut Vec<[f32; 4]>, song: f64, history: Option<History>) {
        let data = self.systems[i].stream_data;
        let drawn_stride = self.systems[i].stride - if data { EXTRA_VEC4S } else { 0 };
        let push = |out: &mut Vec<[f32; 4]>, r: ParticleInstance| {
            out.push(r.a);
            out.push(r.b);
            if drawn_stride == 4 {
                out.push(r.c);
                out.push(r.d);
            }
        };
        // taken while this system's trails are written (put back by finish_trails)
        let trail = if self.systems[i].trails_on { self.systems[i].trail.take() } else { None };
        self.ribbon.clear();
        let owner = self.systems[i].parent.unwrap_or(i);
        let tau = clock + self.systems[owner].sim.prewarm_span + self.systems[owner].sim.tau_shift;
        let (pos, rot, sc, scale_size, ctx) = self.frame_of(i, p);
        self.prepare_collisions(i, &ctx, pose);
        let key = (self.systems[i].has_twins || self.systems[i].twin_of.is_some()).then(|| shared_key(tau, &ctx, &self.systems[i].sim));
        // a twin of a system simulated this frame with the same key: its local states, this system's color and placement
        // (not with a pose history: the placement is per particle there)
        if let (Some(j), Some(key), None) = (self.systems[i].twin_of, &key, history) {
            let taken = self.systems[j].shared.take();
            if let Some((_, states)) = taken.as_ref().filter(|(k2, _)| k2 == key) {
                let cap = self.systems[i].capacity;
                // the same start color override as the leader's: its colors as they are
                let same_color = self.systems[i].sim.driven == self.systems[j].sim.driven;
                for (a, st) in states.iter().take(cap) {
                    let c8 = if same_color { st.color8 } else { self.systems[i].sim.shade(st.start8, st.ol) };
                    let mut v = st.pos;
                    rotate_scale(&rot, &sc, &mut v);
                    let w = [pos[0] + v[0], pos[1] + v[1], pos[2] + v[2]];
                    push(out, self.write_particle(i, w, st, c8, &rot, &scale_size));
                    if data {
                        out.extend_from_slice(&self.stream_data_of(i, a, st, &rot, &scale_size));
                    }
                    if let Some(t) = &trail {
                        self.push_trail(i, t, a, st, c8, w, &rot, &sc, &scale_size, &ctx, song, None);
                    }
                    if let Some(d) = &mut self.debug {
                        let mut st = *st;
                        st.color8 = c8;
                        st.color = c8.map(|b| b as f64 / 255.0);
                        d.push((i, *a, st, w));
                    }
                }
                self.systems[j].shared = taken;
                self.finish_trails(i, trail, pos);
                return;
            }
            self.systems[j].shared = taken;
        }
        let keep = self.systems[i].has_twins;
        let mut shared = if keep { self.systems[i].shared.take().map(|s| s.1).unwrap_or_default() } else { Vec::new() };
        shared.clear();
        let mut alive = std::mem::take(&mut self.scratch);
        alive.clear();
        if let Some(e) = &self.systems[i].emit {
            // every spawned instance on its own clock: song time since its event (ParticleSystemEventController sets
            // simulationSpeed to the song speed); a finished one draws nothing
            let starts = e.starts.clone();
            let sim = &mut self.systems[i].sim;
            for &st in starts.iter().filter(|&&st| st <= clock) {
                let age = clock - st;
                if age <= sim.duration + sim.life_max {
                    sim.alive(age, &mut alive);
                }
            }
        } else if let Some(pi) = self.systems[i].parent {
            // sub-emitter child: per parent particle born within [tau − parentLifeMax − childLifeMax, tau]
            let mut born = std::mem::take(&mut self.born);
            born.clear();
            let from = tau - self.systems[pi].sim.life_max - self.systems[i].sim.life_max;
            // the parent's collisions (its deaths, its hits) step in its own frame
            if self.collisions {
                let pf = self.frame_of(pi, &pose(self.systems[pi].node));
                self.prepare_collisions(pi, &pf.4, pose);
            }
            self.systems[pi].sim.born_since(from, tau, &mut born);
            if self.systems[i].sim.sub_kind() == Some(1) {
                // a Collision sub-emitter: the parents' hits within the child's life (parent k, birth, life, hit age)
                let child_life = self.systems[i].sim.life_max;
                let mut events = Vec::new();
                let mut hits = std::mem::take(&mut self.hits);
                for &(pk, pb, pl, pd) in &born {
                    hits.clear();
                    self.systems[pi].sim.collision_hits(pk, pb, (tau - pb).min(pd), pl, &mut hits);
                    events.extend(hits.iter().filter(|h| pb + h.0 >= tau - child_life - 1e-6).map(|h| (pk, pb, pl, h.0)));
                }
                self.hits = hits;
                self.systems[i].sim.alive_collision(tau, &events, &mut alive);
            } else {
                self.systems[i].sim.alive_sub(tau, &born, &mut alive);
            }
            self.born = born;
        } else {
            // with a pose history, a TrailModule with dieWithParticles off keeps the trails of the particles dead for
            // less than its longest trail
            let grace = match (&trail, history) {
                (Some(t), Some(_)) if !t.die_with_particles && t.mode == 0 => t.max_duration(self.systems[i].sim.life_max),
                _ => 0.0,
            };
            self.systems[i].sim.alive_until(tau, grace, &mut alive);
        }
        let cap = self.systems[i].capacity;
        let parent_frame = self.systems[i].parent.map(|pi| {
            let pp = pose(self.systems[pi].node);
            self.frame_of(pi, &pp)
        });
        // World simulation space with a pose history: each particle in its system's frame at its birth
        let world_sim = history.is_some() && self.systems[i].sim.space == 1 && self.systems[i].parent.is_none();
        let mut n = 0;
        for a in alive.iter() {
            if n >= cap {
                break;
            }
            if a.age >= a.life {
                // a dead particle's lingering trail (dieWithParticles off)
                if let (Some(t), Some(h)) = (&trail, history) {
                    let st = self.systems[i].sim.state(a.k, a.birth, a.life, a.life, &ctx);
                    let fr = if world_sim { self.frame_at(i, song - a.age, h).unwrap_or((pos, rot, sc, scale_size, ctx)) } else { (pos, rot, sc, scale_size, ctx) };
                    let mut v = st.pos;
                    rotate_scale(&fr.1, &fr.2, &mut v);
                    let w = [fr.0[0] + v[0], fr.0[1] + v[1], fr.0[2] + v[2]];
                    self.push_trail(i, t, a, &st, st.color8, w, &fr.1, &fr.2, &fr.3, &fr.4, song, Some((h, world_sim)));
                }
                continue;
            }
            let birth_frame = if world_sim { history.and_then(|h| self.frame_at(i, song - a.age, h)) } else { None };
            let (pos, rot, sc, scale_size, mut ctx) = birth_frame.unwrap_or((pos, rot, sc, scale_size, ctx));
            // sub-emitter child: emitted where the parent particle was at the child's birth (world space) and, with
            // InheritColor, tinted by the parent's color then; cached per child. Its states (and the collisions' and
            // fields' world positions) are relative to that point.
            let spawn = if let (Some((pk, p_birth, p_life)), Some(pf)) = (a.parent, &parent_frame) {
                let pi = self.systems[i].parent.unwrap();
                let inherit = self.systems[i].inherit_color;
                let k = a.k;
                let cached = self.systems[i].spawn_cache.get(&k).copied();
                let (spos, scol) = if let Some(c) = cached {
                    (c.0, c.1)
                } else {
                    let pst = self.systems[pi].sim.state(pk, p_birth, a.birth - p_birth, p_life, &pf.4);
                    let mut pv = pst.pos;
                    rotate_scale(&pf.1, &pf.2, &mut pv);
                    let wp = [pf.0[0] + pv[0], pf.0[1] + pv[1], pf.0[2] + pv[2]];
                    let col = if inherit { pst.color } else { [1.0; 4] };
                    (wp, col)
                };
                self.systems[i].spawn_cache.insert(k, (spos, scol, clock));
                ctx.sys_pos = spos;
                // a Collision child's shape is turned along the parent's velocity after the hit (emission_frame)
                if self.systems[i].sim.sub_kind() == Some(1) {
                    let mut hits = std::mem::take(&mut self.hits);
                    hits.clear();
                    self.systems[pi].sim.collision_hits(pk, p_birth, a.birth - p_birth + 1e-6, p_life, &mut hits);
                    let hv = hits.iter().min_by(|x, y| (x.0 - (a.birth - p_birth)).abs().total_cmp(&(y.0 - (a.birth - p_birth)).abs())).map(|h| h.2);
                    self.hits = hits;
                    self.systems[i].sim.emit_rot = hv.and_then(|v| {
                        let mut vw = v;
                        rotate_scale(&pf.1, &pf.2, &mut vw);
                        emission_frame(&vw, &p.world, &rot)
                    });
                }
                // a child a collision killed is gone
                if self.collisions && self.systems[i].sim.collides() {
                    self.systems[i].sim.set_collision_frame(ctx);
                    if a.age >= self.systems[i].sim.kill_age(a.k, a.birth, a.age, a.life) {
                        self.systems[i].sim.emit_rot = None;
                        continue;
                    }
                }
                Some((spos, scol))
            } else {
                None
            };
            let mut st = self.systems[i].sim.state(a.k, a.birth, a.age, a.life, &ctx);
            self.systems[i].sim.emit_rot = None;
            let mut v = st.pos;
            rotate_scale(&rot, &sc, &mut v);
            let w = if let Some((spos, scol)) = spawn {
                for c in 0..4 {
                    st.color[c] *= scol[c];
                }
                [spos[0] + v[0], spos[1] + v[1], spos[2] + v[2]]
            } else {
                [pos[0] + v[0], pos[1] + v[1], pos[2] + v[2]]
            };
            push(out, self.write_particle(i, w, &st, st.color8, &rot, &scale_size));
            if data {
                out.extend_from_slice(&self.stream_data_of(i, a, &st, &rot, &scale_size));
            }
            if let Some(t) = &trail {
                let h = history.filter(|_| a.parent.is_none()).map(|h| (h, world_sim));
                self.push_trail(i, t, a, &st, st.color8, w, &rot, &sc, &scale_size, &ctx, song, h);
            }
            if let Some(d) = &mut self.debug {
                d.push((i, *a, st, w));
            }
            if keep {
                shared.push((*a, st));
            }
            n += 1;
        }
        if let (true, Some(key)) = (keep, key) {
            self.systems[i].shared = Some((key, shared));
        }
        self.finish_trails(i, trail, pos);
        let s = &mut self.systems[i];
        s.sim.prune(n);
        if s.spawn_cache.len() > 4 * s.capacity + 64 {
            s.spawn_cache.retain(|_, v| v.2 == clock);
        }
        self.scratch = alive;
    }

    /// The vertex color: the particle Color32; with applyActiveColorSpace its rgb linearized and stored as bytes again.
    fn packed_color(&self, i: usize, c8: [u8; 4]) -> u32 {
        if self.systems[i].render.apply_color_space {
            static LIN: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
            let lut = LIN.get_or_init(|| std::array::from_fn(|v| ((srgb_to_linear(v as f64 / 255.0).clamp(0.0, 1.0) * 255.0 + 0.5) as u32).min(255)));
            let lin = |v: u8| lut[v as usize];
            lin(c8[0]) | lin(c8[1]) << 8 | lin(c8[2]) << 16 | (c8[3] as u32) << 24
        } else {
            u32::from_le_bytes(c8)
        }
    }

    /// The uniform scaling-mode factor of the drawn size (Shape: none).
    fn size_scale(&self, i: usize, scale_size: &V3) -> f64 {
        if self.systems[i].sim.scaling == 2 {
            1.0
        } else {
            (scale_size[0] + scale_size[1] + scale_size[2]) / 3.0
        }
    }

    /// [`EXTRA_VEC4S`] of a particle.
    fn stream_data_of(&self, i: usize, a: &Alive, st: &State, rot: &Q, scale_size: &V3) -> [[f32; 4]; 4] {
        let s = &self.systems[i];
        let mut v = st.vel;
        quat_rotate(rot, &mut v);
        let x = if a.life > 0.0 { (a.age / a.life).min(1.0) } else { 0.0 };
        let r = |c: u32| rnd(s.sim.seed, a.k, ch::STREAM_RANDOM + c) as f32;
        let ss = self.size_scale(i, scale_size);
        let r3 = if st.has_3d { st.rot3 } else { [0.0, 0.0, st.rot] };
        let frame = if st.frame >= 0 { st.frame as f64 + st.frame_blend } else { 0.0 };
        [
            [v[0] as f32, v[1] as f32, v[2] as f32, x as f32],
            [r(0), r(1), r(2), r(3)],
            [(st.size[0] * ss) as f32, (st.size[1] * ss) as f32, (st.size[2] * ss) as f32, if a.life > 0.0 { (1.0 / a.life) as f32 } else { 0.0 }],
            [r3[0] as f32, r3[1] as f32, r3[2] as f32, frame as f32],
        ]
    }

    /// A PerParticle trail (its path over the trail's lifetime) into `trail_out`; a Ribbon-mode particle joins this
    /// frame's ribbon list. With a pose `history` ((the history, the system simulates in World space)): a long trail gets
    /// a point per minVertexDistance, a worldSpace trail of a Local-space system places each point by the system's frame
    /// at its time, and a dead particle (`a.age` past its life) keeps the part of its trail not yet expired.
    #[allow(clippy::too_many_arguments)]
    fn push_trail(&mut self, i: usize, t: &Trail, a: &Alive, st: &State, c8: [u8; 4], w: V3, rot: &Q, sc: &V3, scale_size: &V3, ctx: &Ctx, song: f64, history: Option<(History, bool)>) {
        let seed = self.systems[i].sim.seed;
        let x = if a.life > 0.0 { (a.age / a.life).min(1.0) } else { 0.0 };
        let size = st.size[0] * self.size_scale(i, scale_size);
        if t.mode == 1 {
            self.ribbon.push((a.birth, w, size, c8, x));
            return;
        }
        if t.ratio < 1.0 && rnd(seed, a.k, ch::TRAIL_RATIO) >= t.ratio {
            return;
        }
        let r = rnd(seed, a.k, ch::TRAIL);
        let duration = t.duration(a.life, x, r, size);
        // the trail's vertices: from the head (now, or the death) back to the oldest one not expired
        let (head, span) = if a.age < a.life { (a.age, duration.min(a.age)) } else { (a.life, a.life - (a.age - duration).max(0.0)) };
        if span.is_nan() || span <= 0.0 {
            return;
        }
        let pc = self.packed_color(i, c8).to_le_bytes().map(|b| b as f64 / 255.0);
        // the particle's frame now (a sub-emitter child's: its spawn point) places its earlier states
        let mut v0 = st.pos;
        rotate_scale(rot, sc, &mut v0);
        let base = [w[0] - v0[0], w[1] - v0[1], w[2] - v0[2]];
        let n = match history {
            Some(_) => {
                // a point per minVertexDistance of the path's length (from the particle's speed)
                let mut v = st.vel;
                rotate_scale(rot, sc, &mut v);
                let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() * span;
                let n = ((len / t.min_vertex_distance).ceil() as usize + 1).clamp(TRAIL_POINTS, TRAIL_POINTS_MAX);
                // a stepped path (orbit, force fields) turns between the points: a point per table step, as the game
                // drops a vertex per frame
                match self.systems[i].sim.path_step() {
                    Some(h) if h > 0.0 => n.max(((span / h).ceil() as usize + 1).min(TRAIL_POINTS_STEPPED)),
                    _ => n,
                }
            }
            None => TRAIL_POINTS,
        };
        let moving = history.filter(|&(_, world_sim)| t.world_space && !world_sim);
        let mut pts = Vec::with_capacity(n);
        for j in 0..n {
            let tj = j as f64 / (n - 1) as f64;
            let p = if j == 0 {
                w
            } else {
                let age = head - span * tj;
                let mut v = self.systems[i].sim.pos_at(a.k, a.birth, age, a.life, ctx);
                match moving.and_then(|(h, _)| self.frame_at(i, song - (a.age - age), h)) {
                    // a worldSpace trail of a Local-space system: the system's frame when the vertex was dropped
                    Some(f) => {
                        rotate_scale(&f.1, &f.2, &mut v);
                        [f.0[0] + v[0], f.0[1] + v[1], f.0[2] + v[2]]
                    }
                    None => {
                        rotate_scale(rot, sc, &mut v);
                        [base[0] + v[0], base[1] + v[1], base[2] + v[2]]
                    }
                }
            };
            let (wd, c) = t.point(tj, x, r, size, pc);
            pts.push((p, wd, c, tj));
        }
        push_chunked(&mut self.trail_out, &pts, t.texture_mode);
    }

    /// The end of a system's frame: its ribbons (the particles joined newest first, `ribbonCount` ribbons taking every
    /// n-th particle; attachRibbonsToTransform starts each at the system's position); the TrailModule back in its system.
    fn finish_trails(&mut self, i: usize, trail: Option<Trail>, pos: V3) {
        let Some(t) = trail else { return };
        if t.mode == 1 && !self.ribbon.is_empty() {
            let seed = self.systems[i].sim.seed;
            let r = rnd(seed, 0, ch::TRAIL);
            let mut parts = std::mem::take(&mut self.ribbon);
            parts.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut list = Vec::new();
            for ri in 0..t.ribbons {
                list.clear();
                for &(_, w, size, c8, x) in parts.iter().skip(ri).step_by(t.ribbons) {
                    let pc = self.packed_color(i, c8).to_le_bytes().map(|b| b as f64 / 255.0);
                    list.push((w, size, pc, x));
                }
                if t.attach_to_transform {
                    if let Some(&(_, size, pc, x)) = list.first() {
                        list.insert(0, (pos, size, pc, x));
                    }
                }
                let m = list.len();
                if m < 2 {
                    continue;
                }
                let pts: Vec<([f64; 3], f64, [f64; 4], f64)> = list
                    .iter()
                    .enumerate()
                    .map(|(j, &(w, size, pc, x))| {
                        let tj = j as f64 / (m - 1) as f64;
                        let (wd, c) = t.point(tj, x, r, size, pc);
                        (w, wd, c, tj)
                    })
                    .collect();
                push_chunked(&mut self.trail_out, &pts, t.texture_mode);
            }
            self.ribbon = parts;
        }
        self.systems[i].trail = Some(t);
    }

    fn write_particle(&self, i: usize, w: V3, st: &State, c8: [u8; 4], rot: &Q, scale_size: &V3) -> ParticleInstance {
        let s = &self.systems[i];
        let r = &s.render;
        let packed = self.packed_color(i, c8);
        let ss = self.size_scale(i, scale_size);
        let (sx, sy) = (st.size[0] * ss, st.size[1] * ss);
        let a = [w[0] as f32, w[1] as f32, w[2] as f32, f32::from_bits(packed)];
        let frame = st.frame as f32;
        if r.mode == 4 {
            return self.mesh_particle(i, a, st, rot, scale_size, sx, frame);
        }
        let mut c = [0.0f32; 4];
        let mut d = [0.0f32; 4];
        if r.mode == 1 {
            // Stretched: the velocity in world space (rotated, not scaled)
            let mut v = st.vel;
            quat_rotate(rot, &mut v);
            c = [v[0] as f32, v[1] as f32, v[2] as f32, 0.0];
        } else if r.mode == 0 && r.align == 1 {
            // World alignment: the world axes × the particle's rotation (rotation3D, or align-to-direction looking along
            // the emission direction), else world XY facing −Z
            let q = if st.has_3d {
                quat_from_euler_deg([st.rot3[0].to_degrees(), st.rot3[1].to_degrees(), 0.0])
            } else if s.sim.shape.as_ref().is_some_and(|sh| sh.align_to_direction) {
                let mut dw = st.dir;
                quat_rotate(rot, &mut dw);
                look_rotation(dw)
            } else {
                [0.0, 0.0, 0.0, 1.0]
            };
            let (mut a1, mut a2) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
            quat_rotate(&q, &mut a1);
            quat_rotate(&q, &mut a2);
            c = [a1[0] as f32, a1[1] as f32, a1[2] as f32, 0.0];
            d = [a2[0] as f32, a2[1] as f32, a2[2] as f32, 0.0];
        }
        ParticleInstance { a, b: [sx as f32, sy as f32, st.rot as f32, frame], c, d }
    }

    /// Mesh render mode: the mesh scaled by the particle size, turned by the 2D rotation about its axisOfRotation (or the
    /// 3D rotation), oriented per the render alignment (Facing approximated by View for meshes).
    #[allow(clippy::too_many_arguments)]
    fn mesh_particle(&self, i: usize, a: [f32; 4], st: &State, rot: &Q, scale_size: &V3, size: f64, frame: f32) -> ParticleInstance {
        let s = &self.systems[i];
        let align = s.render.align;
        // Local alignment under the Hierarchy / Local scaling modes: the mesh lives in the system's local frame, so the
        // system's scale applies PER AXIS after the particle's own rotation (a Chroma scale can flatten it); every other
        // case keeps the uniform scaling-mode factor
        let local_scale = (align == 2 && s.sim.scaling != 2).then_some(*scale_size);
        let f = if local_scale.is_some() { 1.0 } else { size / if st.size[0] != 0.0 { st.size[0] } else { 1.0 } };
        let sz = [st.size[0] * f, st.size[1] * f, st.size[2] * f];
        // a 2D-rotation mesh particle turns about Particle.axisOfRotation = normalize(Z × emission direction), not about
        // Z (Z when the direction is along Z)
        let axl = if st.has_3d { 0.0 } else { st.dir[0].hypot(st.dir[1]) };
        let q: Q = if st.has_3d {
            // the game's mesh vertex routine composes the same ZXY quaternion
            quat_from_euler_deg([st.rot3[0].to_degrees(), st.rot3[1].to_degrees(), st.rot3[2].to_degrees()])
        } else if axl > 1e-6 {
            let hs = (st.rot / 2.0).sin() / axl;
            [-st.dir[1] * hs, st.dir[0] * hs, 0.0, (st.rot / 2.0).cos()]
        } else {
            quat_from_euler_deg([0.0, 0.0, st.rot.to_degrees()])
        };
        // Local: the system's rotation; View / Facing: the camera's (in the shader); World: none
        let qa: Q = if align == 2 { *rot } else { [0.0, 0.0, 0.0, 1.0] };
        let col = |e: V3| -> [f32; 4] {
            let mut v = [e[0] * sz[0], e[1] * sz[1], e[2] * sz[2]];
            quat_rotate(&q, &mut v);
            if let Some(ls) = local_scale {
                v = [v[0] * ls[0], v[1] * ls[1], v[2] * ls[2]];
            }
            quat_rotate(&qa, &mut v);
            [v[0] as f32, v[1] as f32, v[2] as f32, 0.0]
        };
        let mut b = col([1.0, 0.0, 0.0]);
        b[3] = frame;
        ParticleInstance { a, b, c: col([0.0, 1.0, 0.0]), d: col([0.0, 0.0, 1.0]) }
    }
}

/// A Collision sub-emitter child's emission frame (ParticleSystem::Emit): LookRotationToMatrix(d, up) with d = the
/// parent's unit world velocity, up = Y t + Z (1 - t), t = |d . Z|, Y and Z the child's localToWorld columns as they are
/// (scaled); None (the identity) for a velocity under 1e-5 or a degenerate frame. Returned in the child's state frame
/// (`rot` its world rotation): R_sys^-1 R_look R_sys, columns.
fn emission_frame(v: &V3, world: &Mat4, rot: &Q) -> Option<[V3; 3]> {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if !(l > 1e-5) {
        return None;
    }
    let d = [v[0] / l, v[1] / l, v[2] / l];
    let (y, z) = (world.y_axis.truncate().as_dvec3().to_array(), world.z_axis.truncate().as_dvec3().to_array());
    let t = (d[0] * z[0] + d[1] * z[1] + d[2] * z[2]).abs();
    let up = [y[0] * t + z[0] * (1.0 - t), y[1] * t + z[1] * (1.0 - t), y[2] * t + z[2] * (1.0 - t)];
    let mut r = cross(up, d);
    let rl = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
    if !(rl > 1e-12) {
        return None;
    }
    r = [r[0] / rl, r[1] / rl, r[2] / rl];
    let u = cross(d, r);
    let look = |w: &V3| [r[0] * w[0] + u[0] * w[1] + d[0] * w[2], r[1] * w[0] + u[1] * w[1] + d[1] * w[2], r[2] * w[0] + u[2] * w[1] + d[2] * w[2]];
    Some([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|e| {
        let mut w = e;
        quat_rotate(rot, &mut w);
        let mut back = look(&w);
        quat_rotate(&quat_conj(rot), &mut back);
        back
    }))
}

fn rotate_scale(q: &Q, sc: &V3, v: &mut V3) {
    v[0] *= sc[0];
    v[1] *= sc[1];
    v[2] *= sc[2];
    quat_rotate(q, v);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Trapezoids of the samples, the last speed past the profile's end, none without a profile.
    #[test]
    fn speed_profile_clock() {
        let tag = json!({"psys": {"lengthInSec": 5.0, "looping": true, "playOnAwake": true, "modules": {"InitialModule": {"maxNumParticles": 10.0, "startLifetime": {"m": 0, "s": 1.0}}, "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 2.0}}}}});
        let views = [NodeView { name: "Lines", parent: None, extras: &tag }];
        let mut scene = ParticleScene::new(&views, false, 1);
        assert_eq!(scene.speed_clock(0, 3.0, 1.0), None);
        // 0, 10, 20 at 0 / 0.5 / 1 s, then 20
        scene.set_speed_profile(0, 0.5, &[0.0, 10.0, 20.0, 20.0]);
        let c = |a: f64, b: f64| scene.speed_clock(0, a, b).unwrap();
        assert!((c(0.5, 0.0) - 2.5).abs() < 1e-9);
        assert!((c(1.0, 0.0) - 10.0).abs() < 1e-9);
        assert!((c(1.25, 0.5) - (7.5 + 5.0)).abs() < 1e-9);
        // past the end (1.5 s): 20 per second
        assert!((c(3.0, 1.0) - 40.0).abs() < 1e-9);
        assert_eq!(c(0.2, 0.7), 0.0);
    }
}
