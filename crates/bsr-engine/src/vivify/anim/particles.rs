use super::*;
use bsr_particles::AnimatedProperty;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Driven {
    /// One accumulator across the written rates (none stops or restarts the system).
    Rate,
    /// Written after the sync controllers' Update: it wins.
    Speed,
    Looping,
    Force,
    Module(AnimatedProperty),
}

struct DrivenNode {
    what: Driven,
    node: u32,
    /// Per axis the scalar and minScalar samples.
    axes: Vec<[Vec<f64>; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Field {
    Float,
    Curve,
    /// A MinMaxGradient's maxColor / minColor channel: "startColor.r".
    Color,
}

/// (property, module, axis fields, what they bind)
const DRIVEN: [(Driven, &str, &[&str], Field); 16] = [
    (
        Driven::Rate,
        "EmissionModule",
        &["rateOverTime"],
        Field::Curve,
    ),
    (Driven::Speed, "", &["simulationSpeed"], Field::Float),
    (Driven::Looping, "", &["looping"], Field::Float),
    (Driven::Force, "ForceModule", &["x", "y", "z"], Field::Curve),
    (
        Driven::Module(AnimatedProperty::StartLifetime),
        "InitialModule",
        &["startLifetime"],
        Field::Curve,
    ),
    (
        Driven::Module(AnimatedProperty::StartRotation),
        "InitialModule",
        &["startRotationX", "startRotationY", "startRotation"],
        Field::Curve,
    ),
    (
        Driven::Module(AnimatedProperty::StartColor),
        "InitialModule",
        &["startColor.r", "startColor.g", "startColor.b"],
        Field::Color,
    ),
    (
        Driven::Module(AnimatedProperty::StartAlpha),
        "InitialModule",
        &["startColor.a"],
        Field::Color,
    ),
    (
        Driven::Module(AnimatedProperty::GravityModifier),
        "InitialModule",
        &["gravityModifier"],
        Field::Curve,
    ),
    (
        Driven::Module(AnimatedProperty::ShapeAngle),
        "ShapeModule",
        &["angle"],
        Field::Float,
    ),
    (
        Driven::Module(AnimatedProperty::Velocity),
        "VelocityModule",
        &["x", "y", "z"],
        Field::Curve,
    ),
    (
        Driven::Module(AnimatedProperty::SpeedModifier),
        "VelocityModule",
        &["speedModifier"],
        Field::Curve,
    ),
    (
        Driven::Module(AnimatedProperty::Radial),
        "VelocityModule",
        &["radial"],
        Field::Curve,
    ),
    (
        Driven::Module(AnimatedProperty::Orbital),
        "VelocityModule",
        &["orbitalX", "orbitalY", "orbitalZ"],
        Field::Curve,
    ),
    (
        Driven::Module(AnimatedProperty::RotationBySpeed),
        "RotationBySpeedModule",
        &["x", "y", "curve"],
        Field::Curve,
    ),
    (
        Driven::Module(AnimatedProperty::TrailLifetime),
        "TrailModule",
        &["lifetime"],
        Field::Curve,
    ),
];

fn binding(module: &str, field: &str, kind: Field, min: bool) -> String {
    let path = if module.is_empty() {
        field.to_string()
    } else {
        format!("{module}.{field}")
    };
    match (kind, min) {
        (Field::Float, _) => path,
        (Field::Curve, false) => format!("{path}.scalar"),
        (Field::Curve, true) => format!("{path}.minScalar"),
        (Field::Color, _) => {
            let (gradient, channel) = path.rsplit_once('.').unwrap_or((&path, ""));
            let color = if min { "minColor" } else { "maxColor" };
            format!("{gradient}.{color}.{channel}")
        }
    }
}

/// The serialized value a state without the curve writes back (Write Defaults).
fn serialized(tag: &serde_json::Value, module: &str, field: &str, kind: Field, min: bool) -> f64 {
    if module.is_empty() {
        let value = &tag[field];
        return value
            .as_f64()
            .or_else(|| value.as_bool().map(f64::from))
            .unwrap_or(1.0);
    }
    let module = &tag["modules"][module];
    match (kind, min) {
        (Field::Float, _) => module[field].as_f64(),
        (Field::Curve, false) => module[field]["s"].as_f64(),
        (Field::Curve, true) => module[field]["n"].as_f64(),
        (Field::Color, _) => {
            let (gradient, channel) = field.rsplit_once('.').unwrap_or((field, ""));
            let index = ["r", "g", "b", "a"].iter().position(|c| *c == channel);
            index.and_then(|i| module[gradient][if min { "b" } else { "a" }][i].as_f64())
        }
    }
    .unwrap_or(0.0)
}

impl VivifyRenderer {
    /// Unity applies an Animator's ParticleSystem curves each frame.
    pub(in crate::vivify) fn particle_gates(&mut self, ii: usize, horizon: f32) {
        let inst = &self.instances[ii];
        let Some(scene) = inst.particles.as_ref() else {
            return;
        };
        let tables = &self.pack.tables;
        let mut driven: Vec<DrivenNode> = Vec::new();
        let mut frames: Vec<f64> = Vec::new();
        for (ai, (_, ci, paths)) in inst.animators.iter().enumerate() {
            let (Some(ctrl), Some(Some(plan))) =
                (tables.controllers.get(*ci), inst.machines.get(ai))
            else {
                continue;
            };
            let clips: Vec<usize> = ctrl
                .layers
                .iter()
                .flat_map(|l| l.states.iter())
                .filter_map(|st| st.clip)
                .collect();
            for &(what, module, fields, kind) in &DRIVEN {
                let names: Vec<[String; 2]> = fields
                    .iter()
                    .map(|f| [false, true].map(|min| binding(module, f, kind, min)))
                    .collect();
                let mut nodes: Vec<usize> = Vec::new();
                for &c in &clips {
                    for cv in &tables.clips[c].curves {
                        let AnimTarget::Particle(n) = &cv.target else {
                            continue;
                        };
                        if names.iter().flatten().any(|b| b == n) {
                            if let Some(&node) = paths.get(&cv.path) {
                                if !nodes.contains(&node) {
                                    nodes.push(node);
                                }
                            }
                        }
                    }
                }
                for node in nodes {
                    if scene.systems_of(node as u32).is_empty() {
                        continue;
                    }
                    let Some(tag) = inst.nodes[node].particle.as_ref().map(|p| &p.tag) else {
                        continue;
                    };
                    let steps = (horizon.min(animator::MAX_HORIZON) * 60.0).ceil() as usize;
                    let samples = if what == Driven::Rate {
                        if frames.is_empty() {
                            frames = self.animator_frames(ii, horizon);
                        }
                        frames.len()
                    } else {
                        steps + 1
                    };
                    let axes: Vec<[Vec<f64>; 2]> = fields
                        .iter()
                        .zip(&names)
                        .map(|(field, pair)| {
                            [0, 1].map(|m| {
                                let base = match what {
                                    Driven::Rate => {
                                        scene.systems[scene.systems_of(node as u32)[0]]
                                            .sim
                                            .own_rate()
                                    }
                                    _ => serialized(tag, module, field, kind, m == 1),
                                };
                                let keys: HashMap<usize, Vec<f32>> = clips
                                    .iter()
                                    .filter_map(|&c| {
                                        let cv = tables.clips[c].curves.iter().find(|cv| {
                                            matches!(&cv.target, AnimTarget::Particle(n) if *n == pair[m])
                                                && paths.get(&cv.path) == Some(&node)
                                        })?;
                                        Some((c, self.pack.floats(cv.keys)))
                                    })
                                    .collect();
                                if keys.is_empty() {
                                    vec![base; samples]
                                } else if what == Driven::Rate {
                                    let at: Vec<f32> = frames.iter().map(|&t| t as f32).collect();
                                    plan.sample_property_at(ctrl, &tables.clips, &keys, base, &at)
                                } else {
                                    plan.sample_property(ctrl, &tables.clips, &keys, base, 60.0, steps)
                                }
                            })
                        })
                        .collect();
                    let node = node as u32;
                    driven.retain(|d| !(d.what == what && d.node == node));
                    driven.push(DrivenNode { what, node, axes });
                }
            }
        }
        if driven.is_empty() {
            return;
        }
        let names: Vec<String> = driven
            .iter()
            .map(|d| self.instances[ii].nodes[d.node as usize].name.clone())
            .collect();
        let speed_frames: Vec<(u32, Vec<f64>, Vec<f64>)> = driven
            .iter()
            .filter(|d| d.what == Driven::Speed)
            .filter_map(|d| {
                let (times, speeds) = self.speed_frames(ii, d.node as usize, horizon)?;
                Some((d.node, times, speeds))
            })
            .collect();
        let mut notes = Vec::new();
        let scene = self.instances[ii].particles.as_mut().unwrap();
        for (DrivenNode { what, node, axes }, name) in driven.into_iter().zip(names) {
            match what {
                Driven::Rate => {
                    let si = scene.systems_of(node)[0];
                    let base = scene.systems[si].sim.own_rate();
                    let values = &axes[0][0];
                    if values.iter().any(|&v| v != base) {
                        scene.set_rate_profile_local(node, &frames, values);
                    }
                }
                Driven::Speed => scene.set_speed_profile(node, 1.0 / 60.0, &axes[0][0]),
                Driven::Looping => scene.set_looping_profile(node, 1.0 / 60.0, &axes[0][0]),
                Driven::Force => {
                    let forces = vectors(&axes, 0);
                    scene.set_force_profile(node, 1.0 / 60.0, &forces);
                }
                Driven::Module(p) => {
                    let (scalar, min_scalar) = (vectors(&axes, 0), vectors(&axes, 1));
                    if let Err(why) = scene.set_animated(node, p, 1.0 / 60.0, &scalar, &min_scalar)
                    {
                        notes.push(format!("{name}: an Animator's {p:?} not played: {why}"));
                    }
                }
            }
        }
        for (node, times, speeds) in speed_frames {
            scene.set_speed_frames(node, &times, &speeds);
        }
        for n in notes {
            if !self.log.contains(&n) {
                self.log.push(n);
            }
        }
    }

    fn speed_frames(&self, ii: usize, node: usize, horizon: f32) -> Option<(Vec<f64>, Vec<f64>)> {
        let frames = self.spawn_frames.as_ref()?;
        let inst = &self.instances[ii];
        let tag = &inst.nodes[node].particle.as_ref()?.tag;
        let start = inst.start as f64;
        let anim_zero = start - inst.lead.unwrap_or(0.0) as f64;
        let end = horizon.min(animator::MAX_HORIZON) as f64;
        let mut times: Vec<f64> = frames
            .times
            .iter()
            .flat_map(|&t| [t as f64 - start, t as f64 - anim_zero])
            .filter(|&p| (0.0..=end).contains(&p))
            .collect();
        times.sort_by(f64::total_cmp);
        times.dedup();
        let tables = &self.pack.tables;
        let at: Vec<f32> = times.iter().map(|&t| t as f32).collect();
        let base = serialized(tag, "", "simulationSpeed", Field::Float, false);
        let mut speeds = None;
        for (ai, (_, ci, paths)) in inst.animators.iter().enumerate() {
            let (Some(ctrl), Some(Some(plan))) =
                (tables.controllers.get(*ci), inst.machines.get(ai))
            else {
                continue;
            };
            let keys: HashMap<usize, Vec<f32>> = ctrl
                .layers
                .iter()
                .flat_map(|l| l.states.iter())
                .filter_map(|st| st.clip)
                .filter_map(|c| {
                    let cv = tables.clips[c].curves.iter().find(|cv| {
                        matches!(&cv.target, AnimTarget::Particle(n) if n == "simulationSpeed")
                            && paths.get(&cv.path) == Some(&node)
                    })?;
                    Some((c, self.pack.floats(cv.keys)))
                })
                .collect();
            if !keys.is_empty() {
                speeds = Some(plan.sample_property_at(ctrl, &tables.clips, &keys, base, &at));
            }
        }
        Some((times, speeds?))
    }
}

impl VivifyRenderer {
    /// From the spawn frame when a lead stepped the instance, else the next.
    pub(in crate::vivify) fn run_frames(&self, ii: usize, offset: f64) -> Vec<f64> {
        let times: &[f32] = match (&self.spawn_frames, &self.replay_frames) {
            (Some(f), _) => &f.times,
            (None, Some(t)) => t,
            (None, None) => return Vec::new(),
        };
        let inst = &self.instances[ii];
        let spawn = times.partition_point(|&t| t < inst.start);
        let from = if inst.lead.unwrap_or(0.0) > 0.0 {
            spawn
        } else {
            spawn + 1
        };
        times
            .iter()
            .skip(from)
            .map(|&t| t as f64 - inst.start as f64 + offset)
            .filter(|&c| c > 0.0)
            .collect()
    }

    /// A late-activated system's frame ends at `t`: its clock less the run time since each.
    pub(in crate::vivify) fn activated_frames(&self, clock: f64, t: f64, own: f64) -> Vec<f64> {
        let Some(f) = self.spawn_frames.as_ref() else {
            return Vec::new();
        };
        let mut out: Vec<f64> = f
            .run_before(t)
            .iter()
            .map(|r| clock - r * own)
            .take_while(|&c| c > 0.0)
            .collect();
        out.reverse();
        out
    }

    pub(in crate::vivify) fn event_horizon(&self, ei: usize) -> f32 {
        let ev = &self.show.prefabs[ei];
        ev.destroyed.map_or(animator::MAX_HORIZON, |d| d - ev.time)
    }

    fn animator_frames(&self, ii: usize, horizon: f32) -> Vec<f64> {
        let end = horizon.min(animator::MAX_HORIZON) as f64;
        let mut out = self.run_frames(ii, self.instances[ii].lead.unwrap_or(0.0) as f64);
        out.truncate(out.partition_point(|&t| t <= end));
        let last = out.last().copied().unwrap_or(0.0);
        let dt = PARAM_DT as f64;
        let n = ((end - last) / dt).ceil().max(1.0) as usize;
        out.extend((1..=n).map(|k| last + k as f64 * dt));
        out
    }
}

fn vectors(axes: &[[Vec<f64>; 2]], which: usize) -> Vec<[f64; 3]> {
    let n = axes.iter().map(|a| a[which].len()).max().unwrap_or(0);
    (0..n)
        .map(|i| {
            let mut v = [0.0; 3];
            for (c, a) in axes.iter().enumerate().take(3) {
                v[c] = a[which].get(i).or(a[which].last()).copied().unwrap_or(0.0);
            }
            v
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_fields_bind_max_and_min_colors() {
        let tag = serde_json::json!({"modules": {"InitialModule": {
            "startColor": {"m": 2, "a": [0.0, 0.0, 1.0, 1.0], "b": [1.0, 0.0, 0.0, 0.5]}}}});
        let max = binding("InitialModule", "startColor.g", Field::Color, false);
        let min = binding("InitialModule", "startColor.a", Field::Color, true);
        assert_eq!(max, "InitialModule.startColor.maxColor.g");
        assert_eq!(min, "InitialModule.startColor.minColor.a");
        let base =
            |field: &str, min: bool| serialized(&tag, "InitialModule", field, Field::Color, min);
        assert_eq!(base("startColor.b", false), 1.0);
        assert_eq!(base("startColor.r", true), 1.0);
        assert_eq!(base("startColor.a", true), 0.5);
    }

    #[test]
    fn rotation_by_speed_binds_its_curve() {
        let tag = serde_json::json!({"modules": {"RotationBySpeedModule": {
            "curve": {"m": 3, "n": 0.174533, "s": 0.0}}}});
        let field = |min| binding("RotationBySpeedModule", "curve", Field::Curve, min);
        assert_eq!(field(false), "RotationBySpeedModule.curve.scalar");
        assert_eq!(field(true), "RotationBySpeedModule.curve.minScalar");
        let n = serialized(&tag, "RotationBySpeedModule", "curve", Field::Curve, true);
        assert_eq!(n, 0.174533);
    }

    #[test]
    fn looping_binds_the_system_field() {
        assert_eq!(binding("", "looping", Field::Float, false), "looping");
        let tag = serde_json::json!({"looping": false});
        assert_eq!(serialized(&tag, "", "looping", Field::Float, false), 0.0);
    }
}
