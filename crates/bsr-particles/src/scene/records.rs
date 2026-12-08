use super::ParticleScene;
use crate::rng::{channel, hash_random};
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
        &self,
        i: usize,
        a: &Alive,
        state: &State,
        rotation: &Quaternion,
        size_scale: &Vector3,
    ) -> [[f32; 4]; 4] {
        let system = &self.systems[i];
        let mut velocity = state.velocity;
        quat_rotate(rotation, &mut velocity);
        let x = if a.life > 0.0 {
            (a.age / a.life).min(1.0)
        } else {
            0.0
        };
        let random =
            |c: u32| hash_random(system.sim.seed, a.index, channel::STREAM_RANDOM + c) as f32;
        let factor = self.size_scale(i, size_scale);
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
            [
                (state.size[0] * factor) as f32,
                (state.size[1] * factor) as f32,
                (state.size[2] * factor) as f32,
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
        } else if render.mode == 0 && render.align == 1 {
            // World alignment: rotation3D or align-to-direction, else world XY facing −Z
            let q = if state.has_3d {
                quat_from_euler_deg([
                    state.rotation_3d[0].to_degrees(),
                    state.rotation_3d[1].to_degrees(),
                    0.0,
                ])
            } else if system
                .sim
                .shape
                .as_ref()
                .is_some_and(|shape| shape.align_to_direction)
            {
                let mut direction = state.direction;
                quat_rotate(rotation, &mut direction);
                look_rotation(direction)
            } else {
                [0.0, 0.0, 0.0, 1.0]
            };
            let (mut right, mut up) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
            quat_rotate(&q, &mut right);
            quat_rotate(&q, &mut up);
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
        // Local alignment: the system's scale per axis after the rotation (a Chroma scale flattens)
        let local_scale = (align == 2 && system.sim.scaling_mode != 2).then_some(*size_scale);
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
