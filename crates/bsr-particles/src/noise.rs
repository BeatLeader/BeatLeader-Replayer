//! NoiseModule::CalculateNoiseJob: the curl of three Perlin potentials (the player's tables).

const PERLIN: [u8; 256] = [
    151, 160, 137, 91, 90, 15, 131, 13, 201, 95, 96, 53, 194, 233, 7, 225, 140, 36, 103, 30, 69,
    142, 8, 99, 37, 240, 21, 10, 23, 190, 6, 148, 247, 120, 234, 75, 0, 26, 197, 62, 94, 252, 219,
    203, 117, 35, 11, 32, 57, 177, 33, 88, 237, 149, 56, 87, 174, 20, 125, 136, 171, 168, 68, 175,
    74, 165, 71, 134, 139, 48, 27, 166, 77, 146, 158, 231, 83, 111, 229, 122, 60, 211, 133, 230,
    220, 105, 92, 41, 55, 46, 245, 40, 244, 102, 143, 54, 65, 25, 63, 161, 1, 216, 80, 73, 209, 76,
    132, 187, 208, 89, 18, 169, 200, 196, 135, 130, 116, 188, 159, 86, 164, 100, 109, 198, 173,
    186, 3, 64, 52, 217, 226, 250, 124, 123, 5, 202, 38, 147, 118, 126, 255, 82, 85, 212, 207, 206,
    59, 227, 47, 16, 58, 17, 182, 189, 28, 42, 223, 183, 170, 213, 119, 248, 152, 2, 44, 154, 163,
    70, 221, 153, 101, 155, 167, 43, 172, 9, 129, 22, 39, 253, 19, 98, 108, 110, 79, 113, 224, 232,
    178, 185, 112, 104, 218, 246, 97, 228, 251, 34, 242, 193, 238, 210, 144, 12, 191, 179, 162,
    241, 81, 51, 145, 235, 249, 14, 239, 107, 49, 192, 214, 31, 181, 199, 106, 157, 184, 84, 204,
    176, 115, 121, 50, 45, 127, 4, 150, 254, 138, 236, 205, 93, 222, 114, 67, 29, 24, 72, 243, 141,
    128, 195, 78, 66, 215, 61, 156, 180,
];

const S1_2: f64 = std::f64::consts::FRAC_1_SQRT_2;
const NG2X: [f64; 8] = [1.0, -1.0, 0.0, 0.0, S1_2, -S1_2, S1_2, -S1_2];
const NG2Y: [f64; 8] = [0.0, 0.0, 1.0, -1.0, S1_2, S1_2, -S1_2, -S1_2];
const NG3: [f64; 48] = [
    1.0, 1.0, 0.0, -1.0, 1.0, 0.0, 1.0, -1.0, 0.0, -1.0, -1.0, 0.0, 1.0, 0.0, 1.0, -1.0, 0.0, 1.0,
    1.0, 0.0, -1.0, -1.0, 0.0, -1.0, 0.0, 1.0, 1.0, 0.0, -1.0, 1.0, 0.0, 1.0, -1.0, 0.0, -1.0,
    -1.0, 1.0, 1.0, 0.0, -1.0, 1.0, 0.0, 0.0, -1.0, 1.0, 0.0, -1.0, -1.0,
];

#[inline]
fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn dfade(t: f64) -> f64 {
    30.0 * t * t * (t - 1.0) * (t - 1.0)
}

#[inline]
fn p(i: i64) -> i64 {
    PERLIN[(i & 255) as usize] as i64
}

// Perlin1D returns 2·f·dN/dx and a zero second component; gradients ±1 by perm[i] & 1
fn perlin1(x: f64, f: f64) -> [f64; 2] {
    let xx = x * f;
    let ix = xx.floor();
    let t = xx - ix;
    let xi = ix as i64 & 255;
    let g = |i: i64| if p(i) & 1 == 0 { 1.0 } else { -1.0 };
    let (g0, g1) = (g(xi), g(xi + 1));
    let slope = g0 + fade(t) * (g1 - g0) + dfade(t) * (g1 * (t - 1.0) - g0 * t);
    [2.0 * f * slope, 0.0]
}

/// The game's scale: x √2 · f.
fn perlin2(x: f64, y: f64, f: f64) -> [f64; 2] {
    let (xx, yy) = (x * f, y * f);
    let (ix, iy) = (xx.floor(), yy.floor());
    let (fx, fy) = (xx - ix, yy - iy);
    let (xi, yi) = (ix as i64 & 255, iy as i64 & 255);
    let a = p(xi);
    let b = p(xi + 1);
    let h00 = (p(a + yi) & 7) as usize;
    let h10 = (p(b + yi) & 7) as usize;
    let h01 = (p(a + yi + 1) & 7) as usize;
    let h11 = (p(b + yi + 1) & 7) as usize;
    let va = NG2X[h00] * fx + NG2Y[h00] * fy;
    let vb = NG2X[h10] * (fx - 1.0) + NG2Y[h10] * fy;
    let vc = NG2X[h01] * fx + NG2Y[h01] * (fy - 1.0);
    let vd = NG2X[h11] * (fx - 1.0) + NG2Y[h11] * (fy - 1.0);
    let u = fade(fx);
    let v = fade(fy);
    let k4 = va - vb - vc + vd;
    let k = std::f64::consts::SQRT_2 * f;
    [
        k * (NG2X[h00]
            + u * (NG2X[h10] - NG2X[h00])
            + v * (NG2X[h01] - NG2X[h00])
            + u * v * (NG2X[h00] - NG2X[h10] - NG2X[h01] + NG2X[h11])
            + dfade(fx) * (vb - va + v * k4)),
        k * (NG2Y[h00]
            + u * (NG2Y[h10] - NG2Y[h00])
            + v * (NG2Y[h01] - NG2Y[h00])
            + u * v * (NG2Y[h00] - NG2Y[h10] - NG2Y[h01] + NG2Y[h11])
            + dfade(fy) * (vc - va + u * k4)),
    ]
}

