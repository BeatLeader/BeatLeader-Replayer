use super::{History, NodePose, ParticleScene, HISTORY_STEP};
use crate::sim::{OrbitFrames, SystemFrame, GRAVITY};
use crate::trail::TRAIL_STRIDE;
use crate::vecmath::{quat_conjugate, quat_rotate, Quaternion, Vector3};
use glam::Mat4;

#[derive(Clone, Copy, Debug)]
pub(super) struct Placement {
    pub(super) position: Vector3,
    pub(super) rotation: Quaternion,
    pub(super) scale: Vector3,
    pub(super) size_scale: Vector3,
    pub(super) emitter_scale: Vector3,
    pub(super) frame: SystemFrame,
}

impl Placement {
    fn lerp(&self, b: &Placement, f: f64) -> Placement {
        let frame = self.frame.lerp(&b.frame, f);
        Placement {
            position: frame.position,
            rotation: frame.rotation,
            scale: frame.scale,
            size_scale: std::array::from_fn(|a| {
                self.size_scale[a] + (b.size_scale[a] - self.size_scale[a]) * f
            }),
            emitter_scale: std::array::from_fn(|a| {
                self.emitter_scale[a] + (b.emitter_scale[a] - self.emitter_scale[a]) * f
            }),
            frame,
        }
    }

    pub(super) fn place(&self, local: &Vector3) -> Vector3 {
        let mut v = *local;
        rotate_scale(&self.rotation, &self.scale, &mut v);
        [
            self.position[0] + v[0],
            self.position[1] + v[1],
            self.position[2] + v[2],
        ]
    }
}

pub(super) fn rotate_scale(rotation: &Quaternion, scale: &Vector3, v: &mut Vector3) {
    v[0] *= scale[0];
    v[1] *= scale[1];
    v[2] *= scale[2];
    quat_rotate(rotation, v);
}

/// A negative determinant flips x.
fn decompose(m: &Mat4) -> (Vector3, Quaternion, Vector3) {
    let (s, r, t) = m.to_scale_rotation_translation();
    (
        [t.x as f64, t.y as f64, t.z as f64],
        [r.x as f64, r.y as f64, r.z as f64, r.w as f64],
        [s.x as f64, s.y as f64, s.z as f64],
    )
}

impl ParticleScene {
    /// `ranges[i]` = (first vec4 of `out`, particle count).
    pub fn frame(
        &mut self,
        song_time: f64,
        pose: &dyn Fn(u32) -> NodePose,
        out: &mut Vec<[f32; 4]>,
        ranges: &mut Vec<(u32, u32)>,
    ) {
        self.frame_history(song_time, pose, None, out, ranges);
    }

