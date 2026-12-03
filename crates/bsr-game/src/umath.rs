//! Unity math the way the game evaluates it.
//!
//! Under Mono a C# float expression is evaluated in double and rounded to float where it is stored (a field, a local,
//! an argument, a Vector3 component, a return value); some outputs depend on those last bits. So each C# statement is
//! computed in `f64` and rounded with [`st`] exactly where the decompiled code stores. glam is used where the game's own
//! operators are float component math (Vector3 operators, Quaternion products).

use glam::{EulerRot, Mat3, Quat, Vec2, Vec3};

/// A C# float store: the double-evaluated expression rounded to float.
#[inline]
pub fn st(x: f64) -> f32 {
    x as f32
}

/// A float operand inside a double-evaluated expression.
#[inline]
pub fn d(x: f32) -> f64 {
    x as f64
}

/// MathF.PI (float).
pub const PI_F: f32 = std::f32::consts::PI;

/// Mathf.LerpUnclamped.
#[inline]
pub fn lerp_unclamped(a: f32, b: f32, t: f32) -> f32 {
    st(d(a) + (d(b) - d(a)) * d(t))
}

/// Mathf.Lerp.
#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    lerp_unclamped(a, b, clamp01(t))
}

#[inline]
pub fn clamp01(t: f32) -> f32 {
    t.clamp(0.0, 1.0)
}

/// Mathf.RoundToInt: Math.Round of the float argument, ties to even.
#[inline]
pub fn round_to_int(f: f32) -> i32 {
    (f as f64).round_ties_even() as i32
}

/// Vector3.LerpUnclamped: one float store per component.
#[inline]
pub fn lerp3_unclamped(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    Vec3::new(lerp_unclamped(a.x, b.x, t), lerp_unclamped(a.y, b.y, t), lerp_unclamped(a.z, b.z, t))
}

/// Vector3 operator +: one float store per component.
#[inline]
pub fn add3(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(st(d(a.x) + d(b.x)), st(d(a.y) + d(b.y)), st(d(a.z) + d(b.z)))
}

/// Vector3.normalized: a magnitude <= 1e-5 gives zero (matters where a bezier derivative vanishes at a dot-ended arc).
#[inline]
pub fn normalized(v: Vec3) -> Vec3 {
    let len = v.length();
    if len > 1e-5 {
        v / len
    } else {
        Vec3::ZERO
    }
}

/// Vector3.Angle in radians: 0 when either vector is (near) zero.
pub fn angle3(a: Vec3, b: Vec3) -> f32 {
    let den = ((a.length_squared() as f64) * (b.length_squared() as f64)).sqrt();
    if den < 1e-15 {
        0.0
    } else {
        ((a.dot(b) as f64 / den).clamp(-1.0, 1.0)).acos() as f32
    }
}

/// Vector2.Angle in degrees.
pub fn angle2_deg(from: Vec2, to: Vec2) -> f32 {
    let num = ((from.length_squared() as f64) * (to.length_squared() as f64)).sqrt();
    if num < 1.000_000_003_627_49e-15 {
        0.0
    } else {
        st(((from.dot(to) as f64 / num).clamp(-1.0, 1.0)).acos() * 57.295_78)
    }
}

/// Vector2.SignedAngle in degrees; Mathf.Sign(0) is +1.
pub fn signed_angle2_deg(from: Vec2, to: Vec2) -> f32 {
    let cross = from.x * to.y - from.y * to.x;
    let sign = if cross >= 0.0 { 1.0 } else { -1.0 };
    angle2_deg(from, to) * sign
}

/// Vector2Extensions.SignedAngleToLine: the smaller signed angle to the line (either direction).
pub fn signed_angle_to_line(vec: Vec2, line: Vec2) -> f32 {
    let f1 = signed_angle2_deg(vec, line);
    let f2 = signed_angle2_deg(vec, -line);
    if f1.abs() >= f2.abs() {
        f2
    } else {
        f1
    }
}

/// Quaternion.Euler in degrees: Ry · Rx · Rz.
#[inline]
pub fn euler_deg(x: f32, y: f32, z: f32) -> Quat {
    Quat::from_euler(EulerRot::YXZ, y.to_radians(), x.to_radians(), z.to_radians())
}

/// Quaternion.Euler(0, y, 0): the 90/360 lane rotation.
#[inline]
pub fn yaw_deg(y: f32) -> Quat {
    if y == 0.0 {
        Quat::IDENTITY
    } else {
        Quat::from_rotation_y(y.to_radians())
    }
}

/// An angle wrapped into [0, 360) as Quaternion.eulerAngles reports it.
#[inline]
pub fn wrap360(a: f32) -> f32 {
    let r = a.rem_euclid(360.0);
    if r >= 360.0 {
        0.0
    } else {
        r
    }
}