fn perlin3(x: f64, y: f64, z: f64, f: f64) -> [f64; 2] {
    let (xx, yy, zz) = (x * f, y * f, z * f);
    let (ix, iy, iz) = (xx.floor(), yy.floor(), zz.floor());
    let (fx, fy, fz) = (xx - ix, yy - iy, zz - iz);
    let (xi, yi, zi) = (ix as i64 & 255, iy as i64 & 255, iz as i64 & 255);
    let a = p(xi) + yi;
    let b = p(xi + 1) + yi;
    let aa = p(a) + zi;
    let ab = p(a + 1) + zi;
    let ba = p(b) + zi;
    let bb = p(b + 1) + zi;
    let u = fade(fx);
    let v = fade(fy);
    let w = fade(fz);
    let hs = [aa, ba, ab, bb, aa + 1, ba + 1, ab + 1, bb + 1];
    let mut vs = [0.0; 8];
    let mut gx = [0.0; 8];
    let mut gy = [0.0; 8];
    for i in 0..8 {
        let h = (p(hs[i]) & 15) as usize * 3;
        let dx = fx - (i & 1) as f64;
        let dy = fy - ((i >> 1) & 1) as f64;
        let dz = fz - ((i >> 2) & 1) as f64;
        gx[i] = NG3[h];
        gy[i] = NG3[h + 1];
        vs[i] = NG3[h] * dx + NG3[h + 1] * dy + NG3[h + 2] * dz;
    }
    let mix8 = |a: &[f64; 8]| {
        let y0 =
            a[0] + (a[1] - a[0]) * u + (a[2] + (a[3] - a[2]) * u - (a[0] + (a[1] - a[0]) * u)) * v;
        let y1 =
            a[4] + (a[5] - a[4]) * u + (a[6] + (a[7] - a[6]) * u - (a[4] + (a[5] - a[4]) * u)) * v;
        y0 + (y1 - y0) * w
    };
    let dux = [vs[1] - vs[0], vs[3] - vs[2], vs[5] - vs[4], vs[7] - vs[6]];
    let dvy = [vs[2] - vs[0], vs[3] - vs[1], vs[6] - vs[4], vs[7] - vs[5]];
    let lx = dux[0]
        + (dux[1] - dux[0]) * v
        + (dux[2] + (dux[3] - dux[2]) * v - (dux[0] + (dux[1] - dux[0]) * v)) * w;
    let ly = dvy[0]
        + (dvy[1] - dvy[0]) * u
        + (dvy[2] + (dvy[3] - dvy[2]) * u - (dvy[0] + (dvy[1] - dvy[0]) * u)) * w;
    [
        f * (mix8(&gx) + dfade(fx) * lx),
        f * (mix8(&gy) + dfade(fy) * ly),
    ]
}

#[derive(Clone, Debug)]
pub struct NoiseParams {
    pub frequency: f64,
    pub octaves: i64,
    pub octave_multiplier: f64,
    pub octave_scale: f64,
    /// 0 = 1D (Low), 1 = 2D (Medium), 2 = 3D (High).
    pub quality: i64,
}

fn octaves(n: &NoiseParams, sample: impl Fn(f64) -> [f64; 2]) -> [f64; 2] {
    let mut f = n.frequency.max(1e-6);
    let mut amp = 1.0;
    let mut sum = 0.0;
    let (mut o0, mut o1) = (0.0, 0.0);
    for _ in 0..n.octaves.max(1) {
        let t = sample(f);
        o0 += amp * t[0];
        o1 += amp * t[1];
        sum += amp;
        amp *= n.octave_multiplier;
        f *= n.octave_scale;
    }
    [o0 / sum, o1 / sum]
}

pub fn field(n: &NoiseParams, x: f64, y: f64, z: f64, s: f64) -> [f64; 3] {
    let (a, c, b) = match n.quality {
        0 => (
            octaves(n, |f| perlin1(z + s, f)),
            octaves(n, |f| perlin1(x + 100.0 + s, f)),
            octaves(n, |f| perlin1(y + s, f)),
        ),
        2 => (
            octaves(n, |f| perlin3(z, y, x + s, f)),
            octaves(n, |f| perlin3(x + 100.0, z, y + s, f)),
            octaves(n, |f| perlin3(y, x + 100.0, z + s, f)),
        ),
        _ => (
            octaves(n, |f| perlin2(z, y + s, f)),
            octaves(n, |f| perlin2(x + 100.0, z + s, f)),
            octaves(n, |f| perlin2(y, x + 100.0 + s, f)),
        ),
    };
    [b[0] - c[1], a[0] - b[1], c[0] - a[1]]
}
