use super::particle_init::ParticleInit;
use super::{Sim, SystemFrame};
use crate::curve::{curve_at, curve_is_zero, gradient_at, integral_at};
use crate::rng::{channel, hash_random};
use crate::vecmath::{quat_conjugate, quat_rotate, Vector3};

#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    pub position: Vector3,
    pub direction: Vector3,
    pub velocity: Vector3,
    pub size: Vector3,
    pub rotation: f64,
    pub rotation_3d: Vector3,
    pub has_3d: bool,
    pub color: [f64; 4],
    pub color32: [u8; 4],
    pub frame: i64,
    /// The AnimBlend vertex stream.
    pub frame_blend: f64,
    pub start_color32: [u8; 4],
    pub color_over_lifetime_bytes: Option<[i32; 4]>,
}

impl Sim {
    pub fn state(
        &mut self,
        k: u64,
        birth: f64,
        age: f64,
        life: f64,
        system_frame: &SystemFrame,
    ) -> State {
        let seed = self.seed;
        let x = if life > 0.0 {
            (age / life).min(1.0)
        } else {
            0.0
        };
        let (entry, _, pos, vel, [nrx, nry, nrz]) = self.path(k, birth, age, life, system_frame);
        let mut out = State {
            frame: -1,
            position: pos,
            velocity: vel,
            ..Default::default()
        };
        let particle: &ParticleInit = &self.entries[entry];
        out.direction = particle.direction;
        self.finish_state(particle, k, seed, x, life, age, nrx, nry, nrz, &mut out);
        out
    }

    pub fn position_at(
        &mut self,
        k: u64,
        birth: f64,
        age: f64,
        life: f64,
        system_frame: &SystemFrame,
    ) -> Vector3 {
        self.path(k, birth, age, life, system_frame).2
    }

    pub(super) fn path(
        &mut self,
        k: u64,
        birth: f64,
        age: f64,
        life: f64,
        system_frame: &SystemFrame,
    ) -> (usize, f64, Vector3, Vector3, [f64; 3]) {
        let loop_time = self.loop_time(birth);
        let entry = self.particle_init(k, birth, loop_time);
        let limited = self.steps_velocity();
        let orbits =
            (self.orbital_on && self.orbital.is_some()) || self.has_fields() || self.collides();
        if self.fast_noise_step.is_some() && !limited && !orbits {
            let mut current = self.entries[entry].fast_noise;
            let noise = self.fast_noise_at(
                birth,
                &self.entries[entry],
                &mut current,
                loop_time,
                age,
                life,
                system_frame,
            );
            self.entries[entry].fast_noise = current;
            let (pos, vel, turn) = self.path_end(
                entry,
                loop_time,
                birth,
                age,
                life,
                system_frame,
                Some(noise),
                None,
            );
            return (entry, loop_time, pos, vel, turn);
        }
        let mut noise_table = std::mem::take(&mut self.entries[entry].noise_table);
        let in_path = self.noise_in_path() || limited;
        let noise = (self.noise.is_some()
            && !(in_path
                && self.noise.as_ref().is_some_and(|n| {
                    n.rotation_amount.is_none() || curve_is_zero(n.rotation_amount.as_ref())
                })))
        .then(|| {
            self.noise_at(
                birth,
                &self.entries[entry],
                &mut noise_table,
                loop_time,
                age,
                life,
                system_frame,
            )
        });
        let noise = if in_path {
            noise.map(|noise_offset| {
                [
                    0.0,
                    0.0,
                    0.0,
                    noise_offset[3],
                    noise_offset[4],
                    noise_offset[5],
                ]
            })
        } else {
            noise
        };
        if limited {
            let mut table = std::mem::take(&mut self.entries[entry].limited_table);
            let point = self.limited_at(
                &self.entries[entry],
                &mut table,
                loop_time,
                age,
                life,
                system_frame,
            );
            self.entries[entry].limited_table = table;
            self.entries[entry].noise_table = noise_table;
            let noise_turn = noise.map_or([0.0; 3], |n| [n[3], n[4], n[5]]);
            let turn = std::array::from_fn(|a| noise_turn[a] + point.turn[a]);
            return (entry, loop_time, point.position, point.velocity, turn);
        }
        let orbit = if orbits {
            let mut orbit_table = std::mem::take(&mut self.entries[entry].orbit_table);
            let offset = self.orbit_at(
                k,
                &self.entries[entry],
                &mut orbit_table,
                self.noise.is_some().then_some(&mut noise_table),
                loop_time,
                age,
                life,
                system_frame,
            );
            self.entries[entry].orbit_table = orbit_table;
            Some(offset)
        } else {
            None
        };
        self.entries[entry].noise_table = noise_table;
        let (pos, vel, turn) = self.path_end(
            entry,
            loop_time,
            birth,
            age,
            life,
            system_frame,
            noise,
            orbit,
        );
        (entry, loop_time, pos, vel, turn)
    }