/// Quaternion.Slerp.
#[inline]
pub fn slerp(a: Quat, b: Quat, t: f32) -> Quat {
    a.slerp(b, clamp01(t))
}

/// Quaternion.Lerp: `b`'s sign matched to `a`, linear, normalized.
pub fn nlerp(a: Quat, b: Quat, t: f32) -> Quat {
    let t = clamp01(t);
    let s = if a.dot(b) < 0.0 { -t } else { t };
    let u = 1.0 - t;
    Quat::from_xyzw(a.x * u + b.x * s, a.y * u + b.y * s, a.z * u + b.z * s, a.w * u + b.w * s).normalize()
}

/// Quaternion.LookRotation: a zero forward gives identity; an `up` parallel to `forward` picks another perpendicular
/// axis.
pub fn look_rotation(forward: Vec3, up: Vec3) -> Quat {
    let z = forward.normalize_or_zero();
    if z == Vec3::ZERO {
        return Quat::IDENTITY;
    }
    let x = up.cross(z);
    if x.length_squared() < 1e-12 {
        return Quat::from_rotation_arc(Vec3::Z, z);
    }
    let x = x.normalize();
    let y = z.cross(x);
    Quat::from_mat3(&Mat3::from_cols(x, y, z)).normalize()
}

/// EaseType values.
pub mod ease {
    pub const NONE: i32 = -1;
    pub const LINEAR: i32 = 0;
}

/// Interpolation.Interpolate(t, easeType).
pub fn interpolate(t: f32, ease: i32) -> f32 {
    let t = t as f64;
    let p = f64::powf;
    let out_bounce = |mut t: f64| -> f64 {
        if t < 0.36364 {
            121.0 / 16.0 * t * t
        } else if t < 0.72727 {
            t -= 0.54545;
            121.0 / 16.0 * t * t + 0.75
        } else if t < 0.90909 {
            t -= 0.81818;
            121.0 / 16.0 * t * t + 15.0 / 16.0
        } else {
            t -= 0.95455;
            121.0 / 16.0 * t * t + 63.0 / 64.0
        }
    };
    let pi = std::f64::consts::PI;
    let v = match ease {
        1 => t * t,
        2 => 1.0 - (1.0 - t) * (1.0 - t),
        3 => {
            if t >= 0.5 {
                (4.0 - 2.0 * t) * t - 1.0
            } else {
                2.0 * t * t
            }
        }
        4 => 1.0 - (t * pi / 2.0).cos(),
        5 => (t * pi / 2.0).sin(),
        6 => -((pi * t).cos() - 1.0) / 2.0,
        7 => t * t * t,
        8 => 1.0 - p(1.0 - t, 3.0),
        9 => {
            if t >= 0.5 {
                1.0 - p(-2.0 * t + 2.0, 3.0) / 2.0
            } else {
                4.0 * t * t * t
            }
        }
        10 => t * t * t * t,
        11 => 1.0 - p(1.0 - t, 4.0),
        12 => {
            if t >= 0.5 {
                1.0 - p(-2.0 * t + 2.0, 4.0) / 2.0
            } else {
                8.0 * t * t * t * t
            }
        }
        13 => t * t * t * t * t,
        14 => 1.0 - p(1.0 - t, 5.0),
        15 => {
            if t >= 0.5 {
                1.0 - p(-2.0 * t + 2.0, 5.0) / 2.0
            } else {
                16.0 * t * t * t * t * t
            }
        }
        16 => {
            if t == 0.0 {
                0.0
            } else {
                p(2.0, 10.0 * t - 10.0)
            }
        }
        17 => {
            if t == 1.0 {
                1.0
            } else {
                1.0 - p(2.0, -10.0 * t)
            }
        }
        18 => {
            if t == 0.0 {
                0.0
            } else if t == 1.0 {
                1.0
            } else if t >= 0.5 {
                (2.0 - p(2.0, -20.0 * t + 10.0)) / 2.0
            } else {
                p(2.0, 20.0 * t - 10.0) / 2.0
            }
        }
        19 => 1.0 - (1.0 - t * t).sqrt(),
        20 => (1.0 - (t - 1.0) * (t - 1.0)).sqrt(),
        21 => {
            if t >= 0.5 {
                ((1.0 - p(-2.0 * t + 2.0, 2.0)).sqrt() + 1.0) / 2.0
            } else {
                (1.0 - (1.0 - p(2.0 * t, 2.0)).sqrt()) / 2.0
            }
        }
        22 => 2.70158 * t * t * t - 1.70158 * t * t,
        23 => 1.0 + 2.70158 * p(t - 1.0, 3.0) + 1.70158 * p(t - 1.0, 2.0),
        24 => {
            if t >= 0.5 {
                (p(2.0 * t - 2.0, 2.0) * (3.594_909_4 * (2.0 * t - 2.0) + 2.594_909_4) + 2.0) / 2.0
            } else {
                (p(2.0 * t, 2.0) * (7.189_819 * t - 2.594_909_4)) / 2.0
            }
        }
        25 => {
            if t == 0.0 {
                0.0
            } else if t == 1.0 {
                1.0
            } else {
                -p(2.0, 10.0 * t - 10.0) * ((t * 10.0 - 10.75) * 2.0944).sin()
            }
        }
        26 => {
            if t == 0.0 {
                0.0
            } else if t == 1.0 {
                1.0
            } else {
                p(2.0, -10.0 * t) * ((t * 10.0 - 0.75) * 2.0944).sin() + 1.0
            }
        }
        27 => {
            if t == 0.0 {
                0.0
            } else if t == 1.0 {
                1.0
            } else if t >= 0.5 {
                (p(2.0, -20.0 * t + 10.0) * ((20.0 * t - 11.125) * 1.3963).sin()) / 2.0 + 1.0
            } else {
                -(p(2.0, 20.0 * t - 10.0) * ((20.0 * t - 11.125) * 1.3963).sin()) / 2.0
            }
        }
        28 => 1.0 - out_bounce(1.0 - t),
        29 => out_bounce(t),
        30 => {
            if t >= 0.5 {
                (1.0 + out_bounce(2.0 * t - 1.0)) / 2.0
            } else {
                (1.0 - out_bounce(1.0 - 2.0 * t)) / 2.0
            }
        }
        100 => {
            if t >= 0.517 {
                1.0 + 2.70158 * p(1.665 * (t - 0.4) - 1.0, 3.0) + 1.70158 * p(1.665 * (t - 0.4) - 1.0, 2.0)
            } else {
                5.014 * t * t * t
            }
        }
        101 => {
            if t >= 0.3 {
                p(2.0, -10.0 * (t - 0.2)) * (t * 10.0 * 2.0944).sin() + 1.0
            } else {
                37.037 * t * t * t
            }
        }
        102 => {
            if t >= 0.72727 {
                if t < 0.90909 {
                    let u = t - 0.81818;
                    121.0 / 16.0 * u * u + 15.0 / 16.0
                } else {
                    let u = t - 0.95455;
                    121.0 / 16.0 * u * u + 63.0 / 64.0
                }
            } else if t < 0.36364 {
                20.796 * t * t * t
            } else {
                let u = t - 0.54545;
                121.0 / 16.0 * u * u + 0.75
            }
        }
        // linear, and anything unknown
        _ => t,
    };
    v as f32
}

