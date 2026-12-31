use super::limited_path::LimitedTable;
use super::noise_path::FastNoise;
use super::step_store::StepStore;
use super::stepped_path::{OrbitRandoms, StepTable};
use super::Sim;
use crate::curve::curve_at;
use crate::rng::{
    channel, generate_random, hash_random, GAME_HASH_FLIP, GAME_HASH_FORCE,
    GAME_HASH_GRAVITY_MODIFIER, GAME_HASH_ROTATION, GAME_HASH_ROTATION_BY_SPEED,
    GAME_HASH_SPEED_MODIFIER, GAME_HASH_START_SPEED, GAME_HASH_UV_FRAME, GAME_HASH_UV_ROW,
    GAME_HASH_UV_START, GAME_HASH_VELOCITY,
};
use crate::shape;
use crate::vecmath::Vector3;

pub(super) struct ParticleInit {
    pub(super) birth: f64,
    pub(super) position: Vector3,
    pub(super) direction: Vector3,
    pub(super) speed: f64,
    pub(super) size: Vector3,
    pub(super) rotation: f64,
    pub(super) rotation_x: f64,
    pub(super) rotation_y: f64,
    pub(super) start_color: [u8; 4],
    pub(super) velocity_random: Vector3,
    pub(super) force_random: Vector3,
    pub(super) speed_modifier_random: f64,
    pub(super) rotation_random: f64,
    pub(super) rotation_sign: f64,
    pub(super) rotation_by_speed_random: f64,
    pub(super) uv_frame_random: f64,
    pub(super) uv_start_random: f64,
    pub(super) uv_row_random: f64,
    pub(super) orbit_random: OrbitRandoms,
    pub(super) gravity_random: f64,
    pub(super) random_seed: u32,
    pub(super) index: u64,
    pub(super) noise_table: StepStore,
    pub(super) fast_noise: FastNoise,
    pub(super) orbit_table: StepTable,
    pub(super) limited_table: LimitedTable,
}

