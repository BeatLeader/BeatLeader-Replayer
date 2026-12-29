use super::SystemFrame;
use crate::curve::{curve_at, is_curve_mode, MinMaxCurve};
use crate::vecmath::{quat_rotate, Vector3};
use serde_json::Value;

/// The module's curves are read at percent x 0.01, at most this.
const CURVE_TIME_MAX: f64 = 0.99999;

const DIRECTION_EPSILON: f64 = 1e-30;

const DRAG_EPSILON: f64 = 1e-15;

/// Unity's ClampVelocityModule.
pub(super) struct LimitVelocity {
    magnitude: Option<MinMaxCurve>,
    axes: Option<[Option<MinMaxCurve>; 3]>,
    in_world_space: bool,
    dampen: f64,
    drag: Option<MinMaxCurve>,
    drag_by_size: bool,
    drag_by_velocity: bool,
}

#[derive(Clone, Copy)]
pub(super) struct LimitRandoms {
    pub(super) limit: f64,
    pub(super) drag: f64,
}

impl LimitVelocity {
    /// None when it changes nothing: the limit needs a dampen above 0, the drag a non-zero scalar.
    pub(super) fn parse(m: &Value) -> Option<LimitVelocity> {
        if !m.is_object() || m["enabled"].as_bool() == Some(false) {
            return None;
        }
        let dampen = m["dampen"].as_f64().unwrap_or(0.0);
        let drag = MinMaxCurve::parse(&m["drag"]).filter(|d| d.scalar != 0.0);
        if dampen <= 0.0 && drag.is_none() {
            return None;
        }
        let axes = m["separateAxis"].as_bool().unwrap_or(false).then(|| {
            [
                MinMaxCurve::parse(&m["x"]),
                MinMaxCurve::parse(&m["y"]),
                MinMaxCurve::parse(&m["z"]),
            ]
        });
        Some(LimitVelocity {
            magnitude: MinMaxCurve::parse(&m["magnitude"]),
            axes,
            in_world_space: m["inWorldSpace"].as_bool().unwrap_or(false),
            dampen,
            drag,
            drag_by_size: m["multiplyDragByParticleSize"].as_bool().unwrap_or(false),
            drag_by_velocity: m["multiplyDragByParticleVelocity"]
                .as_bool()
                .unwrap_or(false),
        })
    }

    pub(super) fn varies_with_age(&self) -> bool {
        is_curve_mode(self.magnitude.as_ref())
            || is_curve_mode(self.drag.as_ref())
            || self
                .axes
                .as_ref()
                .is_some_and(|a| a.iter().any(|c| is_curve_mode(c.as_ref())))
    }

    /// The stored velocity changes so that velocity + animated is limited; the animated part stays.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply(
        &self,
        velocity: &mut Vector3,
        animated: &Vector3,
        x: f64,
        randoms: LimitRandoms,
        size: f64,
        h: f64,
        frame: &SystemFrame,
        world: bool,
    ) {
        let t = x.clamp(0.0, CURVE_TIME_MAX);
        // World simulation space keeps world velocities: the limit and the drag are world speeds
        let scale = if world { frame.scale } else { [1.0; 3] };
        let scaled = |v: &Vector3| -> Vector3 { std::array::from_fn(|a| v[a] * scale[a]) };
        if self.dampen > 0.0 {
            let damp = 1.0 - (1.0 - self.dampen).powf(h.abs() * 30.0);
            match &self.axes {
                Some(axes) => {
                    self.limit_axes(axes, velocity, animated, t, randoms.limit, damp, frame)
                }
                None => {
                    let limit = curve_at(self.magnitude.as_ref(), t, randoms.limit);
                    let total = add(velocity, animated);
                    let len2 = dot(&scaled(&total), &scaled(&total));
                    let len = len2.sqrt();
                    let dir = if len2 > DIRECTION_EPSILON {
                        total.map(|c| c / len)
                    } else {
                        [0.0; 3]
                    };
                    let target = if limit < len {
                        len + (limit - len) * damp
                    } else {
                        len
                    };
                    *velocity = std::array::from_fn(|a| target * dir[a] - animated[a]);
                }
            }
        }
        if let Some(drag) = &self.drag {
            let total = add(velocity, animated);
            let speed = dot(&scaled(&total), &scaled(&total)).sqrt();
            let mut k = curve_at(Some(drag), t, randoms.drag);
            if self.drag_by_size {
                k *= std::f64::consts::PI * (0.5 * size) * (0.5 * size);
            }
            if self.drag_by_velocity {
                k *= speed * speed;
            }
            let slowed = (speed - k * h).max(0.0);
            let dir = if speed > DRAG_EPSILON {
                total.map(|c| c / speed)
            } else {
                [0.0; 3]
            };
            *velocity = std::array::from_fn(|a| slowed * dir[a] - animated[a]);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn limit_axes(
        &self,
        axes: &[Option<MinMaxCurve>; 3],
        velocity: &mut Vector3,
        animated: &Vector3,
        t: f64,
        random: f64,
        damp: f64,
        frame: &SystemFrame,
    ) {
        let world = |v: Vector3| {
            if self.in_world_space {
                vector_to_world(frame, v)
            } else {
                v
            }
        };
        let mut total = world(add(velocity, animated));
        let animated = world(*animated);
        for a in 0..3 {
            let limit = curve_at(axes[a].as_ref(), t, random);
            let s = total[a].abs();
            let limited = if s > limit { s + (limit - s) * damp } else { s };
            total[a] = if total[a] < 0.0 { -limited } else { limited };
        }
        let v = std::array::from_fn(|a| total[a] - animated[a]);
        *velocity = if self.in_world_space {
            frame.vector_to_frame(&v)
        } else {
            v
        };
    }
}

fn add(a: &Vector3, b: &Vector3) -> Vector3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn dot(a: &Vector3, b: &Vector3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn vector_to_world(frame: &SystemFrame, v: Vector3) -> Vector3 {
    let mut w = std::array::from_fn(|a| v[a] * frame.scale[a]);
    quat_rotate(&frame.rotation, &mut w);
    w
}
