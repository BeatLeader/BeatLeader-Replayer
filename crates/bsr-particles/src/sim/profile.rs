pub struct SampledProfile {
    step: f64,
    values: Vec<[f64; 3]>,
    integrals: Vec<[f64; 3]>,
    moment_integrals: Vec<[f64; 3]>,
    at: Vec<f64>,
    ends: Vec<[f64; 3]>,
}

impl SampledProfile {
    pub fn new(step: f64, f: Vec<[f64; 3]>) -> Option<SampledProfile> {
        if f.is_empty() || step <= 0.0 {
            return None;
        }
        let (mut a, mut b) = (vec![[0.0; 3]; f.len()], vec![[0.0; 3]; f.len()]);
        for i in 1..f.len() {
            let t0 = (i - 1) as f64 * step;
            for c in 0..3 {
                let (seg_a, seg_b) = Self::segment(t0, step, f[i - 1][c], f[i][c], step);
                a[i][c] = a[i - 1][c] + seg_a;
                b[i][c] = b[i - 1][c] + seg_b;
            }
        }
        Some(SampledProfile {
            step,
            values: f,
            integrals: a,
            moment_integrals: b,
            at: Vec::new(),
            ends: Vec::new(),
        })
    }

    pub fn segments(
        at: Vec<f64>,
        starts: Vec<[f64; 3]>,
        ends: Vec<[f64; 3]>,
    ) -> Option<SampledProfile> {
        let m = starts.len();
        if m == 0 || ends.len() != m || at.len() != m + 1 {
            return None;
        }
        let (mut a, mut b) = (vec![[0.0; 3]; m + 1], vec![[0.0; 3]; m + 1]);
        for i in 0..m {
            let h = at[i + 1] - at[i];
            for c in 0..3 {
                let (seg_a, seg_b) = if h > 0.0 {
                    Self::segment(at[i], h, starts[i][c], ends[i][c], h)
                } else {
                    (0.0, 0.0)
                };
                a[i + 1][c] = a[i][c] + seg_a;
                b[i + 1][c] = b[i][c] + seg_b;
            }
        }
        Some(SampledProfile {
            step: 0.0,
            values: starts,
            integrals: a,
            moment_integrals: b,
            at,
            ends,
        })
    }

    fn segment_of(&self, t: f64) -> Option<usize> {
        let i = self.at.partition_point(|&x| x < t);
        (i > 0 && i < self.at.len()).then(|| i - 1)
    }

    fn segment(t0: f64, h: f64, f0: f64, f1: f64, u: f64) -> (f64, f64) {
        let df = (f1 - f0) / h;
        let ia = f0 * u + 0.5 * df * u * u;
        let ib = t0 * ia + 0.5 * f0 * u * u + df * u * u * u / 3.0;
        (ia, ib)
    }

    pub fn sample(&self, t: f64) -> [f64; 3] {
        if !self.at.is_empty() {
            return match self.segment_of(t) {
                Some(i) => {
                    let h = self.at[i + 1] - self.at[i];
                    let f = if h > 0.0 { (t - self.at[i]) / h } else { 1.0 };
                    let (a, b) = (self.values[i], self.ends[i]);
                    [0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * f)
                }
                None if t <= self.at[0] => self.values[0],
                None => self.ends[self.ends.len() - 1],
            };
        }
        let n = self.values.len();
        let x = (t / self.step).max(0.0);
        let i = x.floor() as usize;
        if i + 1 >= n {
            return self.values[n - 1];
        }
        let f = x - i as f64;
        let (a, b) = (self.values[i], self.values[i + 1]);
        [0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * f)
    }

    fn segments_at(&self, t: f64) -> ([f64; 3], [f64; 3]) {
        let m = self.values.len();
        let (first, last) = (self.at[0], self.at[m]);
        let (mut a, mut b) = ([0.0; 3], [0.0; 3]);
        for c in 0..3 {
            (a[c], b[c]) = if t <= first {
                let f0 = self.values[0][c];
                (f0 * (t - first), 0.5 * f0 * (t * t - first * first))
            } else if t >= last {
                let (u, fl) = (t - last, self.ends[m - 1][c]);
                (
                    self.integrals[m][c] + fl * u,
                    self.moment_integrals[m][c] + fl * (last * u + 0.5 * u * u),
                )
            } else {
                let i = self.segment_of(t).unwrap_or(0);
                let t0 = self.at[i];
                let h = self.at[i + 1] - t0;
                let (sa, sb) = Self::segment(t0, h, self.values[i][c], self.ends[i][c], t - t0);
                (self.integrals[i][c] + sa, self.moment_integrals[i][c] + sb)
            };
        }
        (a, b)
    }

    fn at(&self, t: f64) -> ([f64; 3], [f64; 3]) {
        if !self.at.is_empty() {
            return self.segments_at(t);
        }
        let n = self.values.len();
        let end = (n - 1) as f64 * self.step;
        let (mut a, mut b) = ([0.0; 3], [0.0; 3]);
        for c in 0..3 {
            (a[c], b[c]) = if t <= 0.0 {
                let f0 = self.values[0][c];
                (f0 * t, 0.5 * f0 * t * t)
            } else if t >= end {
                let (u, fl) = (t - end, self.values[n - 1][c]);
                (
                    self.integrals[n - 1][c] + fl * u,
                    self.moment_integrals[n - 1][c] + fl * (end * u + 0.5 * u * u),
                )
            } else {
                let i = ((t / self.step) as usize).min(n - 2);
                let t0 = i as f64 * self.step;
                let (sa, sb) = Self::segment(
                    t0,
                    self.step,
                    self.values[i][c],
                    self.values[i + 1][c],
                    t - t0,
                );
                (self.integrals[i][c] + sa, self.moment_integrals[i][c] + sb)
            };
        }
        (a, b)
    }

    /// Over [tb, tb + age]: (double integral, integral).
    pub fn effect(&self, tb: f64, age: f64) -> ([f64; 3], [f64; 3]) {
        let t = tb + age;
        let ((a1, b1), (a0, b0)) = (self.at(t), self.at(tb));
        let mut d = [0.0; 3];
        let mut v = [0.0; 3];
        for c in 0..3 {
            v[c] = a1[c] - a0[c];
            d[c] = t * v[c] - (b1[c] - b0[c]);
        }
        (d, v)
    }

    pub fn max_abs(&self) -> [f64; 3] {
        self.values
            .iter()
            .chain(&self.ends)
            .fold([0.0; 3], |m, v| [0, 1, 2].map(|c| m[c].max(v[c].abs())))
    }
}
