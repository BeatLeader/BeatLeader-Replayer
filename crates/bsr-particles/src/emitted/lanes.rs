use super::Vec3f;
use crate::rng::{init_state, random_word, xorshift};

const UNIT_SCALE: f32 = f32::from_bits(0x3400_0001);
const INV_TWO_PI: f32 = f32::from_bits(0x3e22_f983);
const TWO_PI: f32 = f32::from_bits(0x40c9_0fdb);
/// BurstSpread's reciprocal: rcpps, then Newton steps with 2 + 2⁻²² and 2.
const NEWTON_FIRST: f32 = f32::from_bits(0x4000_0002);

/// RandN: four xorshift128 lanes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lanes([[u32; 4]; 4]);

impl Lanes {
    /// Lane L = InitState(seed + 367·L).
    pub fn new(seed: u32) -> Lanes {
        Lanes(std::array::from_fn(|l| {
            init_state(seed.wrapping_add(367 * l as u32))
        }))
    }

    pub(super) fn next(&mut self) -> [u32; 4] {
        let mut out = [0; 4];
        for (o, lane) in out.iter_mut().zip(&mut self.0) {
            *o = xorshift(lane);
        }
        out
    }

    pub(super) fn uniform(&mut self) -> [f32; 4] {
        self.next().map(unit)
    }

    pub(super) fn skip(&mut self, draws: usize) {
        for _ in 0..draws {
            self.next();
        }
    }
}

fn unit(w: u32) -> f32 {
    (w & 0x7f_ffff) as f32 * UNIT_SCALE
}

/// GenerateRandom(seed): a fresh RandN's output `n`.
pub(super) fn generate_unit(seed: u32, n: u32) -> f32 {
    unit(random_word(seed, n))
}

/// The player's polynomial sin(2π·t) for t in [-0.25, 0.25].
fn sin_turn(t: f32) -> f32 {
    let s = t * t;
    let a = f32::from_bits(0xc225_5ddc) * s + f32::from_bits(0x40c9_0fda);
    let b = f32::from_bits(0xc299_2322) * s + f32::from_bits(0x42a3_3422);
    let s2 = s * s;
    ((b * s2 + a) + (s2 * s2) * f32::from_bits(0x421e_a0cd)) * t
}

/// (cos θ, sin θ) as the shape code computes them.
pub(super) fn cos_sin(theta: f32) -> (f32, f32) {
    let a = INV_TWO_PI * theta;
    let cos_t = 0.25 - (a - a.round_ties_even()).abs();
    let b = a + -0.25;
    let sin_t = 0.25 - (b - b.round_ties_even()).abs();
    (sin_turn(cos_t), sin_turn(sin_t))
}

/// StartSphere's cube root: a polynomial log2 / exp2 (up to 0.55 % high between powers of 8).
pub(super) fn cube_root(v: f32) -> f32 {
    let bits = v.to_bits();
    let exponent = ((bits as i32) >> 23) as f32 - 127.0;
    let m = f32::from_bits((bits & 0x807f_ffff) | 0x3f80_0000) - 1.0;
    let linear = exponent + m * f32::from_bits(0x3fb8_0d57);
    let q = m * f32::from_bits(0x3e47_0bd9) + f32::from_bits(0xbf21_dda4);
    let log2 = (m * m) * q + linear;
    let y = (log2 * f32::from_bits(0x3eaa_aaab)).max(-127.0);
    let r = y.round_ties_even();
    let floor = if y < r { r - 1.0 } else { r };
    let f = y - floor;
    let p = f32::from_bits(0x3f2e_a941) * f + 1.0;
    let q2 = (f * f) * f32::from_bits(0x3ea2_ad7f);
    f32::from_bits(((floor as i32 + 127) << 23) as u32) * (q2 + p)
}

/// RandomUnitVectorWithAngle: z = 2u − 1 around the angle.
pub(super) fn unit_vector_with_angle(angle: f32, u: f32) -> Vec3f {
    let z = 2.0 * u - 1.0;
    let r = (1.0 - z * z).sqrt();
    let (c, s) = cos_sin(angle);
    [c * r, s * r, z]
}

/// RandomUnitVector for the four lanes: two draws.
pub(super) fn random_unit_vectors(lanes: &mut Lanes) -> [Vec3f; 4] {
    let angle = lanes.uniform().map(|u| u * TWO_PI);
    let z = lanes.uniform();
    std::array::from_fn(|l| unit_vector_with_angle(angle[l], z[l]))
}

/// BurstSpread's step: 1 / count over a full circle, else 1 / max(count − 1, 1).
pub(super) fn burst_factor(arc_degrees: f32, count: u32) -> f32 {
    let n = if arc_degrees == 360.0 {
        count
    } else {
        count.saturating_sub(1).max(1)
    } as f32;
    // rcpps's estimate taken exact
    let r0 = 1.0 / n;
    let r1 = (NEWTON_FIRST - n * r0) * r0;
    let r2 = r1 * (2.0 - r1 * n);
    if r2.is_nan() {
        r0
    } else {
        r2
    }
}
