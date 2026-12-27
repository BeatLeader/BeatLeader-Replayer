use super::stepped_path::ORBIT_MAX_STEPS;
use super::{Sim, SystemFrame};
use crate::vecmath::{quat_rotate, Vector3};

/// The engine's clocks round through f32.
const LAG_TOLERANCE: f64 = 1e-4;

pub(crate) struct OrbitFrames {
    pub(crate) first: i64,
    pub(crate) step: f64,
    pub(crate) lag: f64,
    pub(crate) samples: Vec<Option<SystemFrame>>,
}

impl OrbitFrames {
    fn at(&self, tau: f64) -> Option<SystemFrame> {
        let u = (tau - self.lag) / self.step;
        let k = u.floor();
        let last = self.samples.len() as i64 - 1;
        let sample = |k: i64| self.samples[(k - self.first).clamp(0, last) as usize];
        match (sample(k as i64), sample(k as i64 + 1)) {
            (Some(a), Some(b)) => Some(a.lerp(&b, u - k)),
            (a, b) => a.or(b),
        }
    }
}

impl SystemFrame {
    pub(crate) fn lerp(&self, b: &SystemFrame, f: f64) -> SystemFrame {
        let mix = |x: &Vector3, y: &Vector3| -> Vector3 {
            std::array::from_fn(|a| x[a] + (y[a] - x[a]) * f)
        };
        let dot: f64 = (0..4).map(|a| self.rotation[a] * b.rotation[a]).sum();
        let sign = if dot < 0.0 { -1.0 } else { 1.0 };
        let q: [f64; 4] = std::array::from_fn(|a| {
            self.rotation[a] + (sign * b.rotation[a] - self.rotation[a]) * f
        });
        let norm = q.iter().map(|v| v * v).sum::<f64>().sqrt();
        SystemFrame {
            gravity_local: mix(&self.gravity_local, &b.gravity_local),
            rotation: q.map(|v| v / norm),
            position: mix(&self.position, &b.position),
            scale: mix(&self.scale, &b.scale),
        }
    }

    fn vector_to_world(&self, v: &Vector3) -> Vector3 {
        let mut w = std::array::from_fn(|a| v[a] * self.scale[a]);
        quat_rotate(&self.rotation, &mut w);
        w
    }
}

impl Sim {
    pub(crate) fn orbits(&self) -> bool {
        self.orbital_on && self.orbital.is_some()
    }

    pub(crate) fn orbit_lead(&self) -> f64 {
        let orbit_step = self.orbital.as_ref().map_or(0.0, |o| o.step);
        let capped = self.life_max / (ORBIT_MAX_STEPS - 1) as f64;
        2.0 * orbit_step.max(self.field_step).max(capped)
    }

    pub(super) fn frames_lag(&self) -> Option<f64> {
        self.orbit_frames.as_ref().map(|f| f.lag)
    }

    pub(super) fn frames_hold(&self, lag: Option<f64>) -> bool {
        match (lag, self.frames_lag()) {
            (None, None) => true,
            (Some(a), Some(b)) => (a - b).abs() <= LAG_TOLERANCE,
            _ => false,
        }
    }

    /// VelocityModule turns a World-space orbit in the update's frame (scale inferred).
    pub(super) fn orbit_in_frame(
        &self,
        birth: f64,
        at: f64,
        p: &Vector3,
        turn: impl Fn(&Vector3) -> Vector3,
    ) -> Vector3 {
        let frames = self
            .orbit_frames
            .as_ref()
            .and_then(|f| Some((f.at(birth)?, f.at(at)?)))
            .filter(|(b, c)| b != c);
        let Some((b, c)) = frames else {
            return turn(p);
        };
        let local = c.point_to_frame(&b.point_to_world(p));
        b.vector_to_frame(&c.vector_to_world(&turn(&local)))
    }
}
