//! A windowed-sinc interpolator (Blackman window, 12 zero crossings at full band) read at any fractional position, its
//! cutoff lowered with the step when it decimates, so the song converts to the device rate at any speed without
//! aliasing.

use super::Source;

const HALF_WIDTH: f64 = 12.0;
const TABLE_STEPS: usize = 512;

pub(in crate::audio) struct Kernel {
    /// sinc(u) * blackman(u / HALF_WIDTH) for u in [0, HALF_WIDTH], TABLE_STEPS per unit (+1 guard).
    table: Vec<f32>,
}

impl Default for Kernel {
    fn default() -> Kernel {
        Kernel::new()
    }
}

/// The cutoff (fraction of the source's band) for a read step, a little under Nyquist.
fn cutoff(step: f64) -> f64 {
    (1.0f64).min(1.0 / step.max(1e-6)) * 0.97
}

impl Kernel {
    pub(in crate::audio) fn new() -> Kernel {
        let n = HALF_WIDTH as usize * TABLE_STEPS + 2;
        let table = (0..n)
            .map(|k| {
                let u = k as f64 / TABLE_STEPS as f64;
                if u >= HALF_WIDTH {
                    return 0.0;
                }
                let sinc = if u == 0.0 {
                    1.0
                } else {
                    (std::f64::consts::PI * u).sin() / (std::f64::consts::PI * u)
                };
                // Blackman over [-HALF_WIDTH, HALF_WIDTH]
                let x = 0.5 + 0.5 * (u / HALF_WIDTH);
                let window = 0.42 - 0.5 * (2.0 * std::f64::consts::PI * x).cos()
                    + 0.08 * (4.0 * std::f64::consts::PI * x).cos();
                (sinc * window) as f32
            })
            .collect();
        Kernel { table }
    }

    #[inline]
    fn weight(&self, u: f64) -> f32 {
        let a = u.abs() * TABLE_STEPS as f64;
        let i = a as usize;
        if i + 1 >= self.table.len() {
            return 0.0;
        }
        let f = (a - i as f64) as f32;
        self.table[i] + (self.table[i + 1] - self.table[i]) * f
    }

    /// The signal at fractional frame `position`, band-limited for a read step of `step` frames per output frame.
    /// None when a frame it needs is not decoded yet.
    pub(in crate::audio) fn read(
        &self,
        source: &dyn Source,
        position: f64,
        step: f64,
    ) -> Option<[f32; 2]> {
        let cutoff = cutoff(step);
        let reach = (HALF_WIDTH / cutoff).ceil() as i64;
        let base = position.floor() as i64;
        let (mut left, mut right) = (0f32, 0f32);
        for i in base - reach + 1..=base + reach {
            let w = self.weight(cutoff * (position - i as f64)) * cutoff as f32;
            if w == 0.0 {
                continue;
            }
            let [a, b] = source.frame(i)?;
            left += a * w;
            right += b * w;
        }
        Some([left, right])
    }

    /// The frames past the position a read needs (the stall test before reading).
    pub(in crate::audio) fn reach(step: f64) -> i64 {
        (HALF_WIDTH / cutoff(step)).ceil() as i64
    }
}