    /// With a history a dead particle's trail stays until it expires (dieWithParticles off).
    pub fn frame_history(
        &mut self,
        song_time: f64,
        pose: &dyn Fn(u32) -> NodePose,
        history: Option<History>,
        out: &mut Vec<[f32; 4]>,
        ranges: &mut Vec<(u32, u32)>,
    ) {
        if history.is_some() {
            let reach: f64 = self
                .systems
                .iter()
                .filter(|s| s.drawn)
                .map(|s| {
                    s.sim.life_max
                        + s.trail.as_ref().map_or(0.0, |t| {
                            t.max_duration(s.sim.life_max, s.sim.trail_lifetime_peak())
                        })
                })
                .fold(0.0, f64::max);
            let oldest = ((song_time - reach - 1.0) / HISTORY_STEP).floor() as i64;
            let newest = (song_time / HISTORY_STEP).ceil() as i64 + 1;
            self.history_cache
                .retain(|k, _| k.1 >= oldest && k.1 <= newest);
        }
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
            let system = &self.systems[i];
            if !system.drawn {
                continue;
            }
            let node_pose = pose(system.node);
            if !node_pose.visible {
                continue;
            }
            let first = out.len() as u32;
            let trail_first = self.trail_out.len() as u32;
            let system_clock = match system.control_time {
                Some(None) => continue,
                Some(Some(local)) => local,
                None if system.event_spawn.is_some() => song_time,
                None => clock,
            };
            self.update_system(i, system_clock, &node_pose, pose, out, song_time, history);
            ranges[i] = (first, (out.len() as u32 - first) / self.systems[i].stride);
            self.trail_ranges[i] = (
                trail_first,
                (self.trail_out.len() as u32 - trail_first) / TRAIL_STRIDE,
            );
            let system = &mut self.systems[i];
            if let (Some(why), false) = (&system.sim.over_limit, system.limit_reported) {
                system.limit_reported = true;
                self.warnings
                    .push(format!("particle system {}: {why}; not drawn", system.path));
            }
        }
    }

    pub(super) fn placement(&self, i: usize, node_pose: &NodePose) -> Placement {
        let system = &self.systems[i];
        let (position, rotation, lossy) = decompose(&node_pose.world);
        let local = [
            node_pose.local_scale.x as f64,
            node_pose.local_scale.y as f64,
            node_pose.local_scale.z as f64,
        ];
        // Local: the system's own scale only; Hierarchy: lossy; Shape: the emitter's shape only
        let (scale, emitter_scale) = match system.sim.scaling_mode {
            1 => (local, [1.0; 3]),
            2 => ([1.0; 3], lossy),
            _ => (lossy, [1.0; 3]),
        };
        let size_scale = scale;
        let mut gravity = [0.0, -GRAVITY, 0.0];
        quat_rotate(&quat_conjugate(&rotation), &mut gravity);
        for a in 0..3 {
            gravity[a] /= if scale[a] != 0.0 { scale[a] } else { 1.0 };
        }
        Placement {
            position,
            rotation,
            scale,
            size_scale,
            emitter_scale,
            frame: SystemFrame {
                gravity_local: gravity,
                rotation,
                position,
                scale,
            },
        }
    }

    /// A birth takes the emitter's pose at its own instant, as the game's do.
    pub(super) fn placement_at(&mut self, i: usize, t: f64, history: History) -> Option<Placement> {
        let u = t / HISTORY_STEP;
        let k = u.floor();
        match (
            self.history_sample(i, k as i64, history),
            self.history_sample(i, k as i64 + 1, history),
        ) {
            (Some(a), Some(b)) => Some(a.lerp(&b, u - k)),
            (a, b) => a.or(b),
        }
    }

    pub(super) fn orbit_frames(
        &mut self,
        i: usize,
        song: f64,
        tau: f64,
        reach: f64,
        history: History,
    ) -> Option<OrbitFrames> {
        let system = &self.systems[i];
        let sim = &system.sim;
        if sim.simulation_space != 1
            || !sim.orbits()
            || system.parent.is_some()
            || system.speed_profile.is_some()
        {
            return None;
        }
        let ahead = sim.orbit_lead() + HISTORY_STEP;
        let first = ((song - reach) / HISTORY_STEP).floor() as i64 - 1;
        let last = ((song + ahead) / HISTORY_STEP).ceil() as i64 + 1;
        let samples: Vec<Option<SystemFrame>> = (first..=last)
            .map(|k| self.history_sample(i, k, history).map(|p| p.frame))
            .collect();
        if samples.windows(2).all(|w| w[0] == w[1]) {
            return None;
        }
        Some(OrbitFrames {
            first,
            step: HISTORY_STEP,
            lag: tau - song,
            samples,
        })
    }

    fn history_sample(&mut self, i: usize, step: i64, history: History) -> Option<Placement> {
        let key = (self.systems[i].node, step);
        if let Some(cached) = self.history_cache.get(&key) {
            return *cached;
        }
        let placement = history(key.0, step as f64 * HISTORY_STEP).map(|p| self.placement(i, &p));
        self.history_cache.insert(key, placement);
        placement
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::NodeView;
    use glam::{Quat, Vec3};
    use serde_json::json;

    #[test]
    fn a_birth_takes_the_emitter_pose_of_its_instant() {
        let tag = json!({"psys": {"lengthInSec": 5.0, "looping": true, "playOnAwake": true, "modules": {"InitialModule": {"maxNumParticles": 10.0, "startLifetime": {"m": 0, "s": 1.0}}, "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 2.0}}}}});
        let views = [NodeView {
            name: "LazerRotR",
            parent: None,
            extras: &tag,
        }];
        let mut scene = ParticleScene::new(&views, false, 1);
        let history = |_: u32, t: f64| {
            Some(NodePose {
                world: Mat4::from_rotation_translation(
                    Quat::from_rotation_y(2.0 * t as f32),
                    Vec3::new(0.0, 0.0, 27.0 - 102.0 * t as f32),
                ),
                local_scale: Vec3::ONE,
                visible: true,
            })
        };
        for t in [0.1, 0.1031, 0.1071, 0.15] {
            let p = scene.placement_at(0, t, &history).unwrap();
            let err = [
                p.position[2] - (27.0 - 102.0 * t),
                p.rotation[1] - t.sin(),
                p.rotation[3] - t.cos(),
            ];
            assert!(err.iter().all(|e| e.abs() < 1e-4), "{t}: {:?}", err);
        }
    }

    #[test]
    fn a_world_space_orbit_turns_in_the_emitter_frame_of_each_update() {
        let w = std::f64::consts::FRAC_PI_2;
        let tag = json!({"psys": {"lengthInSec": 5.0, "looping": false, "playOnAwake": true, "moveWithTransform": 1,
            "modules": {"InitialModule": {"maxNumParticles": 10.0, "startLifetime": {"m": 0, "s": 3.0}, "startSpeed": {"m": 0, "s": 0.0}},
            "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 0.0}, "m_Bursts": [{"countCurve": {"m": 0, "s": 1.0}, "cycleCount": 1, "probability": 1.0, "repeatInterval": 0.01, "time": 0.0}]},
            "VelocityModule": {"enabled": true, "orbitalY": {"m": 0, "s": w}, "orbitalOffsetX": {"m": 0, "s": -1.0}}}}});
        let views = [NodeView {
            name: "Flow01",
            parent: None,
            extras: &tag,
        }];
        let pose_at = |t: f64| NodePose {
            world: Mat4::from_rotation_translation(
                Quat::from_rotation_z(t as f32),
                Vec3::new(2.0 * t as f32, 0.0, 0.0),
            ),
            local_scale: Vec3::ONE,
            visible: true,
        };
        let history = |_: u32, t: f64| Some(pose_at(t));
        let song = 1.0;
        let drawn_at = |history: Option<History>| {
            let mut scene = ParticleScene::new(&views, false, 1);
            scene.set_drawn(0, true);
            scene.set_orbital(true);
            scene.set_control_time(0, Some(song));
            scene.debug = Some(Vec::new());
            let pose = |_: u32| pose_at(song);
            let (mut out, mut ranges) = (Vec::new(), Vec::new());
            scene.frame_history(song, &pose, history, &mut out, &mut ranges);
            let listed = scene.debug.take().unwrap();
            assert_eq!(listed.len(), 1);
            (listed[0].3, scene.systems[0].sim.path_step().unwrap())
        };
        let (drawn, h) = drawn_at(Some(&history));
        let frame = |t: f64| -> (Vector3, Quaternion) {
            (
                [2.0 * t, 0.0, 0.0],
                [0.0, 0.0, (t / 2.0).sin(), (t / 2.0).cos()],
            )
        };
        let turn = crate::vecmath::quat_from_euler_deg([0.0, (w * h).to_degrees(), 0.0]);
        let center = [-1.0, 0.0, 0.0];
        let update = |p: &Vector3, at: f64, moving: bool| -> Vector3 {
            let (x, q) = frame(if moving { at } else { 0.0 });
            let mut local: Vector3 = std::array::from_fn(|a| p[a] - x[a]);
            quat_rotate(&quat_conjugate(&q), &mut local);
            let mut rel: Vector3 = std::array::from_fn(|a| local[a] - center[a]);
            quat_rotate(&turn, &mut rel);
            let mut moved: Vector3 = std::array::from_fn(|a| center[a] + rel[a] - local[a]);
            quat_rotate(&q, &mut moved);
            std::array::from_fn(|a| p[a] + moved[a])
        };
        let u = song / h;
        let (jj, f) = (u.floor() as usize, u - u.floor());
        let path = |moving: bool| {
            let mut p = [0.0; 3];
            let mut at_jj = p;
            for j in 0..=jj {
                if j == jj {
                    at_jj = p;
                }
                p = update(&p, (j + 1) as f64 * h, moving);
            }
            std::array::from_fn(|a| at_jj[a] + (p[a] - at_jj[a]) * f)
        };
        let (want, born) = (path(true), path(false));
        let off = |x: &Vector3| (0..3).map(|a| (drawn[a] - x[a]).abs()).fold(0.0, f64::max);
        assert!(off(&want) < 2e-4, "{drawn:?} {want:?}");
        assert!(off(&born) > 0.5, "{drawn:?} {born:?}");
        let still = |_: u32, _: f64| Some(pose_at(song));
        for (history, moves) in [(&still as History, false), (&history, true)] {
            let mut scene = ParticleScene::new(&views, false, 1);
            scene.set_orbital(true);
            let frames = scene.orbit_frames(0, song, song, 3.0, history);
            assert_eq!(frames.is_some(), moves);
        }
    }

    #[test]
    fn shape_scaling_scales_the_emitter_shape_not_the_motion() {
        let tag = json!({"psys": {"lengthInSec": 5.0, "looping": false, "playOnAwake": true, "moveWithTransform": 0, "scalingMode": 2,
            "modules": {"InitialModule": {"maxNumParticles": 10.0, "startLifetime": {"m": 0, "s": 3.0}, "startSpeed": {"m": 0, "s": 10.0}},
            "ShapeModule": {"enabled": true, "type": 4, "radius": {"value": 0.0}, "angle": 0.0, "arc": {"value": 360.0}, "m_Position": [2.0, 0.0, 0.0]},
            "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 0.0}, "m_Bursts": [{"countCurve": {"m": 0, "s": 1.0}, "cycleCount": 1, "probability": 1.0, "repeatInterval": 0.01, "time": 0.0}]}}}});
        let views = [NodeView {
            name: "Whatevenisthisnoise",
            parent: None,
            extras: &tag,
        }];
        let mut scene = ParticleScene::new(&views, false, 1);
        scene.set_drawn(0, true);
        scene.debug = Some(Vec::new());
        let pose = |_: u32| NodePose {
            world: Mat4::from_scale_rotation_translation(
                Vec3::splat(0.5),
                Quat::IDENTITY,
                Vec3::new(0.0, 0.0, 40.0),
            ),
            local_scale: Vec3::splat(0.5),
            visible: true,
        };
        let (mut out, mut ranges) = (Vec::new(), Vec::new());
        scene.frame(1.0, &pose, &mut out, &mut ranges);
        let listed = scene.debug.take().unwrap();
        assert_eq!(listed.len(), 1);
        let (_, a, _, world) = &listed[0];
        assert!(a.age > 0.5, "{a:?}");
        let want = [1.0, 0.0, 40.0 + 10.0 * a.age];
        assert!(
            (0..3).all(|k| (world[k] - want[k]).abs() < 1e-4),
            "{world:?} vs {want:?}"
        );
    }
}
