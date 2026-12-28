use super::stepped_path::ORBIT_MAX_STEPS;

/// The viewer's limit, not a game rule: a life over ORBIT_MAX_STEPS steps takes this many at the
/// update's step, the rest longer.
pub(super) const PATH_EXACT_STEPS: usize = 4096;

#[derive(Clone, Copy)]
pub(super) struct PathGrid {
    h: f64,
    exact: usize,
    late: f64,
    pub(super) max_steps: usize,
}

impl PathGrid {
    pub(super) fn new(h: f64, life: f64) -> Self {
        let steps = ((life / h).ceil() as usize).saturating_add(1);
        if steps <= ORBIT_MAX_STEPS {
            return Self {
                h,
                exact: usize::MAX,
                late: h,
                max_steps: steps,
            };
        }
        let rest = life - PATH_EXACT_STEPS as f64 * h;
        Self {
            h,
            exact: PATH_EXACT_STEPS,
            late: (rest / (ORBIT_MAX_STEPS - PATH_EXACT_STEPS - 1) as f64).max(h),
            max_steps: ORBIT_MAX_STEPS,
        }
    }

    pub(super) fn uniform(&self, j: usize) -> bool {
        j < self.exact
    }

    pub(super) fn age(&self, j: usize) -> f64 {
        if j <= self.exact {
            j as f64 * self.h
        } else {
            self.exact as f64 * self.h + (j - self.exact) as f64 * self.late
        }
    }

    pub(super) fn span(&self, j: usize) -> f64 {
        if self.uniform(j) {
            self.h
        } else {
            self.late
        }
    }

    pub(super) fn min_step(&self, j: usize) -> f64 {
        if self.uniform(j) {
            0.0
        } else {
            self.late
        }
    }

    pub(super) fn index(&self, age: f64, phase: f64) -> usize {
        let x = age.max(0.0) / self.h + phase;
        if x < self.exact as f64 {
            return x.floor() as usize;
        }
        let late = (age.max(0.0) - self.age(self.exact)) / self.late + phase;
        self.exact + late.floor().max(0.0) as usize
    }

    pub(super) fn fraction(&self, age: f64, j: usize) -> f64 {
        if self.uniform(j) {
            (age / self.h - j as f64).clamp(0.0, 1.0)
        } else {
            ((age - self.age(j)) / self.late).clamp(0.0, 1.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_life_keeps_its_first_steps() {
        let h = 1.0 / 90.0;
        let short = PathGrid::new(h, 15.0);
        assert_eq!((short.max_steps, short.index(7.5, 0.0)), (1351, 675));
        let long = PathGrid::new(h, 1000.0);
        let edge = PATH_EXACT_STEPS as f64 * h;
        assert_eq!(long.span(PATH_EXACT_STEPS - 1), h);
        assert!(long.age(ORBIT_MAX_STEPS - 1) >= 1000.0 - 1e-9);
        for &age in &[0.0, 3.3, edge - 1e-6, edge, edge + 0.01, 500.0, 999.9] {
            let j = long.index(age, 0.0);
            let f = long.fraction(age, j);
            let at = long.age(j) + f * long.span(j);
            assert!((at - age).abs() < 1e-9 && f < 1.0, "age {age}: {j} {f}");
        }
    }
}
