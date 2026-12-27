use crate::sim::{AnimatedProperty, SampledProfile};

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Lag(pub(super) Vec<(f64, f64)>);

impl Lag {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn behind(&self, p: f64) -> f64 {
        let k = &self.0;
        let i = k.partition_point(|&(x, _)| x <= p);
        if i == 0 {
            return k.first().map_or(0.0, |&(_, b)| b);
        }
        if i == k.len() {
            return k[i - 1].1;
        }
        let ((x0, b0), (x1, b1)) = (k[i - 1], k[i]);
        b0 + (b1 - b0) * (p - x0) / (x1 - x0)
    }

    pub(super) fn system(&self, a: f64) -> f64 {
        let k = &self.0;
        let i = k.partition_point(|&(x, b)| x + b <= a);
        if i == 0 {
            return k.first().map_or(a, |&(_, b)| a - b);
        }
        if i == k.len() {
            return a - k[i - 1].1;
        }
        let ((x0, b0), (x1, b1)) = (k[i - 1], k[i]);
        x0 + (x1 - x0) * (a - x0 - b0) / (x1 + b1 - x0 - b0)
    }

    pub(super) fn rate_times(&self, times: &[f64]) -> Vec<f64> {
        times.iter().map(|&a| self.system(a)).collect()
    }

    pub(super) fn frames(&self, step: f64, values: &[[f64; 3]]) -> Option<SampledProfile> {
        let (k, n) = (&self.0, values.len());
        if k.is_empty() || n == 0 || step <= 0.0 {
            return None;
        }
        let animator = |a: f64| -> [f64; 3] {
            let x = (a / step).max(0.0);
            let j = x.floor() as usize;
            if j + 1 >= n {
                return values[n - 1];
            }
            let f = x - j as f64;
            std::array::from_fn(|c| values[j][c] + (values[j + 1][c] - values[j][c]) * f)
        };
        let mut s = Segments::default();
        let (x0, b0) = k[0];
        let mut p = 0.0;
        while p < x0 {
            let next = (p + step).min(x0);
            s.push(p, animator(p + b0), next, animator(next + b0));
            p = next;
        }
        // the Animator's value holds over its frame's particle step (UnityPlayer 1.44.1 player loop)
        for w in k.windows(2) {
            let v = animator(w[1].0 + w[1].1);
            s.push(w[0].0, v, w[1].0, v);
        }
        let (xl, bl) = k[k.len() - 1];
        let mut p = xl;
        for j in ((xl / step).floor() as i64 + 1).max(0) as usize..n {
            let next = j as f64 * step;
            if next > p {
                s.push(p, animator(p + bl), next, animator(next + bl));
                p = next;
            }
        }
        if s.starts.is_empty() {
            let v = animator(x0 + b0);
            s.push(x0, v, x0 + step, v);
        }
        SampledProfile::segments(s.at, s.starts, s.ends)
    }

    pub(super) fn held(&self, step: f64, values: &[f64]) -> Vec<f64> {
        let n = values.len();
        (0..n)
            .map(|i| {
                let p = i as f64 * step;
                let behind = self.behind(p);
                if behind == 0.0 {
                    return values[i];
                }
                let j = ((p + behind) / step - 1e-9).ceil().max(0.0) as usize;
                values[j.min(n - 1)]
            })
            .collect()
    }
}

#[derive(Default)]
struct Segments {
    at: Vec<f64>,
    starts: Vec<[f64; 3]>,
    ends: Vec<[f64; 3]>,
}

impl Segments {
    fn push(&mut self, t0: f64, f0: [f64; 3], t1: f64, f1: [f64; 3]) {
        let from = self.at.last().copied().unwrap_or(t0);
        if t1 > from {
            if self.at.is_empty() {
                self.at.push(from);
            }
            self.starts.push(f0);
            self.ends.push(f1);
            self.at.push(t1);
        }
    }
}

type Animated = (AnimatedProperty, f64, Vec<[f64; 3]>, Vec<[f64; 3]>);

#[derive(Clone, Default)]
pub(super) struct AnimatorInputs {
    pub(super) lag: Lag,
    pub(super) rate: Option<(Vec<f64>, Vec<f64>)>,
    pub(super) animated: Vec<Animated>,
    pub(super) force: Option<(f64, Vec<[f64; 3]>)>,
    pub(super) looping: Option<(f64, Vec<f64>)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    // a frame from clock 1.0 to 1.3 that took 0.5 s off: Animator 1.0 to 1.8
    fn one_frame() -> Lag {
        Lag(vec![(1.0, 0.0), (1.3, 0.5)])
    }

    #[test]
    fn maps_both_ways() {
        let lag = one_frame();
        let close = |a: f64, b: f64| (a - b).abs() < 1e-12;
        for (p, a) in [(0.5, 0.5), (1.0, 1.0), (1.15, 1.4), (1.3, 1.8), (2.0, 2.5)] {
            assert!(close(p + lag.behind(p), a), "{p} -> {}", p + lag.behind(p));
            assert!(close(lag.system(a), p), "{a} -> {}", lag.system(a));
        }
        assert_eq!(Lag::default().system(3.0), 3.0);
        // a frame at speed 0: the Animator moves on, the clock holds
        let held = Lag(vec![(1.0, 0.0), (1.0, 0.4)]);
        assert!(close(held.system(1.2), 1.0) && close(held.system(1.6), 1.2));
        assert!(close(1.0 + held.behind(1.0), 1.4));
        // the song behind the clock at the start, ahead later
        let drift = Lag(vec![(0.0, -0.1), (1.0, 0.2)]);
        for p in [-0.5, 0.0, 0.5, 1.0, 3.0] {
            assert!(close(drift.system(p + drift.behind(p)), p), "{p}");
        }
        assert!(close(drift.behind(-1.0), -0.1) && close(drift.behind(0.5), 0.05));
    }

    #[test]
    fn profiles_move_onto_the_clock() {
        let lag = one_frame();
        let times = lag.rate_times(&[0.75, 1.8, 2.25]);
        assert!(times
            .iter()
            .zip([0.75, 1.3, 1.75])
            .all(|(t, w)| (t - w).abs() < 1e-12));
        let values: Vec<[f64; 3]> = (0..12).map(|i| [i as f64 * 0.25; 3]).collect();
        let moved = lag.frames(0.25, &values).unwrap();
        for p in [0.0, 0.5, 0.9, 1.0] {
            assert!((moved.sample(p)[0] - p).abs() < 1e-12, "{p}");
        }
        for p in [1.01, 1.15, 1.3] {
            assert!((moved.sample(p)[0] - 1.8).abs() < 1e-12, "{p}");
        }
        assert!((moved.sample(1.5)[0] - 2.0).abs() < 1e-12);
        assert!((moved.sample(2.75)[0] - 2.75).abs() < 1e-12);
        let (_, v) = moved.effect(1.0, 0.3);
        assert!((v[0] - 1.8 * 0.3).abs() < 1e-12, "{v:?}");
        let on_grid = Lag(vec![(0.0, 0.0), (0.1, 0.0)]).frames(1.0 / 60.0, &values);
        assert!((on_grid.unwrap().sample(0.05)[0] - 1.5).abs() < 1e-12);
        let looping = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0];
        let moved = lag.held(0.25, &looping);
        assert_eq!(
            moved,
            vec![1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0]
        );
    }
}
