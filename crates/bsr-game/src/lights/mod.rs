//! The light show: basic events, color boost, v3 / v4 event boxes

mod apply;
mod chroma;
pub mod cinema;
mod classic;
mod clock;
mod effects;
mod env;
pub mod environment;
pub use apply::InstancedLight;
pub use env::EnvTables;
mod fire;
mod lasers;
mod motion;
pub mod motion_presets;
pub mod no_effects;
mod rings;
pub mod rng;
pub mod scheme;
mod spawn_rotation;
pub mod strobe_filter;
mod v2;
pub mod v3;

use glam::Vec3;
use serde_json::Value;

use clock::{BoostTimeline, Clock};
use scheme::{Color, ColorScheme};
use v2::{BasicEv, Switch};

pub use scheme::ColorScheme as LightColorScheme;

/// LightWithIdManager.kMaxLightId.
pub(crate) const MAX_LIGHT_ID: usize = 550;

fn valid_id(id: i32) -> bool {
    (0..=MAX_LIGHT_ID as i32).contains(&id)
}

pub struct LightShow {
    /// BasicSpectrogramData.ProcessedSamples for the next frame; zeros at Awake.
    spectrum: [f32; 64],
    rig: LightRig,
    scheme: ColorScheme,
    clock: Clock,
    boost: BoostTimeline,
    switches: Vec<Switch>,
    /// Chroma maps: ChromaLightSwitchEventEffect in place of every LightSwitchEventEffect
    chroma: Vec<chroma::ChromaSwitch>,
    /// Scratch: per unit, the (changed_at, callback order, written) of this frame's Chroma color.
    chroma_set: Vec<(f32, u32, bool)>,
    /// Per unit: inactive since DelayedStart, so unregistered: it keeps its registration color.
    chroma_frozen: Vec<bool>,
    entry_frozen: Vec<bool>,
    env_tracks: environment::EnvTracks,
    env_components: environment::EnvComponents,
    geometry: Vec<environment::Geometry>,
    env_objects: Vec<environment::EnvObject>,
    env_entry_targets: Vec<Vec<NodeRef>>,
    env_errors: Vec<String>,
    cinema: Option<cinema::Applied>,
    cinema_screens: Vec<(Trs, bool)>,
    startup: Vec<(usize, Color)>,
    colors: Vec<v3::ColorTimeline>,
    color_cursors: Vec<usize>,
    rot_timelines: Vec<Vec<v3::RotEv>>,
    trans_timelines: Vec<Vec<v3::TransEv>>,
    fx_timelines: Vec<Vec<v3::FxEv>>,
    units: Vec<UnitRt>,
    driven: Vec<Driven>,
    rings: Vec<rings::RingSystem>,
    ring_out: Vec<Vec<Trs>>,
    /// Per ring system, each ring's interpolated (rotZ, posZ) of the last frame
    ring_raw: Vec<Vec<(f32, f32)>>,
    time_helper: Vec<(f32, f64)>,
    fire_events: Vec<(i32, Vec<FireColorEvent>)>,
    fires: Vec<fire::FireRt>,
    spins: Vec<lasers::Spin>,
    smooth: Vec<effects::SmoothStep>,
    moves: Vec<effects::Movement>,
    sins: Vec<effects::SinMove>,
    twister: Option<classic::Twister>,
    clocked: Clocked,
    /// Event lists by type (legacy RGB values excluded), indexed by ToggleOp / tex switch.
    lists: Vec<Vec<BasicEv>>,
    smooth_lists: Vec<usize>,
    toggle_ops: Vec<ToggleOp>,
    fx_rt: Vec<FxRt>,
    vec4_states: Vec<[f32; 4]>,
    vec4_defaults: Vec<[f32; 4]>,
    tex_ops: Vec<(usize, i32, Vec<i32>)>,
    dir_rt: Vec<DirRt>,
    /// (from time, active dir lights in DirectionalLight.lights order) after each activity change.
    dir_order: Vec<(f32, Vec<u32>)>,
    bakes: Vec<BakeRt>,
    /// CopyPosition: (follower's transform target, follower node, source node), in scene order.
    copies: Vec<(usize, u32, u32)>,
    driven_of_node: Vec<u32>,
    parents: Vec<Option<u32>>,
    scene_rest: Vec<Trs>,
    tints: Vec<TintRt>,
    tint_active: Vec<(f32, Option<usize>)>,
    id_ord: Vec<u32>,
    id_seq: Vec<u32>,
    smooth_scratch: Vec<Option<Vec3>>,
    bake_scratch: Vec<(Color, f32, f32)>,
    spawn_setup: SpawnSetup,
    /// 90 / 360 levels: EnvironmentSpawnRotation and the FlyingGameHUDRotations.
    lane: Option<spawn_rotation::LaneRotation>,
    chevrons: Option<ChevronRt>,
    time_scale: f32,
    motion: Option<motion::MotionPresetsRt>,
    /// pcref: each capture's crossing frame; the (transform, laser spin) of pair sides on a track
    freeze_frames: Vec<f32>,
    freeze_spins: Vec<(usize, usize)>,
}

/// Unity AnimationCurve evaluation (cubic Hermite, clamped outside)
fn eval_curve(keys: &[[f32; 4]], t: f32) -> f32 {
    if keys.is_empty() {
        return t;
    }
    if t <= keys[0][0] {
        return keys[0][1];
    }
    let last = keys[keys.len() - 1];
    if t >= last[0] {
        return last[1];
    }
    let mut i = 0;
    while i < keys.len() - 2 && t > keys[i + 1][0] {
        i += 1;
    }
    let (k0, k1) = (keys[i], keys[i + 1]);
    let dt = (k1[0] - k0[0]) as f64;
    let u = (t - k0[0]) as f64 / dt;
    let (m0, m1) = (k0[3] as f64 * dt, k1[2] as f64 * dt);
    let (u2, u3) = (u * u, u * u * u);
    ((2.0 * u3 - 3.0 * u2 + 1.0) * k0[1] as f64
        + (u3 - 2.0 * u2 + u) * m0
        + (-2.0 * u3 + 3.0 * u2) * k1[1] as f64
        + (u3 - u2) * m1) as f32
}

fn curve_of(v: &Value) -> Vec<[f32; 4]> {
    v.as_array().map_or(Vec::new(), |a| {
        a.iter()
            .filter_map(|k| {
                let k = k.as_array()?;
                Some([
                    k.first()?.as_f64()? as f32,
                    k.get(1)?.as_f64()? as f32,
                    k.get(2).and_then(Value::as_f64).unwrap_or(0.0) as f32,
                    k.get(3).and_then(Value::as_f64).unwrap_or(0.0) as f32,
                ])
            })
            .collect()
    })
}

mod builder;
mod consumers;
mod frame;
mod groups;
mod node_effects;
mod options;
mod registration;
mod rig;
mod runtime;
mod scene_setup;
mod setup;
mod show;
#[cfg(test)]
mod tests;
pub use options::{FixedSteps, GraphicsQuality, LightOptions};
pub use rig::{
    light_layers, DirLight, DirSlot, FireColorEvent, FxKind, FxTarget, LightEntry, LightFrame,
    LightRig, LightUnit, NodeRef, RingInstance, RingManagerInfo, Slot, TexSwitch, Toggle,
    ToggleKind, Trs, UnitFrame, UnitKind, GEOMETRY_INSTANCE,
};
use runtime::{
    BakeRt, ChevronRt, Clocked, DirRt, Driven, FxRt, SpawnSetup, TintRt, ToggleOp, UnitRt,
};
pub use runtime::{ExtendJob, UnitHook};
pub use setup::LightShowSetup;
