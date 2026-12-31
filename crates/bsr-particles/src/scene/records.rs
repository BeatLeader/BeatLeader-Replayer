use super::ParticleScene;
use crate::rng::{generate_random, GAME_HASH_STABLE_RANDOM};
use crate::sim::{Alive, State};
use crate::vecmath::{look_rotation, quat_from_euler_deg, quat_rotate, Quaternion, Vector3};
use bytemuck::{Pod, Zeroable};

/// Billboard: center + color, (size, roll, frame), velocity / right, up; mesh: transform columns.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct ParticleInstance {
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub d: [f32; 4],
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

impl ParticleScene {
    /// applyActiveColorSpace linearizes the rgb bytes.
    pub(super) fn packed_color(&self, i: usize, color32: [u8; 4]) -> u32 {
        if self.systems[i].render.apply_color_space {
            static LINEAR: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
            let table = LINEAR.get_or_init(|| {
                std::array::from_fn(|v| {
                    ((srgb_to_linear(v as f64 / 255.0).clamp(0.0, 1.0) * 255.0 + 0.5) as u32)
                        .min(255)
                })
            });
            let linear = |v: u8| table[v as usize];
            linear(color32[0])
                | linear(color32[1]) << 8
                | linear(color32[2]) << 16
                | (color32[3] as u32) << 24
        } else {
            u32::from_le_bytes(color32)
        }
    }

    pub(super) fn size_scale(&self, i: usize, size_scale: &Vector3) -> f64 {
        if self.systems[i].sim.scaling_mode == 2 {
            1.0
        } else {
            (size_scale[0] + size_scale[1] + size_scale[2]) / 3.0
        }
    }

    pub(super) fn stream_data_record(
        &mut self,
        i: usize,
        a: &Alive,
        state: &State,
        rotation: &Quaternion,
    ) -> [[f32; 4]; 4] {
        let random_seed = self.systems[i].sim.random_seed_of(a.index, a.birth);
        let mut velocity = state.velocity;
        quat_rotate(rotation, &mut velocity);
        let x = if a.life > 0.0 {
            (a.age / a.life).min(1.0)
        } else {
            0.0
        };
        let random = |c: u32| {
            generate_random(random_seed, GAME_HASH_STABLE_RANDOM.wrapping_add(c), 0) as f32
        };
        let rotation_3d = if state.has_3d {
            state.rotation_3d
        } else {
            [0.0, 0.0, state.rotation]
        };
        let frame = if state.frame >= 0 {
            state.frame as f64 + state.frame_blend
        } else {
            0.0
        };
        [
            [
                velocity[0] as f32,
                velocity[1] as f32,
                velocity[2] as f32,
                x as f32,
            ],
            [random(0), random(1), random(2), random(3)],
            // Unity: the size streams carry the particle's size, without the transform's scale
            [
                state.size[0] as f32,
                state.size[1] as f32,
                state.size[2] as f32,
                if a.life > 0.0 {
                    (1.0 / a.life) as f32
                } else {
                    0.0
                },
            ],
            [
                rotation_3d[0] as f32,
                rotation_3d[1] as f32,
                rotation_3d[2] as f32,
                frame as f32,
            ],
        ]
    }

