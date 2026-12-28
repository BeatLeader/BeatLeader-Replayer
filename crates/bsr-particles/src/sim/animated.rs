use super::profile::SampledProfile;
use super::Sim;
use crate::curve::{
    curve_at, curve_at_scalars, curve_max_abs, gradient_at, is_curve_mode, GradientMode,
    MinMaxCurve,
};

/// Unity reads the start values and shape angle at each emission, the rest every frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimatedProperty {
    StartLifetime,
    StartRotation,
    StartColor,
    StartAlpha,
    GravityModifier,
    ShapeAngle,
    Velocity,
    Radial,
    Orbital,
    RotationBySpeed,
    SpeedModifier,
    TrailLifetime,
}

pub(super) struct AnimatedValues {
    pub(super) scalar: SampledProfile,
    pub(super) min_scalar: SampledProfile,
}

impl AnimatedValues {
    pub(super) fn at(&self, t: f64, axis: usize) -> (f64, f64) {
        (self.scalar.sample(t)[axis], self.min_scalar.sample(t)[axis])
    }
}

#[derive(Default)]
pub(super) struct Animated {
    pub(super) start_lifetime: Option<AnimatedValues>,
    pub(super) start_rotation: Option<AnimatedValues>,
    pub(super) start_color: Option<AnimatedValues>,
    pub(super) start_alpha: Option<AnimatedValues>,
    pub(super) gravity: Option<AnimatedValues>,
    pub(super) shape_angle: Option<AnimatedValues>,
    pub(super) velocity: Option<AnimatedValues>,
    pub(super) radial: Option<AnimatedValues>,
    pub(super) orbital: Option<AnimatedValues>,
    pub(super) rotation_by_speed: Option<AnimatedValues>,
    pub(super) speed_modifier: Option<AnimatedValues>,
    pub(super) trail_lifetime: Option<AnimatedValues>,
    trail_peak: Option<(f64, f64)>,
    trail_rose: Option<(f64, f64, bool)>,
}

impl Sim {
    pub(super) fn speed_modifier_at(&self, x: f64, r: f64, t: f64) -> f64 {
        let Some((c, _)) = &self.speed_modifier else {
            return 1.0;
        };
        match &self.animated.speed_modifier {
            Some(a) => {
                let (s, n) = a.at(self.profile_time(t), 0);
                curve_at_scalars(Some(c), x, r, s, n)
            }
            None => curve_at(Some(c), x, r),
        }
    }

    pub(super) fn animated_speed_integrals(
        &self,
        a: &AnimatedValues,
        two: bool,
        birth: f64,
        pre: f64,
        age: f64,
        r: f64,
    ) -> (f64, f64, f64) {
        let mix = |hi: f64, lo: f64| if two { lo + (hi - lo) * r } else { hi };
        let span = (age - pre).max(0.0);
        let tb = self.profile_time(birth + pre);
        let ((d_hi, v_hi), (d_lo, v_lo)) =
            (a.scalar.effect(tb, span), a.min_scalar.effect(tb, span));
        let (d, v) = (mix(d_hi[0], d_lo[0]), mix(v_hi[0], v_lo[0]));
        let now = if age < pre {
            1.0
        } else {
            let (s, n) = a.at(tb + span, 0);
            mix(s, n)
        };
        (pre + v, 0.5 * pre * pre + (span + pre) * v - d, now)
    }
}

impl Animated {
    pub(super) fn moves(&self) -> bool {
        self.gravity.is_some() || self.velocity.is_some()
    }

    pub(super) fn orbits(&self) -> bool {
        self.radial.is_some() || self.orbital.is_some()
    }
}

impl Sim {
    pub(super) fn profile_time(&self, t: f64) -> f64 {
        t - self.prewarm_span + self.force_origin
    }

    /// TrailModule::Update's CalculateLifetime reads the module every update, for every vertex.
    pub(crate) fn trail_lifetime_scalars(&self, t: f64) -> Option<(f64, f64)> {
        let a = self.animated.trail_lifetime.as_ref()?;
        Some(a.at(self.profile_time(t), 0))
    }

    pub(crate) fn trail_lifetime_peak(&self) -> Option<(f64, f64)> {
        self.animated.trail_peak
    }

    pub(crate) fn trail_lifetime_rose(&mut self, t: f64, window: f64) -> bool {
        if let Some((key, w, rose)) = self.animated.trail_rose {
            if (key - t).abs() <= 1e-9 * t.abs().max(1.0) && w == window {
                return rose;
            }
        }
        let Some(a) = self.animated.trail_lifetime.as_ref() else {
            return false;
        };
        let h = self.field_step;
        let tp = self.profile_time(t);
        let (s, n) = a.at(tp, 0);
        let steps = if h > 0.0 && window > 0.0 {
            (window / h).ceil().min(1e6) as usize
        } else {
            0
        };
        let rose = (1..=steps).any(|k| {
            let (sk, nk) = a.at(tp - k as f64 * h, 0);
            sk < s || nk < n
        });
        self.animated.trail_rose = Some((t, window, rose));
        rose
    }

    pub(super) fn start_rotation_at(
        &self,
        curve: Option<&MinMaxCurve>,
        axis: usize,
        birth: f64,
        loop_time: f64,
        r: f64,
    ) -> f64 {
        match &self.animated.start_rotation {
            Some(a) => {
                let (scalar, min_scalar) = a.at(self.profile_time(birth), axis);
                curve_at_scalars(curve, loop_time, r, scalar, min_scalar)
            }
            None => curve_at(curve, loop_time, r),
        }
    }

