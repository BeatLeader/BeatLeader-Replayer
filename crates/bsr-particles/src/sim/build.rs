use super::limit_velocity::LimitVelocity;
use super::rotation_by_speed::RotationBySpeed;
use super::stepped_path::{orbit_step, Orbital};
use super::{Sim, SystemFrame, GRAVITY};
use crate::collide::CollisionParams;
use crate::curve::{
    curve_at, curve_is_zero, curve_max_abs, is_curve_mode, product_tables, CurveMode, GradientMode,
    Integrals, MinMaxCurve, MinMaxGradient, OptimizedGradient, SpeedTables,
};
use crate::field::Externals;
use crate::noise::NoiseParams;
use crate::rng::{GameStreams, IndexMap};
use crate::shape::Shape;
use serde_json::Value;
use std::rc::Rc;

fn parse_curve(v: &Value) -> Option<MinMaxCurve> {
    MinMaxCurve::parse(v)
}

pub(crate) fn sprite_rects(uv_module: &Value) -> Vec<[f32; 4]> {
    if uv_module["enabled"].as_bool() == Some(false) || uv_module["mode"].as_i64() != Some(1) {
        return Vec::new();
    }
    uv_module["spriteRects"]
        .as_array()
        .map(|rects| {
            rects
                .iter()
                .map(|r| [0, 1, 2, 3].map(|i| r[i].as_f64().unwrap_or(0.0) as f32))
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn two_constants(curve: Option<&MinMaxCurve>) -> bool {
    curve.is_some_and(MinMaxCurve::is_two_constants)
}

/// An Animator's scalar and minScalar: TwoConstants lerps even where the serialized ends match.
pub(super) fn driven_two_constants(curve: Option<&MinMaxCurve>) -> bool {
    curve.is_some_and(|c| c.mode == CurveMode::TwoConstants)
}

#[derive(Clone, Debug)]
pub(super) struct BurstTime {
    pub(super) time: f64,
    pub(super) count: u64,
    pub(super) probability: f64,
    pub(super) slot: u64,
}

pub(super) struct VelocityOverLifetime {
    pub(super) curves: [Option<MinMaxCurve>; 3],
    pub(super) world_space: bool,
    pub(super) integrals: [Option<Integrals>; 3],
    pub(super) speed_modifier_tables: [Option<[Vec<f32>; 4]>; 3],
}

pub(super) struct ForceOverLifetime {
    pub(super) curves: [Option<MinMaxCurve>; 3],
    pub(super) world_space: bool,
    pub(super) integrals: [Option<Integrals>; 3],
}

pub(super) struct RotationOverLifetime {
    pub(super) curve: Option<MinMaxCurve>,
    pub(super) curve_integrals: Option<Integrals>,
    pub(super) x: Option<MinMaxCurve>,
    pub(super) y: Option<MinMaxCurve>,
    pub(super) x_integrals: Option<Integrals>,
    pub(super) y_integrals: Option<Integrals>,
}

pub(super) struct SizeOverLifetime {
    pub(super) curve: Option<MinMaxCurve>,
    pub(super) y: Option<MinMaxCurve>,
    pub(super) z: Option<MinMaxCurve>,
    pub(super) separate_axes: bool,
}

#[derive(Clone, Debug)]
pub struct TextureSheet {
    pub tiles_x: i64,
    pub tiles_y: i64,
    pub(super) animation_type: i64,
    pub(super) start_frame: Option<MinMaxCurve>,
    pub(super) frame_over_time: Option<MinMaxCurve>,
    pub(super) time_mode: i64,
    pub(super) fps: f64,
    pub(super) cycles: f64,
    pub(super) row_mode: i64,
    pub(super) row_index: i64,
    pub(super) sprites: i64,
}

pub(super) struct NoiseSettings {
    pub(super) params: NoiseParams,
    pub(super) strength: Option<MinMaxCurve>,
    pub(super) strength_y: Option<MinMaxCurve>,
    pub(super) strength_z: Option<MinMaxCurve>,
    pub(super) separate_axes: bool,
    pub(super) damping: bool,
    pub(super) scroll_speed: Option<MinMaxCurve>,
    pub(super) position_amount: Option<MinMaxCurve>,
    pub(super) rotation_amount: Option<MinMaxCurve>,
}

pub(super) struct InitialSettings {
    pub(super) start_lifetime: Option<MinMaxCurve>,
    pub(super) start_speed: Option<MinMaxCurve>,
    pub(super) start_color: Option<MinMaxGradient>,
    pub(super) start_size: Option<MinMaxCurve>,
    pub(super) start_size_y: Option<MinMaxCurve>,
    pub(super) start_size_z: Option<MinMaxCurve>,
    pub(super) start_rotation: Option<MinMaxCurve>,
    pub(super) start_rotation_x: Option<MinMaxCurve>,
    pub(super) start_rotation_y: Option<MinMaxCurve>,
    pub(super) flip_rotation: f64,
    pub(super) size_3d: bool,
    pub(super) rotation_3d: bool,
}

impl Sim {
    pub fn new(tag: &Value, seed: u32, streams: Rc<GameStreams>) -> Sim {
        let m = &tag["modules"];
        let i = &m["InitialModule"];
        let duration = tag["lengthInSec"]
            .as_f64()
            .filter(|&d| d != 0.0)
            .unwrap_or(5.0)
            .max(1e-3);
        let looping = tag["looping"].as_bool() != Some(false);
        let prewarm = tag["prewarm"].as_bool().unwrap_or(false) && looping;
        let max_particles = i["maxNumParticles"].as_f64().map_or(1000.0, |v| v.max(0.0)) as usize;
        let init = InitialSettings {
            start_lifetime: parse_curve(&i["startLifetime"]),
            start_speed: parse_curve(&i["startSpeed"]),
            start_color: MinMaxGradient::parse(&i["startColor"]),
            start_size: parse_curve(&i["startSize"]),
            start_size_y: parse_curve(&i["startSizeY"]),
            start_size_z: parse_curve(&i["startSizeZ"]),
            start_rotation: parse_curve(&i["startRotation"]),
            start_rotation_x: parse_curve(&i["startRotationX"]),
            start_rotation_y: parse_curve(&i["startRotationY"]),
            flip_rotation: i["randomizeRotationDirection"].as_f64().unwrap_or(0.0),
            size_3d: i["size3D"].as_bool().unwrap_or(false),
            rotation_3d: i["rotation3D"].as_bool().unwrap_or(false),
        };
        let e = &m["EmissionModule"];
        let has_e = e.is_object();
        let rate = parse_curve(&e["rateOverTime"]);
        let life_max = curve_max_abs(init.start_lifetime.as_ref());
        let r = match &rate {
            Some(rc) if rc.mode == CurveMode::Constant => rc.scalar,
            Some(rc) if is_curve_mode(Some(rc)) => curve_at(Some(rc), 0.5, 0.5),
            Some(rc) => curve_at(Some(rc), 0.0, 0.5),
            None => 0.0,
        };
        let rate_const = if r.is_nan() { 0.0 } else { r.max(0.0) };
        let mut bursts = Vec::new();
        for b in e["m_Bursts"].as_array().into_iter().flatten() {
            let cycles = b["cycleCount"].as_i64().unwrap_or(1);
            let interval = b["repeatInterval"]
                .as_f64()
                .filter(|&x| x != 0.0)
                .unwrap_or(0.01)
                .max(0.001);
            let count = (curve_at(parse_curve(&b["countCurve"]).as_ref(), 0.0, 0.5) + 0.5).floor();
            let t0 = b["time"].as_f64().unwrap_or(0.0);
            let mut c = 0;
            while c < cycles.max(1) && t0 + c as f64 * interval < duration + 1e-9 {
                bursts.push(BurstTime {
                    time: t0 + c as f64 * interval,
                    count: count.max(0.0) as u64,
                    probability: b["probability"].as_f64().unwrap_or(1.0),
                    slot: 0,
                });
                c += 1;
            }
        }
        bursts.sort_by(|a, b| a.time.total_cmp(&b.time));
        let mut burst_per_loop = 0;
        for b in &mut bursts {
            b.slot = burst_per_loop;
            burst_per_loop += b.count;
        }
        let emits = rate_const > 0.0 || burst_per_loop > 0;
        let vm = &m["VelocityModule"];
        let mut vol = vm.is_object().then(|| {
            let c = [
                parse_curve(&vm["x"]),
                parse_curve(&vm["y"]),
                parse_curve(&vm["z"]),
            ];
            let ints = [
                Integrals::new(c[0].as_ref()),
                Integrals::new(c[1].as_ref()),
                Integrals::new(c[2].as_ref()),
            ];
            VelocityOverLifetime {
                curves: c,
                world_space: vm["inWorldSpace"].as_bool().unwrap_or(false),
                integrals: ints,
                speed_modifier_tables: [None, None, None],
            }
        });
        if vol
            .as_ref()
            .is_some_and(|v| v.curves.iter().all(|c| curve_is_zero(c.as_ref())))
        {
            vol = None;
        }
        // VelocityModule::Update orbits in the system's frame; a Custom space keeps no orbit
        let orbit_space = matches!(tag["moveWithTransform"].as_i64().unwrap_or(0), 0 | 1);
        let orbital = Some(Orbital {
            angular_velocity: [
                parse_curve(&vm["orbitalX"]),
                parse_curve(&vm["orbitalY"]),
                parse_curve(&vm["orbitalZ"]),
            ],
            offset: [
                parse_curve(&vm["orbitalOffsetX"]),
                parse_curve(&vm["orbitalOffsetY"]),
                parse_curve(&vm["orbitalOffsetZ"]),
            ],
            radial: parse_curve(&vm["radial"]),
            constant: false,
            step: orbit_step(tag["simulationSpeed"].as_f64().unwrap_or(1.0)),
        })
        .map(|mut o| {
            o.constant = o
                .angular_velocity
                .iter()
                .chain(o.offset.iter())
                .chain(std::iter::once(&o.radial))
                .all(|c| !is_curve_mode(c.as_ref()));
            o
        })
        .filter(|o| {
            orbit_space
                && vm.is_object()
                && vm["enabled"].as_bool() != Some(false)
                && (o
                    .angular_velocity
                    .iter()
                    .any(|c| !curve_is_zero(c.as_ref()))
                    || !curve_is_zero(o.radial.as_ref()))
        });
        let speed_mod = parse_curve(&vm["speedModifier"])
            .filter(|c| !(c.mode == CurveMode::Constant && c.scalar == 1.0))
            .map(|c| {
                let t = SpeedTables::new(Some(&c));
                (c, t)
            });
        if let (Some(v), Some((sm, _))) = (vol.as_mut(), speed_mod.as_ref()) {
            for a in 0..3 {
                if let Some(c) = v.curves[a].as_ref().filter(|c| is_curve_mode(Some(c))) {
                    v.speed_modifier_tables[a] = Some(product_tables(c, sm));
                }
            }
        }
        let fm = &m["ForceModule"];
        let force = fm.is_object().then(|| {
            let c = [
                parse_curve(&fm["x"]),
                parse_curve(&fm["y"]),
                parse_curve(&fm["z"]),
            ];
            let ints = [
                Integrals::new(c[0].as_ref()),
                Integrals::new(c[1].as_ref()),
                Integrals::new(c[2].as_ref()),
            ];
            ForceOverLifetime {
                curves: c,
                world_space: fm["inWorldSpace"].as_bool().unwrap_or(false),
                integrals: ints,
            }
        });
        let rm = &m["RotationModule"];
        let rot_separate = rm["separateAxes"].as_bool().unwrap_or(false);
        // separateAxes: the particles rotate in 3D even with startRotation3D off
        let rot_ol = rm.is_object().then(|| {
            let c = parse_curve(&rm["curve"]);
            let x = if rot_separate {
                parse_curve(&rm["x"])
            } else {
                None
            };
            let y = if rot_separate {
                parse_curve(&rm["y"])
            } else {
                None
            };
            RotationOverLifetime {
                curve_integrals: Integrals::new(c.as_ref()),
                x_integrals: Integrals::new(x.as_ref()),
                y_integrals: Integrals::new(y.as_ref()),
                curve: c,
                x,
                y,
            }
        });
        let rot_curve_mode = rm.is_object() && is_curve_mode(parse_curve(&rm["curve"]).as_ref());
        let rotation_by_speed = RotationBySpeed::parse(&m["RotationBySpeedModule"]);
        // AllocateParticleArrays: either module's separateAxes rotates in 3D
        let rot_3d = init.rotation_3d
            || (rm.is_object() && rot_separate)
            || rotation_by_speed.as_ref().is_some_and(|r| r.separate_axes);
        let sm = &m["SizeModule"];
        let size_ol = sm.is_object().then(|| SizeOverLifetime {
            curve: parse_curve(&sm["curve"]),
            y: parse_curve(&sm["y"]),
            z: parse_curve(&sm["z"]),
            separate_axes: sm["separateAxes"].as_bool().unwrap_or(false),
        });
        let col_ol = MinMaxGradient::parse(&m["ColorModule"]["gradient"]);
        let col_ol8 = col_ol
            .as_ref()
            .filter(|g| g.mode == GradientMode::Gradient)
            .and_then(|g| g.max_gradient.as_ref())
            .filter(|g| g.mode == 0)
            .map(OptimizedGradient::new);
        let um = &m["UVModule"];
        let uv = um.is_object().then(|| TextureSheet {
            tiles_x: um["tilesX"].as_i64().unwrap_or(1),
            tiles_y: um["tilesY"].as_i64().unwrap_or(1),
            animation_type: um["animationType"].as_i64().unwrap_or(0),
            start_frame: parse_curve(&um["startFrame"]),
            frame_over_time: parse_curve(&um["frameOverTime"]),
            time_mode: um["timeMode"].as_i64().unwrap_or(0),
            fps: um["fps"].as_f64().filter(|&x| x != 0.0).unwrap_or(30.0),
            cycles: um["cycles"].as_f64().filter(|&x| x != 0.0).unwrap_or(1.0),
            row_mode: um["rowMode"].as_i64().unwrap_or(0),
            row_index: um["rowIndex"].as_i64().unwrap_or(0),
            sprites: sprite_rects(um).len() as i64,
        });
        let nm = &m["NoiseModule"];
        let noise = (nm.is_object() && {
            let p = parse_curve(&nm["positionAmount"]);
            let r = parse_curve(&nm["rotationAmount"]);
            (p.is_some() && !curve_is_zero(p.as_ref()))
                || (r.is_some() && !curve_is_zero(r.as_ref()))
        })
        .then(|| NoiseSettings {
            params: NoiseParams {
                frequency: nm["frequency"].as_f64().unwrap_or(0.5),
                octaves: nm["octaves"].as_i64().unwrap_or(1),
                octave_multiplier: nm["octaveMultiplier"].as_f64().unwrap_or(0.5),
                octave_scale: nm["octaveScale"].as_f64().unwrap_or(2.0),
                quality: nm["quality"].as_i64().unwrap_or(2),
            },
            strength: parse_curve(&nm["strength"]),
            strength_y: parse_curve(&nm["strengthY"]),
            strength_z: parse_curve(&nm["strengthZ"]),
            separate_axes: nm["separateAxes"].as_bool().unwrap_or(false),
            damping: nm["damping"].as_bool().unwrap_or(false),
            scroll_speed: parse_curve(&nm["scrollSpeed"]),
            position_amount: parse_curve(&nm["positionAmount"]),
            rotation_amount: parse_curve(&nm["rotationAmount"]),
        });
        let gravity = parse_curve(&i["gravityModifier"]).filter(|g| !curve_is_zero(Some(g)));
        let gravity_curve = i["gravityModifier"]["m"].as_i64().unwrap_or(0) != 0;
        let block_len = 5 + if init.size_3d { 2 } else { 0 } + if init.rotation_3d { 2 } else { 0 };
        let on = |k: &str| m[k].is_object() && m[k]["enabled"].as_bool() != Some(false);
        // ParticleSystem::DetermineSupportsProcedural's module part
        let mut blocks_procedural = on("ClampVelocityModule")
            || on("ExternalForcesModule")
            || on("NoiseModule")
            || on("RotationBySpeedModule")
            || on("CollisionModule")
            || on("TriggerModule")
            || on("SubModule");
        if on("VelocityModule") {
            for k in ["orbitalX", "orbitalY", "orbitalZ", "radial"] {
                if let Some(c) = parse_curve(&vm[k]) {
                    if !curve_is_zero(Some(&c)) {
                        blocks_procedural = true;
                    }
                }
            }
        }
        let rod = if has_e {
            parse_curve(&e["rateOverDistance"]).unwrap_or(MinMaxCurve::constant(0.0))
        } else {
            MinMaxCurve::constant(0.0)
        };
        let mut sim = Sim {
            streams,
            seed,
            duration,
            looping,
            looping_off: None,
            prewarm,
            play_on_awake: tag["playOnAwake"].as_bool() != Some(false),
            start_delay: curve_at(parse_curve(&tag["startDelay"]).as_ref(), 0.0, 0.5),
            max_particles,
            simulation_space: tag["moveWithTransform"].as_i64().unwrap_or(0),
            scaling_mode: tag["scalingMode"].as_i64().unwrap_or(1),
            life_max,
            prewarm_span: if prewarm { life_max } else { 0.0 },
            tau_shift: 0.0,
            rate_const,
            own_rate: rate_const,
            bursts,
            burst_per_loop,
            emits,
            emission_disabled: !has_e || e["enabled"].as_bool() == Some(false),
            cap_binds: false,
            slot_hold: 0.0,
            shape: Shape::parse(&m["ShapeModule"]),
            initial: init,
            gate: None,
            rate_profile: None,
            schedule: None,
            schedule_until: -1.0,
            over_limit: None,
            sub_emitter: None,
            death_sub_emitters: false,
            orbital,
            orbital_on: false,
            noise_stepped: false,
            noise_origin: None,
            fast_noise_step: None,
            externals: Externals::parse(&m["ExternalForcesModule"]),
            fields: Vec::new(),
            field_ids: Vec::new(),
            field_epoch: 0,
            field_step: orbit_step(tag["simulationSpeed"].as_f64().unwrap_or(1.0)),
            collision: CollisionParams::parse(&m["CollisionModule"]),
            collision_world: None,
            planes: Vec::new(),
            collider_ids: Vec::new(),
            collider_epoch: 0,
            collision_frame: SystemFrame::identity([0.0, -GRAVITY, 0.0]),
            emission_rotation: None,
            emitter_scale: [1.0; 3],
            velocity_over_lifetime: vol,
            speed_modifier: speed_mod,
            force_over_lifetime: force,
            force_profile: None,
            force_origin: 0.0,
            orbit_frames: None,
            step_schedule: Default::default(),
            animated: Default::default(),
            rotation_over_lifetime: rot_ol,
            rotation_separate_axes: rm.is_object() && rot_separate,
            rotation_curve_mode: rot_curve_mode,
            rotation_by_speed,
            rotation_3d: rot_3d,
            size_over_lifetime: size_ol,
            color_over_lifetime: col_ol,
            color_over_lifetime_bytes: col_ol8,
            texture_sheet: uv,
            noise,
            limit_velocity: LimitVelocity::parse(&m["ClampVelocityModule"]),
            limit_velocity_on: false,
            gravity_modifier: gravity,
            start_color_override: None,
            game_sequence: None,
            fast_anchored: false,
            burst_seed: None,
            initial_block_len: block_len,
            rate_over_distance_zero: curve_is_zero(Some(&rod)),
            blocks_procedural,
            gravity_curve,
            entries: Vec::new(),
            entry_index: IndexMap::default(),
            seen_births: (f64::INFINITY, f64::NEG_INFINITY),
        };
        sim.cap_binds = sim.cap_can_bind();
        sim
    }
}