    pub(super) fn particle_record(
        &self,
        i: usize,
        world: Vector3,
        state: &State,
        color32: [u8; 4],
        rotation: &Quaternion,
        size_scale: &Vector3,
    ) -> ParticleInstance {
        let system = &self.systems[i];
        let render = &system.render;
        let packed = self.packed_color(i, color32);
        let factor = self.size_scale(i, size_scale);
        let (width, height) = (state.size[0] * factor, state.size[1] * factor);
        let a = [
            world[0] as f32,
            world[1] as f32,
            world[2] as f32,
            f32::from_bits(packed),
        ];
        let frame = state.frame as f32;
        if render.mode == 4 {
            return self.mesh_record(i, a, state, rotation, size_scale, width, frame);
        }
        let mut c = [0.0f32; 4];
        let mut d = [0.0f32; 4];
        if render.mode == 1 {
            let mut v = state.velocity;
            quat_rotate(rotation, &mut v);
            c = [v[0] as f32, v[1] as f32, v[2] as f32, 0.0];
        } else if render.mode == 0 && (render.align == 1 || render.align == 2) {
            // World alignment: rotation3D or align-to-direction, else world XY facing −Z
            let to_direction = !state.has_3d
                && system
                    .sim
                    .shape
                    .as_ref()
                    .is_some_and(|shape| shape.align_to_direction);
            let q = if state.has_3d {
                quat_from_euler_deg([
                    state.rotation_3d[0].to_degrees(),
                    state.rotation_3d[1].to_degrees(),
                    0.0,
                ])
            } else if to_direction {
                let mut direction = state.direction;
                quat_rotate(rotation, &mut direction);
                look_rotation(direction)
            } else {
                [0.0, 0.0, 0.0, 1.0]
            };
            let (mut right, mut up) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
            quat_rotate(&q, &mut right);
            quat_rotate(&q, &mut up);
            // Local alignment: that frame in the system's space, scaled per axis there
            if render.align == 2 && !to_direction {
                let factor = self.size_scale(i, size_scale);
                let axis_scale = if system.sim.scaling_mode != 2 && factor != 0.0 {
                    size_scale.map(|s| s / factor)
                } else {
                    [1.0; 3]
                };
                for v in [&mut right, &mut up] {
                    for a in 0..3 {
                        v[a] *= axis_scale[a];
                    }
                    quat_rotate(rotation, v);
                }
            }
            c = [right[0] as f32, right[1] as f32, right[2] as f32, 0.0];
            d = [up[0] as f32, up[1] as f32, up[2] as f32, 0.0];
        }
        ParticleInstance {
            a,
            b: [width as f32, height as f32, state.rotation as f32, frame],
            c,
            d,
        }
    }