    #[allow(clippy::too_many_arguments)]
    fn path_end(
        &self,
        entry: usize,
        loop_time: f64,
        birth: f64,
        age: f64,
        life: f64,
        system_frame: &SystemFrame,
        noise: Option<[f64; 6]>,
        orbit: Option<[f64; 6]>,
    ) -> (Vector3, Vector3, [f64; 3]) {
        let particle: &ParticleInit = &self.entries[entry];
        let (mut pos, mut vel) = ([0.0; 3], [0.0; 3]);
        let terms = self.motion_terms(particle, age, life, system_frame);
        self.motion_with(
            particle,
            loop_time,
            age,
            life,
            system_frame,
            &terms,
            &mut pos,
            &mut vel,
        );
        if orbit.is_none() {
            let lag = self.linear_left_sum_lag(particle, age, life, system_frame, &terms);
            for a in 0..3 {
                pos[a] += lag[a];
            }
        }
        if let Some(profile) = &self.force_profile {
            let (mut d, mut v) = profile.effect(birth - self.prewarm_span + self.force_origin, age);
            if self
                .force_over_lifetime
                .as_ref()
                .is_some_and(|f| f.world_space)
            {
                let q = quat_conjugate(&system_frame.rotation);
                quat_rotate(&q, &mut d);
                quat_rotate(&q, &mut v);
            }
            for c in 0..3 {
                pos[c] += d[c];
                vel[c] += v[c];
            }
        }
        let mut turn = [0.0; 3];
        if let Some(noise_offset) = noise {
            pos[0] += noise_offset[0];
            pos[1] += noise_offset[1];
            pos[2] += noise_offset[2];
            turn = [noise_offset[3], noise_offset[4], noise_offset[5]];
        }
        if let Some(stepped) = orbit {
            for a in 0..3 {
                pos[a] += stepped[a];
                vel[a] += stepped[3 + a];
            }
        }
        (pos, vel, turn)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish_state(
        &self,
        particle: &ParticleInit,
        k: u64,
        seed: u32,
        x: f64,
        life: f64,
        age: f64,
        nrx: f64,
        nry: f64,
        nrz: f64,
        out: &mut State,
    ) {
        out.size = particle.size;
        if let Some(size_module) = &self.size_over_lifetime {
            let rs = hash_random(seed, k, channel::SIZE_OL);
            if size_module.separate_axes {
                out.size[0] *= curve_at(size_module.curve.as_ref(), x, rs);
                out.size[1] *= curve_at(
                    size_module.y.as_ref(),
                    x,
                    hash_random(seed, k, channel::SIZE_OL_Y),
                );
                out.size[2] *= curve_at(
                    size_module.z.as_ref(),
                    x,
                    hash_random(seed, k, channel::SIZE_OL_Z),
                );
            } else {
                let f = curve_at(size_module.curve.as_ref(), x, rs);
                out.size = [out.size[0] * f, out.size[1] * f, out.size[2] * f];
            }
        }
        let mut rot = particle.rotation + nrz;
        let mut rot_x = particle.rotation_x + nrx;
        let mut rot_y = particle.rotation_y + nry;
        if let Some(rotation_module) = &self.rotation_over_lifetime {
            // the game's dumps: angularVelocity3D x = y = z
            let (r, sign) = (particle.rotation_random, particle.rotation_sign);
            rot +=
                sign * integral_at(
                    rotation_module.curve.as_ref(),
                    rotation_module.curve_integrals.as_ref(),
                    x,
                    r,
                    1,
                ) * life;
            if rotation_module.x.is_some() {
                rot_x +=
                    sign * integral_at(
                        rotation_module.x.as_ref(),
                        rotation_module.x_integrals.as_ref(),
                        x,
                        r,
                        1,
                    ) * life;
            }
            if rotation_module.y.is_some() {
                rot_y +=
                    sign * integral_at(
                        rotation_module.y.as_ref(),
                        rotation_module.y_integrals.as_ref(),
                        x,
                        r,
                        1,
                    ) * life;
            }
        }
        let [spin_x, spin_y, spin] = self.rotation_by_speed_turn(particle, age);
        rot_x += spin_x;
        rot_y += spin_y;
        rot += spin;
        out.rotation = rot;
        if self.rotation_3d {
            out.rotation_3d = [rot_x, rot_y, rot];
            out.has_3d = true;
        }
        // ColorModule::Update multiplies a Blend gradient's bytes in; other modes the float value
        out.start_color32 = particle.start_color;
        out.color_over_lifetime_bytes =
            self.color_over_lifetime
                .as_ref()
                .map(|_| match &self.color_over_lifetime_bytes {
                    Some(o) => o.eval(x),
                    None => gradient_at(
                        self.color_over_lifetime.as_ref(),
                        x,
                        hash_random(seed, k, channel::COL),
                    )
                    .map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as i32),
                });
        out.color32 = self.shade(particle.start_color, out.color_over_lifetime_bytes);
        out.color = out.color32.map(|b| b as f64 / 255.0);
        (out.frame, out.frame_blend) = if self.texture_sheet.is_some() {
            self.sheet_frame(particle, age, x)
        } else {
            (-1, 0.0)
        };
    }

