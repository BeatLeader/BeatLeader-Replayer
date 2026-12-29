use super::animated::AnimatedValues;
use super::build::driven_two_constants;
use super::particle_init::ParticleInit;
use super::Sim;
use crate::curve::{
    curve_at, curve_at_scalars, curve_is_zero, is_curve_mode, CurveMode, MinMaxCurve,
};
use crate::vecmath::Vector3;
use serde_json::Value;

/// Unity adds the curve at clamp01(|velocity + animated| * scale + offset) after ClampVelocity.
pub(super) struct RotationBySpeed {
    /// x, y, z; without separateAxes only `curve`, on z.
    axes: [Option<MinMaxCurve>; 3],
    pub(super) separate_axes: bool,
    scale: f64,
    offset: f64,
}

impl RotationBySpeed {
    pub(super) fn parse(module: &Value) -> Option<RotationBySpeed> {
        if !module.is_object() || module["enabled"].as_bool() == Some(false) {
            return None;
        }
        let separate_axes = module["separateAxes"].as_bool().unwrap_or(false);
        let curve = |key: &str| MinMaxCurve::parse(&module[key]);
        let axes = if separate_axes {
            [curve("x"), curve("y"), curve("curve")]
        } else {
            [None, None, curve("curve")]
        };
        let (low, high) = (
            module["range"][0].as_f64().unwrap_or(0.0),
            module["range"][1].as_f64().unwrap_or(1.0),
        );
        // an empty range keeps range.x as the scale
        let scale = if (high - low).abs() > 1e-9 {
            1.0 / (high - low)
        } else {
            low
        };
        Some(RotationBySpeed {
            axes,
            separate_axes,
            scale,
            offset: -low * scale,
        })
    }

    pub(super) fn reads_speed(&self, animated: bool) -> bool {
        self.axes
            .iter()
            .any(|c| is_curve_mode(c.as_ref()) && (animated || !curve_is_zero(c.as_ref())))
    }

    pub(super) fn draws_random(&self) -> bool {
        self.axes.iter().flatten().any(|c| {
            matches!(c.mode, CurveMode::TwoConstants | CurveMode::TwoCurves)
                && !curve_is_zero(Some(c))
        })
    }

    fn axis_value(
        &self,
        axis: usize,
        t: f64,
        random: f64,
        driven: Option<(&AnimatedValues, f64)>,
    ) -> f64 {
        let curve = self.axes[axis].as_ref();
        if curve.is_none() {
            return 0.0;
        }
        match driven {
            Some((values, time)) => {
                let (scalar, min_scalar) = values.at(time, axis);
                curve_at_scalars(curve, t, random, scalar, min_scalar)
            }
            None => curve_at(curve, t, random),
        }
    }

    pub(super) fn angular_velocity(
        &self,
        speed: f64,
        random: f64,
        driven: Option<(&AnimatedValues, f64)>,
    ) -> Vector3 {
        let t = (speed * self.scale + self.offset).clamp(0.0, 1.0);
        std::array::from_fn(|axis| self.axis_value(axis, t, random, driven))
    }

    pub(super) fn constant_turn(
        &self,
        random: f64,
        driven: Option<&AnimatedValues>,
        start: f64,
        age: f64,
    ) -> Vector3 {
        let Some(values) = driven else {
            return self
                .angular_velocity(0.0, random, None)
                .map(|w| w * age.max(0.0));
        };
        let (_, max) = values.scalar.effect(start, age.max(0.0));
        let (_, min) = values.min_scalar.effect(start, age.max(0.0));
        std::array::from_fn(|axis| match &self.axes[axis] {
            Some(c) if driven_two_constants(Some(c)) => {
                min[axis] + (max[axis] - min[axis]) * random
            }
            Some(_) => max[axis],
            None => 0.0,
        })
    }
}

impl Sim {
    pub(super) fn rotation_by_speed_steps(&self) -> bool {
        self.rotation_by_speed
            .as_ref()
            .is_some_and(|r| r.reads_speed(self.animated.rotation_by_speed.is_some()))
    }

    pub(super) fn rotation_by_speed_turn(&self, particle: &ParticleInit, age: f64) -> Vector3 {
        match &self.rotation_by_speed {
            Some(r) if !self.rotation_by_speed_steps() => r
                .constant_turn(
                    particle.rotation_by_speed_random,
                    self.animated.rotation_by_speed.as_ref(),
                    self.profile_time(particle.birth),
                    age,
                )
                .map(|w| w * particle.rotation_sign),
            _ => [0.0; 3],
        }
    }

    pub(super) fn rotation_by_speed_rate(
        &self,
        particle: &ParticleInit,
        speed: f64,
        time: f64,
    ) -> Vector3 {
        let Some(r) = &self.rotation_by_speed else {
            return [0.0; 3];
        };
        let driven = self.animated.rotation_by_speed.as_ref().map(|a| (a, time));
        r.angular_velocity(speed, particle.rotation_by_speed_random, driven)
            .map(|w| w * particle.rotation_sign)
    }
}