    /// Facing is approximated by View for meshes.
    #[allow(clippy::too_many_arguments)]
    fn mesh_record(
        &self,
        i: usize,
        a: [f32; 4],
        state: &State,
        rotation: &Quaternion,
        size_scale: &Vector3,
        size: f64,
        frame: f32,
    ) -> ParticleInstance {
        let system = &self.systems[i];
        let align = system.render.align;
        // View and Local alignment: the system's scale per axis after the particle's rotation, before the camera's (5129a shards; a Chroma scale flattens)
        let local_scale =
            (matches!(align, 0 | 2 | 3) && system.sim.scaling_mode != 2).then_some(*size_scale);
        let factor = if local_scale.is_some() {
            1.0
        } else {
            size / if state.size[0] != 0.0 {
                state.size[0]
            } else {
                1.0
            }
        };
        let mesh_size = [
            state.size[0] * factor,
            state.size[1] * factor,
            state.size[2] * factor,
        ];
        // 2D rotation about Particle.axisOfRotation = normalize(Z × emission direction)
        let axis_length = if state.has_3d {
            0.0
        } else {
            state.direction[0].hypot(state.direction[1])
        };
        let q: Quaternion = if state.has_3d {
            // the game's mesh vertex routine composes the same ZXY quaternion
            quat_from_euler_deg([
                state.rotation_3d[0].to_degrees(),
                state.rotation_3d[1].to_degrees(),
                state.rotation_3d[2].to_degrees(),
            ])
        } else if axis_length > 1e-6 {
            let half_sin = (state.rotation / 2.0).sin() / axis_length;
            [
                -state.direction[1] * half_sin,
                state.direction[0] * half_sin,
                0.0,
                (state.rotation / 2.0).cos(),
            ]
        } else {
            quat_from_euler_deg([0.0, 0.0, state.rotation.to_degrees()])
        };
        // View / Facing: the camera's rotation in the shader
        let alignment: Quaternion = if align == 2 {
            *rotation
        } else {
            [0.0, 0.0, 0.0, 1.0]
        };
        let column = |axis: Vector3| -> [f32; 4] {
            let mut v = [
                axis[0] * mesh_size[0],
                axis[1] * mesh_size[1],
                axis[2] * mesh_size[2],
            ];
            quat_rotate(&q, &mut v);
            if let Some(scale) = local_scale {
                v = [v[0] * scale[0], v[1] * scale[1], v[2] * scale[2]];
            }
            quat_rotate(&alignment, &mut v);
            [v[0] as f32, v[1] as f32, v[2] as f32, 0.0]
        };
        let mut b = column([1.0, 0.0, 0.0]);
        b[3] = frame;
        ParticleInstance {
            a,
            b,
            c: column([0.0, 1.0, 0.0]),
            d: column([0.0, 0.0, 1.0]),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::scene::{NodePose, NodeView, ParticleScene};
    use glam::{Mat4, Vec3};
    use serde_json::json;

    #[test]
    fn size_streams_leave_out_the_transform_scale() {
        let tag = json!({"psys": {"lengthInSec": 5.0, "looping": true, "playOnAwake": true, "scalingMode": 1, "modules": {"InitialModule": {"maxNumParticles": 10.0, "startLifetime": {"m": 0, "s": 5.0}, "startSize": {"m": 0, "s": 0.01}}, "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 10.0}}}}});
        let views = [NodeView {
            name: "Extending Arrows",
            parent: None,
            extras: &tag,
        }];
        let mut scene = ParticleScene::new(&views, false, 1);
        scene.set_drawn(0, true);
        scene.set_stream_data(0, true);
        let pose = |_: u32| NodePose {
            world: Mat4::from_scale(Vec3::splat(3.0)),
            local_scale: Vec3::splat(3.0),
            visible: true,
        };
        let (mut out, mut ranges) = (Vec::new(), Vec::new());
        scene.frame(1.0, &pose, &mut out, &mut ranges);
        let (first, count) = ranges[0];
        assert!(count > 0);
        let stride = scene.systems[0].stride as usize;
        let drawn = stride - crate::scene::EXTRA_VEC4S as usize;
        for k in 0..count as usize {
            let record = &out[first as usize + k * stride..][..stride];
            assert!((record[1][0] - 0.03).abs() < 1e-6, "{record:?}");
            assert!((record[drawn + 2][0] - 0.01).abs() < 1e-6, "{record:?}");
        }
    }

    #[test]
    fn stable_random_streams_draw_from_the_particle_seed() {
        let tag = json!({"psys": {"lengthInSec": 5.0, "looping": true, "playOnAwake": true, "modules": {"InitialModule": {"maxNumParticles": 10.0, "startLifetime": {"m": 0, "s": 5.0}}, "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 10.0}}}}});
        let views = [NodeView {
            name: "Migrating Arrows",
            parent: None,
            extras: &tag,
        }];
        let mut scene = ParticleScene::new(&views, false, 1);
        scene.set_drawn(0, true);
        scene.set_stream_data(0, true);
        scene.debug = Some(Vec::new());
        let pose = |_: u32| NodePose {
            world: Mat4::IDENTITY,
            local_scale: Vec3::ONE,
            visible: true,
        };
        let (mut out, mut ranges) = (Vec::new(), Vec::new());
        scene.frame(1.0, &pose, &mut out, &mut ranges);
        let listed = scene.debug.take().unwrap();
        let (first, count) = ranges[0];
        assert!(count > 3 && listed.len() == count as usize);
        let stride = scene.systems[0].stride as usize;
        let drawn = stride - crate::scene::EXTRA_VEC4S as usize;
        for (k, (_, a, _, _)) in listed.iter().enumerate() {
            let record = &out[first as usize + k * stride..][..stride];
            let rs = scene.systems[0].sim.random_seed_of(a.index, a.birth);
            for c in 0..4 {
                let want = crate::rng::generate_random(rs, 0x3fb0_9a55 + c, 0) as f32;
                assert_eq!(record[drawn + 1][c as usize], want, "{k} {c}");
            }
        }
    }

    #[test]
    fn view_aligned_meshes_scale_after_the_particle_rotation() {
        let tag = json!({"psys": {"lengthInSec": 5.0, "looping": true, "playOnAwake": true, "scalingMode": 1, "moveWithTransform": 0, "renderer": {"m_RenderMode": 4, "m_RenderAlignment": 0}, "modules": {"InitialModule": {"maxNumParticles": 10.0, "startLifetime": {"m": 0, "s": 5.0}, "startSize": {"m": 0, "s": 2.0}}, "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 10.0}}}}});
        let views = [NodeView {
            name: "Tvs Particles",
            parent: None,
            extras: &tag,
        }];
        let mut scene = ParticleScene::new(&views, false, 1);
        scene.set_drawn(0, true);
        let scale = Vec3::new(1.0, 1.0, 4.0);
        let pose = |_: u32| NodePose {
            world: Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2) * Mat4::from_scale(scale),
            local_scale: scale,
            visible: true,
        };
        let (mut out, mut ranges) = (Vec::new(), Vec::new());
        scene.frame(1.0, &pose, &mut out, &mut ranges);
        let (first, count) = ranges[0];
        assert!(count > 0);
        let record = &out[first as usize..][..scene.systems[0].stride as usize];
        let want = [[2.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 8.0]];
        for (column, want) in record[1..4].iter().zip(want) {
            for a in 0..3 {
                assert!((column[a] - want[a]).abs() < 1e-5, "{record:?}");
            }
        }
    }
}
