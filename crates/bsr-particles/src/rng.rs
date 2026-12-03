//! The particle randoms: Unity's per-particle generators (read from UnityPlayer.dll 1.44.1), and a hash stand-in for
//! every draw whose place in the game's streams is not known.
//!
//! RandN: xorshift128 on 4 SIMD lanes, seeded like UnityEngine.Random.InitState, uniform = (w & 0x7fffff) / 8388607.
//! InitialModule and ShapeModule each own one, reset to the same lanes (lane L = seed + 367·L). Every other per-particle
//! random is GenerateRandom: the first output of a FRESH RandN seeded with Particle.randomSeed + a per-module constant
//! ([`GAME_HASH_*`]); consecutive outputs give the VelocityModule's x, y, z.

use std::cell::RefCell;

/// The longest per-seed stream kept (draws per lane).
pub const GAME_SEQ_MAX: usize = 1 << 22;
const GAME_MUL: u32 = 1_812_433_253;

/// 32-bit finalizer (murmur3 fmix32).
fn fmix(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    h
}

/// Uniform [0, 1) from (seed, particle index, channel): the stand-in for a draw the game streams don't identify.
pub fn rnd(seed: u32, k: u64, ch: u32) -> f64 {
    let mut h = fmix(seed ^ 0x9e37_79b9);
    h = fmix(h ^ (k as u32).wrapping_mul(0x27d4_eb2d) ^ ((k >> 32) as u32));
    h = fmix(h ^ (ch + 1).wrapping_mul(0x1656_67b1));
    h as f64 / 4_294_967_296.0
}

/// FNV-1a over the string's UTF-16 code units.
pub fn seed_from_string(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for c in s.encode_utf16() {
        h ^= c as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// The random channels of the hash stand-in (one per quantity).
pub mod ch {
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
    /// the StableRandom / VaryingRandom vertex streams (the game's are unread)
    pub const STREAM_RANDOM: u32 = 43;
    /// TrailModule: which particles get a trail, the trail curves' random
    pub const TRAIL_RATIO: u32 = 47;
    pub const TRAIL: u32 = 48;
    pub const ORBITAL: u32 = 49;
    /// CollisionModule's per-hit draws (bounce, lifetime loss, dampen: 50-52)
    pub const COLLISION: u32 = 50;
}

// The per-module constants GenerateRandom adds to Particle.randomSeed.
/// ParticleSystem::StartVelocity.
pub const GAME_HASH_START_SPEED: u32 = 0x96aa_4de3;
/// The rotation's sign: + when u > flipRotation (InitialModule::Start, RotationModule::UpdateTpl).
pub const GAME_HASH_FLIP: u32 = 0xff2b_b1a4;
/// RotationModule::Update: one draw for x, y, z.
pub const GAME_HASH_ROTATION: u32 = 0x6aed_452e;
/// VelocityModule UpdateTpl: outputs 0, 1, 2 = x, y, z.
pub const GAME_HASH_VELOCITY: u32 = 0xe0fb_d834;
/// VelocityModule speedModifier: lane 0's for its whole group.
pub const GAME_HASH_SPEED_MODIFIER: u32 = 0xba82_1f34;
/// UVModule frameOverTime.
pub const GAME_HASH_UV_FRAME: u32 = 0x1374_0583;
/// UVModule startFrame.
pub const GAME_HASH_UV_START: u32 = 0x56b3_dbb0;
/// UVModule random row.
pub const GAME_HASH_UV_ROW: u32 = 0xaf50_2044;
/// NoiseModule strength: outputs 0, 1, 2 = x, y, z.
pub const GAME_HASH_NOISE_STRENGTH: u32 = 0x3edc_ba94;
pub const GAME_HASH_NOISE_POSITION: u32 = 0xb77c_e39a;
pub const GAME_HASH_NOISE_ROTATION: u32 = 0xa92b_edcb;

/// InitState's lanes: x = seed, y, z, w = previous · 1812433253 + 1.
fn init_state(seed: u32) -> [u32; 4] {
    let x = seed;
    let y = x.wrapping_mul(GAME_MUL).wrapping_add(1);
    let z = y.wrapping_mul(GAME_MUL).wrapping_add(1);
    let w = z.wrapping_mul(GAME_MUL).wrapping_add(1);
    [x, y, z, w]
}

#[inline]
fn xorshift(s: &mut [u32; 4]) -> u32 {
    let t = s[0] ^ (s[0] << 11);
    s[0] = s[1];
    s[1] = s[2];
    s[2] = s[3];
    s[3] = s[3] ^ (s[3] >> 19) ^ t ^ (t >> 8);
    s[3]
}

/// The game's 23-bit uniform of a raw output.
#[inline]
pub fn uniform(w: u32) -> f64 {
    (w & 0x7f_ffff) as f64 / 8_388_607.0
}

/// GenerateRandom(randomSeed + c): the n-th output (0-based) of a fresh RandN (per-particle module draws).
pub fn game_hash(rs: u32, c: u32, n: u32) -> f64 {
    let mut s = init_state(rs.wrapping_add(c));
    let mut w = 0;
    for _ in 0..=n {
        w = xorshift(&mut s);
    }
    uniform(w)
}

struct Seq {
    state: [u32; 4],
    out: Vec<u32>,
}

/// The game's random sequences per seed (one lane's stream), extended on demand and shared by every system (systems
/// with one seed draw one layout, like the game's).
#[derive(Default)]
pub struct GameStreams {
    seqs: RefCell<Vec<(u32, Seq)>>,
}

impl GameStreams {
    /// The i-th raw output of the game sequence of `seed` (lane 0; lane L = seed + 367·L), None out of range.
    pub fn raw(&self, seed: u32, i: i64) -> Option<u32> {
        if i < 0 || i as usize >= GAME_SEQ_MAX {
            return None;
        }
        let i = i as usize;
        let mut seqs = self.seqs.borrow_mut();
        let at = match seqs.iter().position(|e| e.0 == seed) {
            Some(p) => p,
            None => {
                seqs.push((seed, Seq { state: init_state(seed), out: Vec::new() }));
                seqs.len() - 1
            }
        };
        let g = &mut seqs[at].1;
        if g.out.len() <= i {
            let want = (i + 1).max(2 * g.out.len()).max(4096).min(GAME_SEQ_MAX);
            g.out.reserve(want - g.out.len());
            while g.out.len() < want {
                let w = xorshift(&mut g.state);
                g.out.push(w);
            }
        }
        Some(g.out[i])
    }

    /// The i-th uniform of the game sequence of `seed`, -1 out of range.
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
            assert_eq!(g.draw(seed, 0), game_hash(seed, 0, 0));
            assert_eq!(g.draw(seed, 2), game_hash(seed, 0, 2));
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

/// Fx-style hasher for the particle-index maps (the keys are not adversarial).
#[derive(Default, Clone, Copy)]
pub struct IndexHasher(u64);

impl std::hash::Hasher for IndexHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ b as u64).wrapping_mul(0x51_7cc1_b727_220a_95);
        }
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x51_7cc1_b727_220a_95);
    }
}

pub type IndexMap<V> = std::collections::HashMap<u64, V, std::hash::BuildHasherDefault<IndexHasher>>;
