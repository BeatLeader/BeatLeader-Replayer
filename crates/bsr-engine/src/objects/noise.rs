//! Noise3DTexturesGenerator's global `_CutoutTex`: a 16³ Alpha8 volume of HMLib's PerlinNoise.

const PERM: [u8; 256] = [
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

fn p(i: usize) -> usize {
    PERM[i % 256] as usize
}

fn grad3d(hash: usize, x: f64, y: f64, z: f64) -> f64 {
    match hash & 15 {
        0 => x + y,
        1 => -x + y,
        2 => x - y,
        3 => -x - y,
        4 => x + z,
        5 => -x + z,
        6 => x - z,
        7 => -x - z,
        8 => y + z,
        9 => -y + z,
        10 => y - z,
        11 => -y - z,
        12 => y + x,
        // 13 and 15 are HMLib's quirky duplicates, kept
        13 => -y + z,
        14 => y - x,
        _ => -y - z,
    }
}

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn inc(n: usize, repeat: usize) -> usize {
    let n = n + 1;
    if repeat > 0 {
        n % repeat
    } else {
        n
    }
}

/// HMLib PerlinNoise.Perlin3D (in [0, 1]).
pub fn perlin3d(mut x: f64, mut y: f64, mut z: f64, repeat: usize) -> f64 {
    if repeat > 0 {
        x %= repeat as f64;
        y %= repeat as f64;
        z %= repeat as f64;
    }
    let (xi, yi, zi) = (
        (x.trunc() as i64 & 0xff) as usize,
        (y.trunc() as i64 & 0xff) as usize,
        (z.trunc() as i64 & 0xff) as usize,
    );
    let (xf, yf, zf) = (x - x.trunc(), y - y.trunc(), z - z.trunc());
    let (u, v, w) = (fade(xf), fade(yf), fade(zf));
    let aaa = p(p(p(xi) + yi) + zi);
    let aba = p(p(p(xi) + inc(yi, repeat)) + zi);
    let aab = p(p(p(xi) + yi) + inc(zi, repeat));
    let abb = p(p(p(xi) + inc(yi, repeat)) + inc(zi, repeat));
    let baa = p(p(p(inc(xi, repeat)) + yi) + zi);
    let bba = p(p(p(inc(xi, repeat)) + inc(yi, repeat)) + zi);
    let bab = p(p(p(inc(xi, repeat)) + yi) + inc(zi, repeat));
    let bbb = p(p(p(inc(xi, repeat)) + inc(yi, repeat)) + inc(zi, repeat));
    let lerp = |a: f64, b: f64, t: f64| a + t * (b - a);
    let x1 = lerp(grad3d(aaa, xf, yf, zf), grad3d(baa, xf - 1.0, yf, zf), u);
    let x2 = lerp(
        grad3d(aba, xf, yf - 1.0, zf),
        grad3d(bba, xf - 1.0, yf - 1.0, zf),
        u,
    );
    let y1 = lerp(x1, x2, v);
    let x3 = lerp(
        grad3d(aab, xf, yf, zf - 1.0),
        grad3d(bab, xf - 1.0, yf, zf - 1.0),
        u,
    );
    let x4 = lerp(
        grad3d(abb, xf, yf - 1.0, zf - 1.0),
        grad3d(bbb, xf - 1.0, yf - 1.0, zf - 1.0),
        u,
    );
    let y2 = lerp(x3, x4, v);
    (lerp(y1, y2, w) + 1.0) / 2.0
}

pub const SIZE: usize = 16;

/// X fastest: clamp01((Perlin3D(6·p/16, repeat 6) − 0.5) · 1.8 + 0.5).
pub fn cutout_volume() -> Vec<u8> {
    let mut out = Vec::with_capacity(SIZE * SIZE * SIZE);
    let s = SIZE as f64;
    for z in 0..SIZE {
        for y in 0..SIZE {
            for x in 0..SIZE {
                let n = perlin3d(
                    6.0 * x as f64 / s,
                    6.0 * y as f64 / s,
                    6.0 * z as f64 / s,
                    6,
                );
                let v = ((n - 0.5) * 1.8 + 0.5).clamp(0.0, 1.0);
                out.push((v * 255.0).round() as u8);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_range() {
        let v = cutout_volume();
        assert_eq!(v.len(), 4096);
        assert_eq!(*v.iter().min().unwrap(), 0);
        assert_eq!(*v.iter().max().unwrap(), 255);
        // Perlin is 0.5 at integer lattice points
        assert_eq!(v[0], 128);
    }
}
