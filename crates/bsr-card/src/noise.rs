//! SVG's `feTurbulence type="fractalNoise"` with seed 0 and stitched tiles, as Skia draws it for Chrome: the SVG 1.1
//! reference code evaluated per device pixel, with the base frequency and the tile in device px.

const BLOCK: usize = 0x100;
const BLOCK_MASK: i32 = 0xff;
const PERLIN_N: i32 = 0x1000;

/// Skia samples the pixel's centre shifted by (1, 1), WebKit's 1-based noise coordinates.
const SAMPLE_OFFSET: f32 = 1.5;

pub struct Turbulence {
    lattice: [u8; BLOCK],
    gradients: [[[f32; 2]; BLOCK]; 4],
    frequency: [f32; 2],
    /// The tile's size in lattice cells at the first octave.
    stitch: [i32; 2],
    octaves: u32,
}

/// The SVG reference code's Park-Miller generator.
fn random(seed: &mut i64) -> i64 {
    const M: i64 = 2_147_483_647;
    const A: i64 = 16_807;
    const Q: i64 = 127_773;
    const R: i64 = 2_836;
    let mut result = A * (*seed % Q) - R * (*seed / Q);
    if result <= 0 {
        result += M;
    }
    *seed = result;
    result
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

impl Turbulence {
    /// `frequency` per CSS px over a `tile` of device px, `scale` device px per CSS px.
    pub fn new(frequency: f32, octaves: u32, tile: [f32; 2], scale: f32) -> Turbulence {
        // seed 0, clamped to 1 as the specification's setup_seed does
        let mut seed = 1;
        let mut lattice = [0; BLOCK];
        let mut gradients = [[[0.0; 2]; BLOCK]; 4];
        for channel in &mut gradients {
            for (i, gradient) in channel.iter_mut().enumerate() {
                lattice[i] = i as u8;
                for value in gradient.iter_mut() {
                    *value = ((random(&mut seed) % (2 * BLOCK as i64)) - BLOCK as i64) as f32
                        / BLOCK as f32;
                }
                let length = (gradient[0] * gradient[0] + gradient[1] * gradient[1]).sqrt();
                if length > 0.0 {
                    gradient.iter_mut().for_each(|value| *value /= length);
                }
            }
        }
        for i in (1..BLOCK).rev() {
            let j = (random(&mut seed) % BLOCK as i64) as usize;
            lattice.swap(i, j);
        }

        let mut frequencies = [frequency / scale; 2];
        let mut stitch = [0; 2];
        for axis in 0..2 {
            let size = tile[axis].round().max(1.0);
            let cells = size * frequencies[axis];
            let (low, high) = (cells.floor() / size, cells.ceil() / size);
            if frequencies[axis] / low < high / frequencies[axis] {
                frequencies[axis] = low;
            } else {
                frequencies[axis] = high;
            }
            stitch[axis] = (size * frequencies[axis]).round() as i32;
        }
        Turbulence {
            lattice,
            gradients,
            frequency: frequencies,
            stitch,
            octaves,
        }
    }

    fn select(&self, i: i32) -> usize {
        usize::from(self.lattice[(i & BLOCK_MASK) as usize])
    }

    /// The four channels' noise at one lattice position, -1 to 1.
    fn noise(&self, x: f32, y: f32, stitch: [i32; 2]) -> [f32; 4] {
        let wrap = |value: i32, size: i32| {
            if value >= PERLIN_N + size {
                value - size
            } else {
                value
            }
        };
        let (px, py) = (x + PERLIN_N as f32, y + PERLIN_N as f32);
        let (ix, iy) = (px as i32, py as i32);
        let (fx, fy) = (px - ix as f32, py - iy as f32);
        let (x0, x1) = (wrap(ix, stitch[0]), wrap(ix + 1, stitch[0]));
        let (y0, y1) = (wrap(iy, stitch[1]), wrap(iy + 1, stitch[1]));
        let (i, j) = (self.select(x0) as i32, self.select(x1) as i32);
        let corners = [
            self.select(i + y0),
            self.select(j + y0),
            self.select(i + y1),
            self.select(j + y1),
        ];
        let (sx, sy) = (smooth(fx), smooth(fy));
        std::array::from_fn(|channel| {
            let gradient = |corner: usize| self.gradients[channel][corners[corner]];
            let dot = |corner: usize, dx: f32, dy: f32| {
                let g = gradient(corner);
                g[0] * dx + g[1] * dy
            };
            let a = dot(0, fx, fy) + sx * (dot(1, fx - 1.0, fy) - dot(0, fx, fy));
            let b = dot(2, fx, fy - 1.0) + sx * (dot(3, fx - 1.0, fy - 1.0) - dot(2, fx, fy - 1.0));
            a + sy * (b - a)
        })
    }

    /// RGBA, 0 to 1, of the device pixel (x, y).
    pub fn at(&self, x: usize, y: usize) -> [f32; 4] {
        let mut point = [
            (x as f32 + SAMPLE_OFFSET) * self.frequency[0],
            (y as f32 + SAMPLE_OFFSET) * self.frequency[1],
        ];
        let mut stitch = self.stitch;
        let mut sum = [0.0; 4];
        let mut ratio = 1.0;
        for _ in 0..self.octaves {
            let noise = self.noise(point[0], point[1], stitch);
            for (sum, noise) in sum.iter_mut().zip(noise) {
                *sum += noise / ratio;
            }
            point = point.map(|value| value * 2.0);
            stitch = stitch.map(|value| value * 2);
            ratio *= 2.0;
        }
        sum.map(|value| ((value + 1.0) / 2.0).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_stay_in_range_and_vary() {
        let turbulence = Turbulence::new(0.85, 2, [1200.0, 628.0], 2.34375);
        let values: Vec<[f32; 4]> = (0..64).map(|i| turbulence.at(i * 7, i * 3)).collect();
        assert!(values.iter().flatten().all(|v| (0.0..=1.0).contains(v)));
        let mean = values.iter().map(|v| v[3]).sum::<f32>() / values.len() as f32;
        assert!((0.3..0.7).contains(&mean));
        assert!(values.windows(2).any(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn stitching_picks_whole_cells() {
        let turbulence = Turbulence::new(0.85, 2, [1200.0, 628.0], 2.34375);
        assert_eq!(turbulence.stitch, [435, 228]);
    }
}
