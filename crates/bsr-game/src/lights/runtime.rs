use super::apply::{Params, RuntimeMix};
use super::clock::{BoostTimeline, Clock};
use super::rig::{LightFrame, LightRig, Trs};
use super::scheme::Color;
use super::v2::BasicEv;
use super::{chroma, effects, lasers, rings, spawn_rotation};
use glam::{Quat, Vec3};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

pub(super) struct UnitRt {
    pub(super) params: Params,
    pub(super) ids: Vec<i32>,
    /// Mixed: each entry's registered LightWithIds entry; None = never registered
    pub(super) entries: Vec<Option<u32>>,
}

pub(super) enum Op {
    /// TrackLaneRing.LateUpdateRing (the whole TRS).
    Ring {
        system: usize,
        ring: usize,
    },
    Laser {
        spin: usize,
        start: Quat,
    },
    SmoothStep {
        effect: usize,
        index: f32,
        rest: Vec3,
    },
    Movement {
        effect: usize,
        rest: Vec3,
    },
    SinMove {
        effect: usize,
    },
    /// FlyingGameHUDRotation.LateUpdate: world eulerAngles = (0, yaw, 0).
    Hud {
        k: usize,
        parent_inv: Quat,
    },
    /// LightRotationGroupEffect.SetRotation: localRotation = AngleAxis(mirrored ? -r : r, axis).
    V3Rot {
        timeline: Option<usize>,
        axis: Vec3,
        mirror: bool,
        cursor: usize,
        first: bool,
    },
    /// LightTranslationGroupEffect.SetTranslation: the axes not driven are 0.
    V3Trans {
        axes: Vec<TransAxis>,
    },
    FxMove {
        fx: usize,
        dir: Vec3,
        scale: f32,
        rest: Vec3,
    },
    FxScale {
        fx: usize,
        min: f32,
        max: f32,
        base: Vec3,
    },
    /// TransformSpectrogram.Update: base
    Spectrum {
        band: usize,
        dir: Vec3,
        base: Vec3,
        min: f32,
        max: f32,
    },
    /// FloatingTransformEffect: rest + localRotation · per-axis sin waves
    Float {
        phase: [f32; 3],
        amp: [f32; 3],
        freq: [f32; 3],
        mult: Vec3,
        rest: Vec3,
    },
    /// The classic environment's twister ring: rest · AngleAxis(factor · twist, z).
    Twister {
        factor: f32,
    },
}

pub(super) type TransAxis = (usize, Option<usize>, [f32; 2], [f32; 2], bool, usize);

/// A DirectionalLightWithIds: its mix, entries (id, intensity, registered entry)
pub(super) type DirDriven = (RuntimeMix, Vec<(i32, f32, Option<u32>)>, bool, Color);

pub type UnitHook<'a> = &'a mut dyn FnMut(&LightRig, &mut LightFrame);

pub(super) struct Driven {
    pub(super) ops: Vec<Op>,
}

pub(super) enum ToggleOp {
    Int {
        list: usize,
        default: i32,
        ignore_on_fail: bool,
        values: Vec<i32>,
    },
    Boost {
        activate_on_boost: bool,
    },
    Renderer {
        list: usize,
        activate_on: bool,
        initial_on: bool,
    },
    FxGo {
        fx: usize,
        on0: bool,
    },
    FxGoArray {
        fx: usize,
        idx: usize,
        thresholds: Vec<f32>,
    },
    /// Set at the start (Chroma's DelayedStart, quality activators).
    Fixed {
        on: bool,
    },
    Chevron {
        dir: u32,
    },
}

impl ToggleOp {
    /// The fx switches: Mathf.Approximately(v, 0) shows the on0 side
    pub(super) fn fx_active(&self, value: impl Fn(usize) -> f32) -> Option<bool> {
        match self {
            ToggleOp::FxGo { fx, on0 } => Some((value(*fx).abs() < 1e-6) == *on0),
            ToggleOp::FxGoArray {
                fx,
                idx,
                thresholds,
            } => {
                let v = value(*fx);
                Some(thresholds.iter().rposition(|&th| v >= th) == Some(*idx))
            }
            _ => None,
        }
    }
}

pub(super) struct FxRt {
    pub(super) timeline: Option<usize>,
    pub(super) cursor: usize,
    pub(super) calc: FxCalc,
}

pub(super) enum FxCalc {
    Raw,
    Displace {
        ranges: [f32; 3],
        curves: [Vec<[f32; 4]>; 3],
    },
    Clamp {
        mul: f32,
        min: f32,
        max: f32,
    },
    Step {
        factor: f32,
        size: f32,
    },
    Vec4 {
        component: usize,
        state: usize,
    },
    Bounds {
        min: f32,
        max: f32,
    },
    Remap {
        min: f32,
        max: f32,
    },
}

pub(super) struct DirRt {
    pub(super) color: Color,
    pub(super) intensity: f32,
    pub(super) driven: Option<DirDriven>,
}

/// LightmapLightWithIds / LightmapLightsWithIds; `regs`: each entry's registered LightWithIds entry
pub(super) enum BakeRt {
    Single {
        bake_id: usize,
        mix_type: i32,
        intensity: f32,
        probe_intensity: f32,
        entries: Vec<(i32, f32, f32)>,
        regs: Vec<Option<u32>>,
    },
    Normalized {
        max_total: f32,
        entries: Vec<(i32, usize, f32, f32)>,
        regs: Vec<Option<u32>>,
    },
}