impl Sim {
    pub(super) fn particle_init(&mut self, k: u64, birth: f64, loop_time: f64) -> usize {
        self.seen_births = (self.seen_births.0.min(birth), self.seen_births.1.max(birth));
        let slot = self.entry_index.get(&k).map(|&initial| initial as usize);
        if let Some(initial) = slot {
            if self.entries[initial].birth == birth {
                return initial;
            }
        }
        let seed = self.seed;
        // Particle.randomSeed feeds the modules' GenerateRandom draws
        let place = if self.burst_seed.is_some() || self.game_sequence.is_some() {
            self.stream_place(k, None)
        } else {
            None
        };
        let streams = &self.streams;
        let (block_base, lane_seed) = place.map_or((0, 0), |l| (l.block_base, l.seed));
        let particle_seed: u32 = match place {
            Some(l) => streams
                .raw(lane_seed, l.random_seed_draw)
                .unwrap_or(u32::MAX),
            None => (hash_random(seed, k, channel::NOISE) * 4_294_967_296.0).floor() as u32,
        };
        let mut shape_values = [0.0; 7];
        let shape_draws = place.is_some_and(|l| {
            l.shape_block >= 0
                && shape::game_shape_draws(
                    self.shape.as_ref(),
                    streams,
                    l.shape_seed,
                    l.shape_block,
                    &mut shape_values,
                ) > 0
        });
        let (mut pos, mut dir) = ([0.0; 3], [0.0, 0.0, 1.0]);
        let animated_shape = self
            .animated
            .shape_angle
            .as_ref()
            .zip(self.shape.as_ref())
            .map(|(a, s)| shape::Shape {
                angle: a.at(self.profile_time(birth), 0).0,
                ..s.clone()
            });
        shape::sample(
            animated_shape.as_ref().or(self.shape.as_ref()),
            seed,
            k,
            &mut pos,
            &mut dir,
            shape_draws.then_some(&shape_values),
            self.batch_slot(k, birth),
        );
        for a in 0..3 {
            pos[a] *= self.emitter_scale[a];
        }
        if let Some(m) = &self.emission_rotation {
            let turn =
                |v: &Vector3| [0, 1, 2].map(|r| m[0][r] * v[0] + m[1][r] * v[1] + m[2][r] * v[2]);
            pos = turn(&pos);
            dir = turn(&dir);
        }
        let from_streams = place.is_some();
        let draw = |slot: i64, chn: u32| {
            if from_streams {
                streams.draw(lane_seed, block_base + slot)
            } else {
                hash_random(seed, k, chn)
            }
        };
        let initial = &self.initial;
        let speed = curve_at(
            initial.start_speed.as_ref(),
            loop_time,
            if from_streams {
                generate_random(particle_seed, GAME_HASH_START_SPEED, 0)
            } else {
                hash_random(seed, k, channel::SPEED)
            },
        );
        let s0 = curve_at(
            initial.start_size.as_ref(),
            loop_time,
            draw(2, channel::SIZE),
        );
        let size = [
            s0,
            if initial.size_3d {
                curve_at(
                    initial.start_size_y.as_ref(),
                    loop_time,
                    draw(3, channel::SIZE_Y),
                )
            } else {
                s0
            },
            if initial.size_3d {
                curve_at(
                    initial.start_size_z.as_ref(),
                    loop_time,
                    draw(4, channel::SIZE_Z),
                )
            } else {
                s0
            },
        ];
        let rotation_slot = self.initial_block_len - 2 - if initial.rotation_3d { 2 } else { 0 };
        let mut rot = self.start_rotation_at(
            initial.start_rotation.as_ref(),
            2,
            birth,
            loop_time,
            draw(rotation_slot, channel::ROT),
        );
        let flip = initial.flip_rotation;
        let mut rot_sign = 1.0;
        if from_streams {
            rot_sign = if generate_random(particle_seed, GAME_HASH_FLIP, 0) > flip {
                1.0
            } else {
                -1.0
            };
        } else if flip != 0.0 && hash_random(seed, k, channel::FLIP) < flip {
            rot_sign = -1.0;
        }
        rot *= rot_sign;
        let (mut rot_x, mut rot_y) = (0.0, 0.0);
        if initial.rotation_3d {
            rot_x = rot_sign
                * self.start_rotation_at(
                    initial.start_rotation_x.as_ref(),
                    0,
                    birth,
                    loop_time,
                    draw(rotation_slot + 1, channel::ROT_X),
                );
            rot_y = rot_sign
                * self.start_rotation_at(
                    initial.start_rotation_y.as_ref(),
                    1,
                    birth,
                    loop_time,
                    draw(rotation_slot + 2, channel::ROT_Y),
                );
        }
        let start_color32 = self
            .start_color_at(
                birth,
                loop_time,
                draw(self.initial_block_len - 1, channel::COLOR),
            )
            .map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8);
        let r_vol = if from_streams {
            [
                generate_random(particle_seed, GAME_HASH_VELOCITY, 0),
                generate_random(particle_seed, GAME_HASH_VELOCITY, 1),
                generate_random(particle_seed, GAME_HASH_VELOCITY, 2),
            ]
        } else {
            [
                hash_random(seed, k, channel::VOL_X),
                hash_random(seed, k, channel::VOL_Y),
                hash_random(seed, k, channel::VOL_Z),
            ]
        };
        // VelocityModule::Update splats lane 0's draw over an update group's 4 particles
        let r_sm = if from_streams {
            let base_rs = match self.burst_seed {
                Some(bs) => streams
                    .raw(bs, place.unwrap().random_seed_draw)
                    .unwrap_or(u32::MAX),
                None => particle_seed,
            };
            generate_random(base_rs, GAME_HASH_SPEED_MODIFIER, 0)
        } else {
            hash_random(seed, k, channel::SPEED_MOD)
        };
        let entry = ParticleInit {
            birth,
            position: pos,
            direction: dir,
            speed,
            size,
            rotation: rot,
            rotation_x: rot_x,
            rotation_y: rot_y,
            start_color: start_color32,
            velocity_random: r_vol,
            force_random: if from_streams {
                std::array::from_fn(|a| generate_random(particle_seed, GAME_HASH_FORCE, a as u32))
            } else {
                [channel::FORCE_X, channel::FORCE_Y, channel::FORCE_Z]
                    .map(|c| hash_random(seed, k, c))
            },
            speed_modifier_random: r_sm,
            rotation_random: if from_streams {
                generate_random(particle_seed, GAME_HASH_ROTATION, 0)
            } else {
                hash_random(seed, k, channel::ROT_OL)
            },
            rotation_sign: rot_sign,
            rotation_by_speed_random: if from_streams {
                generate_random(particle_seed, GAME_HASH_ROTATION_BY_SPEED, 0)
            } else {
                hash_random(seed, k, channel::ROTATION_BY_SPEED)
            },
            uv_frame_random: if from_streams {
                generate_random(particle_seed, GAME_HASH_UV_FRAME, 0)
            } else {
                hash_random(seed, k, channel::UV_FRAME)
            },
            uv_start_random: if from_streams {
                generate_random(particle_seed, GAME_HASH_UV_START, 0)
            } else {
                hash_random(seed, k, channel::UV_START)
            },
            uv_row_random: if from_streams {
                generate_random(particle_seed, GAME_HASH_UV_ROW, 0)
            } else {
                hash_random(seed, k, channel::UV_ROW)
            },
            orbit_random: if from_streams {
                OrbitRandoms::game(particle_seed)
            } else {
                OrbitRandoms::shared(hash_random(seed, k, channel::ORBITAL))
            },
            gravity_random: if from_streams {
                generate_random(particle_seed, GAME_HASH_GRAVITY_MODIFIER, 0)
            } else {
                hash_random(seed, k, channel::GRAV)
            },
            random_seed: particle_seed,
            index: k,
            noise_table: StepStore::default(),
            fast_noise: FastNoise::default(),
            orbit_table: StepTable::default(),
            limited_table: LimitedTable::default(),
        };
        match slot {
            Some(initial) => {
                self.entries[initial] = entry;
                initial
            }
            None => {
                self.entries.push(entry);
                self.entry_index.insert(k, (self.entries.len() - 1) as u32);
                self.entries.len() - 1
            }
        }
    }
}