/// Easing.InOutQuad.
#[inline]
pub fn in_out_quad(t: f32) -> f32 {
    let t = t as f64;
    st(if t >= 0.5 { (4.0 - 2.0 * t) * t - 1.0 } else { 2.0 * t * t })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn euler_matches_unity_order() {
        let q = euler_deg(0.0, 0.0, 180.0);
        assert!((q.z.abs() - 1.0).abs() < 1e-6 && q.w.abs() < 1e-6);
        // Unity rotates z, then x, then y
        let e = euler_deg(30.0, 40.0, 50.0);
        let p = Quat::from_rotation_y(40f32.to_radians()) * Quat::from_rotation_x(30f32.to_radians()) * Quat::from_rotation_z(50f32.to_radians());
        assert!(e.dot(p).abs() > 0.999_999);
    }

    #[test]
    fn middle_rotation_from_dump() {
        // a game dump's _middleRotation euler angles and quaternion
        let q = euler_deg(15.36171, 358.23889, 192.68529);
        let want = Quat::from_xyzw(-0.029_900_499, -0.131_138_74, 0.984_618_6, -0.111_511_41);
        assert!(q.dot(want).abs() > 0.999_999_9, "{q:?}");
    }

    #[test]
    fn look_rotation_identity_and_turn() {
        assert!(look_rotation(Vec3::Z, Vec3::Y).dot(Quat::IDENTITY).abs() > 0.999_999);
        assert!(look_rotation(Vec3::X, Vec3::Y).dot(euler_deg(0.0, 90.0, 0.0)).abs() > 0.999_999);
    }

    #[test]
    fn rounding_and_angles() {
        assert_eq!(round_to_int(2.5), 2);
        assert_eq!(round_to_int(3.5), 4);
        assert_eq!(round_to_int(-2.5), -2);
        assert!((signed_angle2_deg(Vec2::new(0.0, -1.0), Vec2::new(1.0, 0.0)) - 90.0).abs() < 1e-4);
        assert_eq!(normalized(Vec3::new(1e-6, 0.0, 0.0)), Vec3::ZERO);
    }
}