pub(super) struct TintRt {
    pub(super) node: Option<u32>,
    pub(super) enabled: bool,
    pub(super) reg: Option<i64>,
    pub(super) ids: Vec<(i32, f32)>,
    /// Per entry of `ids`: its registered LightWithIds entry (None: the id's color).
    pub(super) entries: Vec<Option<u32>>,
    pub(super) mix: RuntimeMix,
    pub(super) direct: bool,
    pub(super) use_grayscale: bool,
    pub(super) grayscale_factor: f32,
}

#[derive(Default)]
pub(super) struct SpawnSetup {
    /// FlyingGameHUDRotation: (node, _smooth, the parent's world rotation at rest).
    pub(super) huds: Vec<(u32, f32, Quat)>,
    /// EnvironmentSpawnRotation (aheadTime, smooth).
    pub(super) env: Option<(f32, f32)>,
    pub(super) chevron: Option<ChevronSetup>,
}

/// The SpawnRotationChevron prefab and its manager's fields.
pub(super) struct ChevronSetup {
    pub(super) template: u32,
    pub(super) id: i32,
    pub(super) rest: Trs,
    /// Its TubeBloomPrePassLights: (node, exporter reg).
    pub(super) tubes: Vec<(u32, Option<i64>)>,
    pub(super) params: spawn_rotation::ChevronParams,
}

pub(super) struct ChevronRt {
    pub(super) id: i32,
    pub(super) objects: Vec<(f32, f32, i32)>,
    pub(super) dirs: Vec<i32>,
    pub(super) movement: crate::level::movement::MovementModel,
    pub(super) params: spawn_rotation::ChevronParams,
    pub(super) units: Vec<Vec<u32>>,
    pub(super) data: spawn_rotation::Chevrons,
}

pub(super) enum SpinRecipe {
    Single {
        tag: lasers::LaserTag,
        events: Vec<BasicEv>,
    },
    Pair {
        tag: lasers::LaserTag,
        types: Vec<i32>,
        lists: Vec<(i32, Vec<BasicEv>)>,
        z: Option<(usize, usize, f32)>,
    },
}

pub(super) struct SinRecipe {
    pub(super) tag: Value,
    pub(super) move_events: Vec<BasicEv>,
    pub(super) switch_events: Vec<BasicEv>,
    pub(super) rest: Vec3,
}

pub(super) struct ChromaRecipe {
    pub(super) sw: Value,
    pub(super) palette: chroma::Palette,
    pub(super) list: Vec<chroma::ChromaEv>,
    pub(super) units: Vec<(Option<i64>, Option<i64>)>,
    pub(super) table: Option<BTreeMap<i64, i64>>,
}

pub struct ExtendJob {
    pub(super) clock: Clock,
    pub(super) spins: Vec<lasers::Spin>,
    pub(super) sins: Vec<effects::SinMove>,
    pub(super) chroma: Vec<chroma::ChromaSwitch>,
    pub(super) chevrons: Option<spawn_rotation::Chevrons>,
    pub(super) done: bool,
}

#[derive(Default)]
pub(super) struct Clocked {
    pub(super) fixed: bool,
    pub(super) fixed_random: Option<f32>,
    pub(super) chroma_data: Option<chroma::EventDataMap>,
    pub(super) spins: Vec<SpinRecipe>,
    pub(super) sins: Vec<SinRecipe>,
    pub(super) chroma: Vec<ChromaRecipe>,
    pub(super) ring_hist: HashMap<usize, (usize, Vec<f32>)>,
}

impl Clocked {
    pub(super) fn spin(
        &self,
        k: usize,
        clock: &Clock,
        rings: &[rings::RingSystem],
    ) -> lasers::Spin {
        let data = self.chroma_data.as_ref();
        match &self.spins[k] {
            SpinRecipe::Single { tag, events } => {
                lasers::Spin::single(tag, events, clock, self.fixed_random, data)
            }
            SpinRecipe::Pair {
                tag,
                types,
                lists,
                z,
            } => {
                let events_of = |ty: i32| {
                    lists
                        .iter()
                        .find(|l| l.0 == ty)
                        .map_or(Vec::new(), |l| l.1.clone())
                };
                match z {
                    Some((sys, ring, dz)) => {
                        let hist = &self.ring_hist[sys];
                        let sys_ref = &rings[*sys];
                        let z_at =
                            move |t: f32| sys_ref.pos_z_at(hist, *ring, clock.frame_before(t)) + dz;
                        lasers::Spin::pair(
                            tag,
                            types,
                            &events_of,
                            clock,
                            self.fixed_random,
                            Some(&z_at),
                            data,
                        )
                    }
                    None => lasers::Spin::pair(
                        tag,
                        types,
                        &events_of,
                        clock,
                        self.fixed_random,
                        None,
                        data,
                    ),
                }
            }
        }
    }

    pub(super) fn sin(&self, k: usize, clock: &Clock) -> effects::SinMove {
        let r = &self.sins[k];
        effects::SinMove::new(
            &r.tag,
            &r.move_events,
            &r.switch_events,
            clock,
            self.fixed_random,
            r.rest,
        )
    }

    pub(super) fn chroma_switch(
        &self,
        k: usize,
        boost: &BoostTimeline,
        clock: &Clock,
    ) -> chroma::ChromaSwitch {
        let r = &self.chroma[k];
        chroma::ChromaSwitch::new(
            &r.sw,
            r.palette,
            r.list.clone(),
            boost,
            clock,
            &r.units,
            r.table.as_ref(),
        )
    }
}
