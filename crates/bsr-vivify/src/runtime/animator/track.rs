#[derive(Debug, Clone)]
pub(super) struct Track {
    pub(super) hash: u32,
    pub(super) kind: u8,
    pub(super) default: f32,
    pub(super) steps: Vec<(f32, f32)>,
    pub(super) cum: Vec<f64>,
    pub(super) triggers: Vec<(f32, bool)>,
}

impl Track {
    fn index(&self, t: f32) -> Option<usize> {
        self.steps.partition_point(|s| s.0 <= t).checked_sub(1)
    }

    pub(super) fn value(&self, t: f32) -> f32 {
        self.index(t).map_or(self.default, |i| self.steps[i].1)
    }

    pub(super) fn integral(&self, t: f32) -> f64 {
        match self.index(t) {
            None => self.default as f64 * t as f64,
            Some(i) => self.cum[i] + self.steps[i].1 as f64 * (t - self.steps[i].0) as f64,
        }
    }

    pub(super) fn reach(&self, from: f32, target: f64, rising: bool) -> Option<f32> {
        let mut at = from;
        let mut acc = self.integral(from);
        let mut i = self.index(from);
        loop {
            let v = i.map_or(self.default, |k| self.steps[k].1) as f64;
            let end = match i {
                None => self.steps.first().map(|s| s.0),
                Some(k) => self.steps.get(k + 1).map(|s| s.0),
            };
            let need = target - acc;
            let span = end.map_or(f64::INFINITY, |e| (e - at) as f64);
            if (rising && v > 0.0 && need <= v * span) || (!rising && v < 0.0 && need >= v * span) {
                return Some(at + (need / v) as f32);
            }
            let e = end?;
            acc += v * (e - at) as f64;
            at = e;
            i = Some(i.map_or(0, |k| k + 1));
        }
    }
}
