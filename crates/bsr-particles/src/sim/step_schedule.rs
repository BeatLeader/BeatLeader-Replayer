use super::stepped_path::MAX_PARTICLE_DT;

/// Update1b's equal sub-steps <= maximumParticleDeltaTime.
#[derive(Default)]
pub(crate) struct StepSchedule {
    origin: (f64, f64),
    frames: Vec<f64>,
    ends: Vec<f64>,
    complete: bool,
    epoch: u64,
    on_run_frames: bool,
}

impl StepSchedule {
    pub(crate) fn set_run_frames(&mut self, origin: (f64, f64), frames: &[f64]) {
        self.set(origin, frames, true);
        self.on_run_frames = true;
    }

    pub(crate) fn set(&mut self, origin: (f64, f64), frames: &[f64], complete: bool) {
        self.on_run_frames = false;
        let kept = self.frames.len();
        let extends = !self.ends.is_empty()
            && self.origin == origin
            && frames.len() >= kept
            && frames[..kept] == self.frames[..];
        if !extends {
            self.epoch += 1;
            self.origin = origin;
            self.frames.clear();
            self.ends.clear();
        }
        self.complete = complete;
        let mut prev = self.ends.last().copied().unwrap_or(origin.0);
        for &end in &frames[self.frames.len()..] {
            if end > prev {
                let n = ((end - prev) / MAX_PARTICLE_DT).ceil().max(1.0) as usize;
                self.ends
                    .extend((1..n).map(|k| prev + (end - prev) * k as f64 / n as f64));
                self.ends.push(end);
                prev = end;
            }
        }
        self.frames.extend_from_slice(&frames[self.frames.len()..]);
        if self.ends.is_empty() {
            self.clear();
        }
    }

    pub(crate) fn clear(&mut self) {
        if !self.ends.is_empty() {
            self.epoch += 1;
        }
        self.frames.clear();
        self.ends.clear();
    }

    pub(crate) fn covers(&self, origin: (f64, f64), until: f64) -> bool {
        self.active()
            && self.origin == origin
            && (self.complete || self.ends.last().is_some_and(|&e| e >= until))
    }

    pub(super) fn active(&self) -> bool {
        !self.ends.is_empty()
    }

    pub(super) fn on_run_frames(&self) -> Option<&Self> {
        (self.on_run_frames && self.active()).then_some(self)
    }

    pub(super) fn run_epoch(&self) -> u64 {
        if self.on_run_frames {
            self.epoch()
        } else {
            0
        }
    }

    pub(super) fn epoch(&self) -> u64 {
        if self.active() {
            self.epoch
        } else {
            0
        }
    }

    pub(super) fn next_age(&self, birth: f64, age: f64, min_step: f64) -> Option<f64> {
        let at = birth + age;
        let eps = 1e-9 * at.abs().max(1.0);
        let first = self.ends.partition_point(|&e| e <= at + eps);
        let k = first + self.ends[first..].partition_point(|&e| e - at < min_step);
        self.ends.get(k).map(|&e| e - birth)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn extend_ages(
        &self,
        birth: f64,
        ages: &mut Vec<f64>,
        scheduled: &mut usize,
        until: f64,
        step: impl Fn(usize) -> (f64, f64),
        max_len: usize,
    ) {
        while ages.len() < max_len && (ages.len() < 2 || ages[ages.len() - 1] < until) {
            let last = ages[ages.len() - 1];
            let (h, min_step) = step(ages.len() - 1);
            match self.next_age(birth, last, min_step) {
                Some(next) if *scheduled + 1 == ages.len() => {
                    ages.push(next);
                    *scheduled += 1;
                }
                _ => ages.push(last + h),
            }
        }
    }

    pub(super) fn outgrown(
        &self,
        birth: f64,
        ages: &[f64],
        scheduled: usize,
        steps: usize,
        min_step: f64,
    ) -> bool {
        scheduled < steps && self.next_age(birth, ages[scheduled], min_step).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_split_at_the_particle_step_and_extend_in_place() {
        let close = |a: &[f64], b: &[f64]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-12)
        };
        let mut s = StepSchedule::default();
        s.set((0.0, 0.0), &[1.5, 1.5, 1.7], false);
        assert!(
            close(&s.ends, &[0.3, 0.6, 0.9, 1.2, 1.5, 1.7]),
            "{:?}",
            s.ends
        );
        let epoch = s.epoch();
        s.set((0.0, 0.0), &[1.5, 1.5, 1.7, 1.75], false);
        assert_eq!((s.epoch(), s.ends.len()), (epoch, 7));
        assert!(s.covers((0.0, 0.0), 1.75) && !s.covers((0.0, 0.0), 1.8));
        assert!(!s.covers((0.0, 1.0), 1.0));
        s.set((0.0, 0.0), &[1.4, 1.75], true);
        assert!(s.covers((0.0, 0.0), 9.0));
        assert_ne!(s.epoch(), epoch);
        assert!(
            close(&s.ends, &[0.28, 0.56, 0.84, 1.12, 1.4, 1.575, 1.75]),
            "{:?}",
            s.ends
        );
        let age = |birth, age, min| s.next_age(birth, age, min).unwrap();
        assert!((age(0.25, 0.0, 0.0) - 0.03).abs() < 1e-12);
        assert!((age(1.0, 0.0, 0.5) - 0.575).abs() < 1e-12);
        assert!((age(1.0, 0.575, 0.0) - 0.75).abs() < 1e-12);
        assert_eq!(s.next_age(1.0, 0.75, 0.0), None);
        s.set((0.0, 0.0), &[0.0], false);
        assert_eq!(s.epoch(), 0);
    }
}
