//! Unity's per-particle RandN streams (UnityPlayer.dll 1.44.1) and a hash for unknown draws.

use std::cell::RefCell;

/// Draws per lane.
pub const GAME_STREAM_MAX: usize = 1 << 22;
const INIT_STATE_MULTIPLIER: u32 = 1_812_433_253;

/// murmur3 fmix32
fn fmix(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    h
}

/// The stand-in for a draw the game's streams don't identify.
pub fn hash_random(seed: u32, k: u64, channel: u32) -> f64 {
    let mut h = fmix(seed ^ 0x9e37_79b9);
    h = fmix(h ^ (k as u32).wrapping_mul(0x27d4_eb2d) ^ ((k >> 32) as u32));
    h = fmix(h ^ (channel + 1).wrapping_mul(0x1656_67b1));
    h as f64 / 4_294_967_296.0
}

/// FNV-1a over UTF-16 code units.
pub fn seed_from_string(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for c in s.encode_utf16() {
        h ^= c as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

pub mod channel {
    pub const LIFE: u32 = 1;
    pub const SPEED: u32 = 2;
    pub const SIZE: u32 = 3;
    pub const SIZE_Y: u32 = 4;
    pub const SIZE_Z: u32 = 5;
    pub const ROT: u32 = 6;
    pub const ROT_X: u32 = 7;
    pub const ROT_Y: u32 = 8;
    pub const FLIP: u32 = 9;
    pub const COLOR: u32 = 10;
    pub const SHAPE0: u32 = 11;
    pub const SHAPE1: u32 = 12;
    pub const SHAPE2: u32 = 13;
    pub const SHAPE3: u32 = 14;
    pub const SHAPE4: u32 = 15;
    pub const RAND_DIR0: u32 = 16;
    pub const RAND_DIR1: u32 = 17;
    pub const RAND_POS0: u32 = 18;
    pub const RAND_POS1: u32 = 19;
    pub const RAND_POS2: u32 = 20;
    pub const VOL_X: u32 = 21;
    pub const VOL_Y: u32 = 22;
    pub const VOL_Z: u32 = 23;
    pub const FORCE_X: u32 = 24;
    pub const FORCE_Y: u32 = 25;
    pub const FORCE_Z: u32 = 26;
    pub const ROT_OL: u32 = 27;
    pub const SIZE_OL: u32 = 30;
    pub const SIZE_OL_Y: u32 = 31;
    pub const SIZE_OL_Z: u32 = 32;
    pub const COL: u32 = 33;
    pub const UV_FRAME: u32 = 34;
    pub const UV_START: u32 = 35;
    pub const UV_ROW: u32 = 36;
    pub const NOISE: u32 = 37;
    pub const BURST: u32 = 38;
    pub const SUB: u32 = 39;
    pub const GRAV: u32 = 40;
    pub const SPEED_MOD: u32 = 42;
    pub const TRAIL: u32 = 48;
    pub const ORBITAL: u32 = 49;
    pub const COLLISION: u32 = 50;
    pub const ROTATION_BY_SPEED: u32 = 51;
}

// GenerateRandom's per-module constants
/// ParticleSystem::StartVelocity.
pub const GAME_HASH_START_SPEED: u32 = 0x96aa_4de3;
/// + when u > flipRotation (InitialModule::Start, RotationModule::UpdateTpl).
pub const GAME_HASH_FLIP: u32 = 0xff2b_b1a4;
/// One draw for x, y, z.
pub const GAME_HASH_ROTATION: u32 = 0x6aed_452e;
/// One draw for x, y, z.
pub const GAME_HASH_ROTATION_BY_SPEED: u32 = 0xdec4_aea1;
/// Outputs 0, 1, 2 = x, y, z.
pub const GAME_HASH_VELOCITY: u32 = 0xe0fb_d834;
/// ForceModule::UpdateTpl without randomizePerFrame: outputs 0, 1, 2 = x, y, z.
pub const GAME_HASH_FORCE: u32 = 0x1246_0f3b;
/// UpdateOrbitalAndRadialTpl's angular velocity: outputs 0, 1, 2 = x, y, z.
pub const GAME_HASH_ORBITAL: u32 = 0xd129_3bac;
/// Outputs 0, 1, 2 = x, y, z.
pub const GAME_HASH_ORBITAL_OFFSET: u32 = 0x348b_bbc3;
pub const GAME_HASH_RADIAL: u32 = 0xcab3_921d;
/// InitialModule::Update's gravityModifier.
pub const GAME_HASH_GRAVITY_MODIFIER: u32 = 0xe2b7_c3c3;
/// Lane 0's for its whole group.
pub const GAME_HASH_SPEED_MODIFIER: u32 = 0xba82_1f34;
pub const GAME_HASH_UV_FRAME: u32 = 0x1374_0583;
pub const GAME_HASH_UV_START: u32 = 0x56b3_dbb0;
pub const GAME_HASH_UV_ROW: u32 = 0xaf50_2044;
/// Outputs 0, 1, 2 = x, y, z.
pub const GAME_HASH_NOISE_STRENGTH: u32 = 0x3edc_ba94;
pub const GAME_HASH_NOISE_POSITION: u32 = 0xb77c_e39a;
pub const GAME_HASH_NOISE_ROTATION: u32 = 0xa92b_edcb;
/// ClampVelocityModule's limit (one draw for all axes) and drag.
pub const GAME_HASH_LIMIT_VELOCITY: u32 = 0x1337_1337;
pub const GAME_HASH_DRAG: u32 = 0xa679_0296;
/// TrailModule::CalculateLifetime.
pub const GAME_HASH_TRAIL_LIFETIME: u32 = 0x34bb_ab1b;
/// TrailModule::Update: a vertex only when the draw <= ratio.
pub const GAME_HASH_TRAIL_RATIO: u32 = 0x8abf_f360;
/// ConfigurePerParticleTrailParams: widthOverTrail, colorOverTrail, colorOverLifetime.
pub const GAME_HASH_TRAIL_WIDTH: u32 = 0xfedc_345b;
pub const GAME_HASH_TRAIL_COLOR: u32 = 0x6cf2_ac20;
pub const GAME_HASH_TRAIL_LIFE_COLOR: u32 = 0x591b_c05c;
/// The renderer's StableRandom vertex streams: component c draws output 0 at + c.
pub const GAME_HASH_STABLE_RANDOM: u32 = 0x3fb0_9a55;

/// UnityEngine.Random.InitState.
pub(crate) fn init_state(seed: u32) -> [u32; 4] {
    let x = seed;
    let y = x.wrapping_mul(INIT_STATE_MULTIPLIER).wrapping_add(1);
    let z = y.wrapping_mul(INIT_STATE_MULTIPLIER).wrapping_add(1);
    let w = z.wrapping_mul(INIT_STATE_MULTIPLIER).wrapping_add(1);
    [x, y, z, w]
}

#[inline]
pub(crate) fn xorshift(s: &mut [u32; 4]) -> u32 {
    let t = s[0] ^ (s[0] << 11);
    s[0] = s[1];
    s[1] = s[2];
    s[2] = s[3];
    s[3] = s[3] ^ (s[3] >> 19) ^ t ^ (t >> 8);
    s[3]
}

#[inline]
pub fn uniform(w: u32) -> f64 {
    (w & 0x7f_ffff) as f64 / 8_388_607.0
}

/// Output n of a fresh RandN.
pub(crate) fn random_word(seed: u32, n: u32) -> u32 {
    let mut s = init_state(seed);
    let mut w = 0;
    for _ in 0..=n {
        w = xorshift(&mut s);
    }
    w
}

/// GenerateRandom(randomSeed + c).
pub fn generate_random(rs: u32, c: u32, n: u32) -> f64 {
    uniform(random_word(rs.wrapping_add(c), n))
}

struct LaneStream {
    state: [u32; 4],
    outputs: Vec<u32>,
}

/// Lane streams per seed, shared: systems with one seed draw one layout, as in the game.
#[derive(Default)]
pub struct GameStreams {
    streams: RefCell<Vec<(u32, LaneStream)>>,
}

impl GameStreams {
    /// Lane L = seed + 367·L.
    pub fn raw(&self, seed: u32, i: i64) -> Option<u32> {
        if i < 0 || i as usize >= GAME_STREAM_MAX {
            return None;
        }
        let i = i as usize;
        let mut streams = self.streams.borrow_mut();
        let slot = match streams.iter().position(|e| e.0 == seed) {
            Some(p) => p,
            None => {
                streams.push((
                    seed,
                    LaneStream {
                        state: init_state(seed),
                        outputs: Vec::new(),
                    },
                ));
                streams.len() - 1
            }
        };
        let stream = &mut streams[slot].1;
        if stream.outputs.len() <= i {
            let want = (i + 1)
                .max(2 * stream.outputs.len())
                .clamp(4096, GAME_STREAM_MAX);
            stream.outputs.reserve(want - stream.outputs.len());
            while stream.outputs.len() < want {
                let w = xorshift(&mut stream.state);
                stream.outputs.push(w);
            }
        }
        Some(stream.outputs[i])
    }

    pub fn draw(&self, seed: u32, i: i64) -> f64 {
        self.raw(seed, i).map_or(-1.0, uniform)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequence_matches_fresh_hash() {
        // the stream's first output is GenerateRandom(seed + 0, output 0)
        let g = GameStreams::default();
        for seed in [0u32, 125, 151_909_703, 0xffff_ffff] {
            assert_eq!(g.draw(seed, 0), generate_random(seed, 0, 0));
            assert_eq!(g.draw(seed, 2), generate_random(seed, 0, 2));
        }
        assert_eq!(g.draw(1, -1), -1.0);
    }

    #[test]
    fn fnv() {
        let mut h: u32 = 0x811c_9dc5;
        for b in b"psys" {
            h ^= *b as u32;
            h = h.wrapping_mul(0x0100_0193);
        }
        assert_eq!(seed_from_string("psys"), h);
    }
}

#[derive(Default, Clone, Copy)]
pub struct IndexHasher(u64);

impl std::hash::Hasher for IndexHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ b as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

pub type IndexMap<V> =
    std::collections::HashMap<u64, V, std::hash::BuildHasherDefault<IndexHasher>>;
