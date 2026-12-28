pub(super) const STORE_MARK_SPACING: usize = 64;

/// Values round to f32 after each step, as the game's particle buffers hold them.
#[derive(Default)]
pub(super) struct StepStore {
    stride: usize,
    run_cap: usize,
    run: Vec<f32>,
    run_ages: Vec<f64>,
    run_first: usize,
    marks: Vec<f32>,
    mark_ages: Vec<f64>,
    segment: Vec<f32>,
    segment_ages: Vec<f64>,
    segment_first: usize,
    fell_off: Option<f64>,
    pub(super) key: u64,
}

pub(super) struct Bracket {
    pub(super) a0: f64,
    pub(super) a1: f64,
    pub(super) s0: [f64; 6],
    pub(super) s1: [f64; 6],
}

impl Bracket {
    pub(super) fn at(&self, age: f64, i: usize) -> f64 {
        let span = self.a1 - self.a0;
        let f = if span > 0.0 {
            ((age - self.a0) / span).clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.s0[i] + (self.s1[i] - self.s0[i]) * f
    }
}

impl StepStore {
    pub(super) fn is_empty(&self) -> bool {
        self.run.is_empty()
    }

    pub(super) fn stride(&self) -> usize {
        self.stride
    }

    pub(super) fn fell_off(&self) -> Option<f64> {
        self.fell_off
    }

    pub(super) fn reset(&mut self, first: &[f64], run_cap: usize, key: u64) {
        let stride = first.len();
        *self = StepStore {
            stride,
            run_cap: run_cap.max(STORE_MARK_SPACING + 1),
            key,
            ..Default::default()
        };
        self.run.extend(first.iter().map(|&v| v as f32));
        self.run_ages.push(0.0);
        self.marks.extend(first.iter().map(|&v| v as f32));
        self.mark_ages.push(0.0);
    }

    fn steps(&self) -> usize {
        self.run_first + self.run_ages.len()
    }

    fn head(&self) -> (f64, [f64; 6]) {
        let n = self.run_ages.len() - 1;
        let mut s = [0.0; 6];
        for (i, v) in s.iter_mut().take(self.stride).enumerate() {
            *v = self.run[self.stride * n + i] as f64;
        }
        (self.run_ages[n], s)
    }

    pub(super) fn bracket(
        &mut self,
        age: f64,
        next: impl Fn(usize, f64) -> (f64, bool),
        mut step: impl FnMut(f64, f64, &[f64; 6], &mut [f64; 6]),
    ) -> Bracket {
        let stride = self.stride;
        let (mut a, mut s) = self.head();
        while a < age {
            let (a1, ran_out) = next(self.steps() - 1, a);
            if ran_out && self.fell_off.is_none() {
                self.fell_off = Some(a);
            }
            let mut out = [0.0; 6];
            step(a, a1, &s, &mut out);
            for v in out.iter_mut().take(stride) {
                *v = *v as f32 as f64;
            }
            let index = self.steps();
            self.run.extend(out.iter().take(stride).map(|&v| v as f32));
            self.run_ages.push(a1);
            if index.is_multiple_of(STORE_MARK_SPACING) {
                self.marks
                    .extend(out.iter().take(stride).map(|&v| v as f32));
                self.mark_ages.push(a1);
            }
            if self.run_ages.len() >= 2 * self.run_cap {
                let cut = self.run_cap;
                self.run.drain(..stride * cut);
                self.run_ages.drain(..cut);
                self.run_first += cut;
            }
            (a, s) = (a1, out);
        }
        if self.run_ages.len() == 1 {
            return Bracket {
                a0: a,
                a1: a,
                s0: s,
                s1: s,
            };
        }
        let state = |values: &[f32], j: usize| {
            let mut s = [0.0; 6];
            for (i, v) in s.iter_mut().take(stride).enumerate() {
                *v = values[stride * j + i] as f64;
            }
            s
        };
        if age >= self.run_ages[0] {
            let j = self
                .run_ages
                .partition_point(|&x| x <= age)
                .saturating_sub(1)
                .min(self.run_ages.len() - 2);
            return Bracket {
                a0: self.run_ages[j],
                a1: self.run_ages[j + 1],
                s0: state(&self.run, j),
                s1: state(&self.run, j + 1),
            };
        }
        let m = self
            .mark_ages
            .partition_point(|&x| x <= age)
            .saturating_sub(1);
        let first = m * STORE_MARK_SPACING;
        if self.segment_ages.is_empty() || self.segment_first != first {
            self.segment_first = first;
            self.segment.clear();
            self.segment_ages.clear();
            self.segment
                .extend_from_slice(&self.marks[stride * m..stride * (m + 1)]);
            self.segment_ages.push(self.mark_ages[m]);
            let mut s = state(&self.marks, m);
            let mut a = self.mark_ages[m];
            for j in first..first + STORE_MARK_SPACING {
                let mut out = [0.0; 6];
                let (a1, _) = next(j, a);
                step(a, a1, &s, &mut out);
                for v in out.iter_mut().take(stride) {
                    *v = *v as f32 as f64;
                }
                self.segment
                    .extend(out.iter().take(stride).map(|&v| v as f32));
                self.segment_ages.push(a1);
                (a, s) = (a1, out);
            }
        }
        let j = self
            .segment_ages
            .partition_point(|&x| x <= age)
            .saturating_sub(1)
            .min(self.segment_ages.len() - 2);
        Bracket {
            a0: self.segment_ages[j],
            a1: self.segment_ages[j + 1],
            s0: state(&self.segment, j),
            s1: state(&self.segment, j + 1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(a0: f64, a1: f64, s: &[f64; 6], out: &mut [f64; 6]) {
        out[0] = s[0] + (s[0] * 1.7 + a0).sin() * (a1 - a0);
        out[1] = s[1] + (a1 - a0);
    }

    #[test]
    fn evicted_steps_come_back_bit_for_bit() {
        let next = |j: usize, a: f64| (a + if j < 2000 { 0.01 } else { 0.03 }, false);
        let mut dense = StepStore::default();
        dense.reset(&[0.3, 0.0], 1 << 20, 0);
        let mut small = StepStore::default();
        small.reset(&[0.3, 0.0], 100, 0);
        let far = dense.bracket(40.0, next, walk);
        let near = small.bracket(40.0, next, walk);
        assert_eq!((far.s0, far.a0), (near.s0, near.a0));
        assert!(
            small.run_ages.len() < 200 && small.mark_ages.len() <= 3000 / STORE_MARK_SPACING + 2
        );
        for &age in &[0.0, 0.005, 1.234, 17.0, 29.99, 0.64, 12.8, 39.0] {
            let (a, b) = (
                dense.bracket(age, next, walk),
                small.bracket(age, next, walk),
            );
            assert_eq!(
                (a.a0, a.a1, a.s0, a.s1),
                (b.a0, b.a1, b.s0, b.s1),
                "age {age}"
            );
            assert!(a.a0 <= age && age <= a.a1, "age {age}");
        }
        assert_eq!(small.fell_off(), None);
    }
}
