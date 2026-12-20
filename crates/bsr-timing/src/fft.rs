use std::f64::consts::PI;

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct C32 {
    pub re: f32,
    pub im: f32,
}

// Real-input FFT of a power-of-two length through a half-length complex radix-2 FFT.
pub(crate) struct RealFft {
    n: usize,
    rev: Vec<u32>,
    tw: Vec<C32>,
    post: Vec<C32>,
    buf: Vec<C32>,
}

impl RealFft {
    pub fn new(n: usize) -> RealFft {
        assert!(n.is_power_of_two() && n >= 4);
        let m = n / 2;
        let bits = m.trailing_zeros();
        let rev = (0..m as u32)
            .map(|i| {
                if bits == 0 {
                    0
                } else {
                    i.reverse_bits() >> (32 - bits)
                }
            })
            .collect();
        let tw = (0..m / 2)
            .map(|k| {
                let a = -2.0 * PI * k as f64 / m as f64;
                C32 {
                    re: a.cos() as f32,
                    im: a.sin() as f32,
                }
            })
            .collect();
        let post = (0..=m)
            .map(|k| {
                let a = -2.0 * PI * k as f64 / n as f64;
                C32 {
                    re: a.cos() as f32,
                    im: a.sin() as f32,
                }
            })
            .collect();
        RealFft {
            n,
            rev,
            tw,
            post,
            buf: vec![C32::default(); m],
        }
    }

    pub fn len(&self) -> usize {
        self.n
    }

    // `out` receives bins 0..=n/2.
    pub fn forward(&mut self, input: &[f32], out: &mut [C32]) {
        let n = self.n;
        let m = n / 2;
        debug_assert!(input.len() == n && out.len() == m + 1);
        for i in 0..m {
            let j = self.rev[i] as usize;
            self.buf[j] = C32 {
                re: input[2 * i],
                im: input[2 * i + 1],
            };
        }
        let mut len = 2;
        while len <= m {
            let half = len / 2;
            let step = m / len;
            for start in (0..m).step_by(len) {
                for k in 0..half {
                    let w = self.tw[k * step];
                    let a = self.buf[start + k];
                    let b = self.buf[start + k + half];
                    let t = C32 {
                        re: b.re * w.re - b.im * w.im,
                        im: b.re * w.im + b.im * w.re,
                    };
                    self.buf[start + k] = C32 {
                        re: a.re + t.re,
                        im: a.im + t.im,
                    };
                    self.buf[start + k + half] = C32 {
                        re: a.re - t.re,
                        im: a.im - t.im,
                    };
                }
            }
            len *= 2;
        }
        for k in 0..=m {
            let z = self.buf[k % m];
            let zc = self.buf[(m - k) % m];
            let e = C32 {
                re: 0.5 * (z.re + zc.re),
                im: 0.5 * (z.im - zc.im),
            };
            let o = C32 {
                re: 0.5 * (z.im + zc.im),
                im: -0.5 * (z.re - zc.re),
            };
            let w = self.post[k];
            out[k] = C32 {
                re: e.re + w.re * o.re - w.im * o.im,
                im: e.im + w.re * o.im + w.im * o.re,
            };
        }
    }
}

// Linear autocorrelation of `x` for lags 0..max_lag (inclusive), via zero-padded power spectrum.
pub(crate) fn autocorr(fft: &mut RealFft, x: &[f32], max_lag: usize, out: &mut Vec<f32>) {
    let n = fft.len();
    debug_assert!(x.len() + max_lag <= n);
    let mut padded = vec![0f32; n];
    padded[..x.len()].copy_from_slice(x);
    let mut spec = vec![C32::default(); n / 2 + 1];
    fft.forward(&padded, &mut spec);
    for k in 0..=n / 2 {
        padded[k] = spec[k].re * spec[k].re + spec[k].im * spec[k].im;
    }
    for k in n / 2 + 1..n {
        padded[k] = padded[n - k];
    }
    fft.forward(&padded, &mut spec);
    out.clear();
    out.extend((0..=max_lag).map(|l| spec[l].re / n as f32));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_dft() {
        let n = 64;
        let x: Vec<f32> = (0..n).map(|i| ((i * 7 % 13) as f32 - 6.0) * 0.1).collect();
        let mut f = RealFft::new(n);
        let mut out = vec![C32::default(); n / 2 + 1];
        f.forward(&x, &mut out);
        for (k, o) in out.iter().enumerate() {
            let (mut re, mut im) = (0f64, 0f64);
            for (i, v) in x.iter().enumerate() {
                let a = -2.0 * PI * (k * i) as f64 / n as f64;
                re += *v as f64 * a.cos();
                im += *v as f64 * a.sin();
            }
            assert!((o.re as f64 - re).abs() < 1e-4, "re {k}");
            assert!((o.im as f64 - im).abs() < 1e-4, "im {k}");
        }
    }

    #[test]
    fn autocorr_matches_direct() {
        let x: Vec<f32> = (0..50).map(|i| ((i * 5 % 11) as f32 - 5.0) * 0.2).collect();
        let mut f = RealFft::new(128);
        let mut ac = Vec::new();
        autocorr(&mut f, &x, 20, &mut ac);
        for l in 0..=20 {
            let d: f32 = (0..x.len() - l).map(|i| x[i] * x[i + l]).sum();
            assert!((ac[l] - d).abs() < 1e-3, "lag {l}");
        }
    }
}
