use super::{History, NodePose, ParticleScene, HISTORY_STEP};
use crate::sim::{SystemFrame, GRAVITY};
use crate::trail::TRAIL_STRIDE;
use crate::vecmath::{quat_conjugate, quat_rotate, Quaternion, Vector3};
use glam::Mat4;

#[derive(Clone, Copy, Debug)]
pub(super) struct Placement {
    pub(super) position: Vector3,
    pub(super) rotation: Quaternion,
    pub(super) scale: Vector3,
    pub(super) size_scale: Vector3,
    pub(super) frame: SystemFrame,
}

impl Placement {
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
                        + s.trail
                            .as_ref()
                            .map_or(0.0, |t| t.max_duration(s.sim.life_max))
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
        // Local: the system's own scale only; Hierarchy / Shape: lossy
        let scale = if system.sim.scaling_mode == 1 {
            local
        } else {
            lossy
        };
        let size_scale = if system.sim.scaling_mode == 2 {
            [1.0; 3]
        } else {
            scale
        };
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
            frame: SystemFrame {
                gravity_local: gravity,
                rotation,
                position,
                scale,
            },
        }
    }

    pub(super) fn placement_at(&mut self, i: usize, t: f64, history: History) -> Option<Placement> {
        let node = self.systems[i].node;
        let key = (node, (t / HISTORY_STEP).round() as i64);
        if let Some(cached) = self.history_cache.get(&key) {
            return *cached;
        }
        let placement = history(node, key.1 as f64 * HISTORY_STEP).map(|p| self.placement(i, &p));
        self.history_cache.insert(key, placement);
        placement
    }
}