    /// finish_state keeps its own copy: routing the drawn size through here changes bits.
    pub(super) fn size_at(&self, particle: &ParticleInit, x: f64) -> Vector3 {
        let (seed, k) = (self.seed, particle.index);
        let mut size = particle.size;
        if let Some(size_module) = &self.size_over_lifetime {
            let rs = hash_random(seed, k, channel::SIZE_OL);
            if size_module.separate_axes {
                size[0] *= curve_at(size_module.curve.as_ref(), x, rs);
                size[1] *= curve_at(
                    size_module.y.as_ref(),
                    x,
                    hash_random(seed, k, channel::SIZE_OL_Y),
                );
                size[2] *= curve_at(
                    size_module.z.as_ref(),
                    x,
                    hash_random(seed, k, channel::SIZE_OL_Z),
                );
            } else {
                let f = curve_at(size_module.curve.as_ref(), x, rs);
                size = [size[0] * f, size[1] * f, size[2] * f];
            }
        }
        size
    }

    pub fn shade(&self, start: [u8; 4], color_over_lifetime: Option<[i32; 4]>) -> [u8; 4] {
        let color = self.start_color_override.unwrap_or(start);
        match color_over_lifetime {
            Some(gradient) => [0, 1, 2, 3].map(|i| {
                let v = color[i] as i32 * gradient[i] + 128;
                ((v + (v >> 8)) >> 8) as u8
            }),
            None => color,
        }
    }

    /// TextureSheetAnimation.
    pub(super) fn sheet_frame(&self, particle: &ParticleInit, age: f64, x: f64) -> (i64, f64) {
        let sheet = self.texture_sheet.as_ref().unwrap();
        let tiles_x = sheet.tiles_x.max(1);
        let tiles_y = sheet.tiles_y.max(1);
        let single = sheet.animation_type == 1 && sheet.sprites == 0;
        let n = if sheet.sprites > 0 {
            sheet.sprites
        } else if single {
            tiles_x
        } else {
            tiles_x * tiles_y
        };
        let start = curve_at(sheet.start_frame.as_ref(), 0.0, particle.uv_start_random);
        let raw = if sheet.time_mode == 2 {
            start * n as f64 + age * sheet.fps
        } else {
            let cycles = sheet.cycles.max(1e-6);
            let xc = (x * cycles) % 1.0;
            (curve_at(sheet.frame_over_time.as_ref(), xc, particle.uv_frame_random) + start)
                * n as f64
        };
        let f = raw.floor();
        let blend = raw - f;
        let f = ((f as i64 % n) + n) % n;
        if single {
            let row = if sheet.row_mode == 1 {
                (particle.uv_row_random * tiles_y as f64).floor() as i64
            } else {
                sheet.row_index
            };
            return (row.min(tiles_y - 1) * tiles_x + f, blend);
        }
        (f, blend)
    }
}