    /// maxColor / minColor only count in the Color and TwoColors modes.
    pub(super) fn start_color_at(&self, birth: f64, loop_time: f64, r: f64) -> [f64; 4] {
        let gradient = self.initial.start_color.as_ref();
        let (rgb, alpha) = (&self.animated.start_color, &self.animated.start_alpha);
        let Some(g) = gradient.filter(|g| {
            (rgb.is_some() || alpha.is_some())
                && matches!(g.mode, GradientMode::Color | GradientMode::TwoColors)
        }) else {
            return gradient_at(gradient, loop_time, r);
        };
        let t = self.profile_time(birth);
        let (mut max, mut min) = (g.max_color, g.min_color);
        if let Some(a) = rgb {
            max[..3].copy_from_slice(&a.scalar.sample(t));
            min[..3].copy_from_slice(&a.min_scalar.sample(t));
        }
        if let Some(a) = alpha {
            max[3] = a.scalar.sample(t)[0];
            min[3] = a.min_scalar.sample(t)[0];
        }
        if g.mode == GradientMode::Color {
            max
        } else {
            std::array::from_fn(|i| min[i] + (max[i] - min[i]) * r)
        }
    }

    pub fn set_animated(
        &mut self,
        property: AnimatedProperty,
        step: f64,
        scalar: &[[f64; 3]],
        min_scalar: &[[f64; 3]],
    ) -> Result<(), &'static str> {
        let (Some(scalar), Some(min_scalar)) = (
            SampledProfile::new(step, scalar.to_vec()),
            SampledProfile::new(step, min_scalar.to_vec()),
        ) else {
            return Err("no samples");
        };
        self.set_animated_profiles(property, scalar, min_scalar)
    }

    pub fn set_animated_profiles(
        &mut self,
        property: AnimatedProperty,
        scalar: SampledProfile,
        min_scalar: SampledProfile,
    ) -> Result<(), &'static str> {
        if property == AnimatedProperty::StartLifetime {
            if let Some(c) = &self.initial.start_lifetime {
                let mut peak = c.clone();
                peak.scalar = scalar.max_abs()[0];
                peak.min_scalar = min_scalar.max_abs()[0];
                self.life_max = self.life_max.max(curve_max_abs(Some(&peak)));
            }
        }
        let values = Some(AnimatedValues { scalar, min_scalar });
        match property {
            AnimatedProperty::StartLifetime => {
                self.cap_binds = self.cap_can_bind();
                self.animated.start_lifetime = values;
            }
            AnimatedProperty::ShapeAngle if self.shape.is_some() => {
                self.animated.shape_angle = values;
            }
            AnimatedProperty::ShapeAngle => return Err("no shape module"),
            AnimatedProperty::StartRotation => self.animated.start_rotation = values,
            AnimatedProperty::StartColor => self.animated.start_color = values,
            AnimatedProperty::StartAlpha => self.animated.start_alpha = values,
            AnimatedProperty::RotationBySpeed if self.rotation_by_speed.is_some() => {
                self.animated.rotation_by_speed = values;
            }
            AnimatedProperty::RotationBySpeed => return Err("no RotationBySpeed module"),
            AnimatedProperty::TrailLifetime => {
                self.animated.trail_peak = values
                    .as_ref()
                    .map(|a| (a.scalar.max_abs()[0], a.min_scalar.max_abs()[0]));
                self.animated.trail_lifetime = values;
                self.animated.trail_rose = None;
                return Ok(());
            }
            AnimatedProperty::SpeedModifier => {
                let curves = self.velocity_over_lifetime.as_ref().map(|v| &v.curves);
                if curves.is_some_and(|c| c.iter().any(|c| is_curve_mode(c.as_ref()))) {
                    return Err("velocity curves");
                }
                if self.animated.moves() {
                    return Err("an animated velocity or gravity");
                }
                if self
                    .speed_modifier
                    .as_ref()
                    .is_some_and(|(c, _)| is_curve_mode(Some(c)))
                {
                    return Err("a speedModifier curve");
                }
                self.speed_modifier
                    .get_or_insert_with(|| (MinMaxCurve::constant(1.0), None));
                self.animated.speed_modifier = values;
            }
            _ if self.speed_modifier.is_some() => return Err("a speed modifier"),
            AnimatedProperty::GravityModifier if self.gravity_curve => {
                return Err("a gravityModifier curve")
            }
            AnimatedProperty::GravityModifier => self.animated.gravity = values,
            AnimatedProperty::Velocity => {
                if self
                    .velocity_over_lifetime
                    .as_ref()
                    .is_some_and(|v| v.curves.iter().any(|c| is_curve_mode(c.as_ref())))
                {
                    return Err("velocity curves");
                }
                self.animated.velocity = values;
            }
            AnimatedProperty::Radial | AnimatedProperty::Orbital => {
                let Some(o) = &self.orbital else {
                    return Err("no orbital velocity");
                };
                let curves = if property == AnimatedProperty::Radial {
                    std::slice::from_ref(&o.radial)
                } else {
                    &o.angular_velocity[..]
                };
                if curves.iter().any(|c| is_curve_mode(c.as_ref())) {
                    return Err("orbital curves");
                }
                if property == AnimatedProperty::Radial {
                    self.animated.radial = values;
                } else {
                    self.animated.orbital = values;
                }
            }
        }
        self.schedule = None;
        self.schedule_until = -1.0;
        self.clear_cache();
        Ok(())
    }
}
