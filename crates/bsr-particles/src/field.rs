//! ParticleSystemForceField as UnityPlayer.dll 1.44.1 applies it (gravity only).

use crate::curve::{curve_at, curve_is_zero, MinMaxCurve};
use crate::rng::generate_random;
use crate::vecmath::Vector3;
use serde_json::Value;

/// GenerateRandom constants.
pub const GAME_HASH_EXTERNAL_MULTIPLIER: u32 = 0xe37a_82fb;
pub const GAME_HASH_FIELD_GRAVITY: u32 = 0xf04d_bbab;
/// ApplyForceField's gravity scale.
pub const GRAVITY_SCALE: f64 = 30.0;

#[derive(Clone, Debug)]
pub struct FieldParams {
    /// 0 Sphere, 1 Hemisphere, 2 Cylinder, 3 Box
    pub shape: i64,
    pub start: f64,
    pub end: f64,
    pub length: f64,
    pub focus: f64,
    pub gravity: Option<MinMaxCurve>,
    /// For the caller's log.
    pub unported: Vec<&'static str>,
}

impl FieldParams {
    pub fn parse(v: &Value) -> FieldParams {
        let f = |k: &str, d: f64| v[k].as_f64().unwrap_or(d);
        let set = |k: &str| !curve_is_zero(MinMaxCurve::parse(&v[k]).as_ref());
        let mut unported = Vec::new();
        if set("m_DirectionCurveX") || set("m_DirectionCurveY") || set("m_DirectionCurveZ") {
            unported.push("direction");
        }
        if set("m_RotationSpeedCurve") || set("m_RotationAttractionCurve") {
            unported.push("rotation");
        }
        if v["m_RotationRandomness"]
            .as_array()
            .is_some_and(|r| r.iter().any(|x| x.as_f64().unwrap_or(0.0) != 0.0))
        {
            unported.push("rotation randomness");
        }
        if set("m_DragCurve") {
            unported.push("drag");
        }
        if v["vectorField"].as_bool() == Some(true) {
            unported.push("vector field");
        }
        FieldParams {
            shape: v["m_Shape"].as_i64().unwrap_or(0),
            start: f("m_StartRange", 0.0),
            end: f("m_EndRange", 1.0),
            length: f("m_Length", 1.0),
            focus: f("m_GravityFocus", 0.0),
            gravity: MinMaxCurve::parse(&v["m_GravityCurve"]),
            unported,
        }
    }

    /// ApplyForceField returns at once for endRange 0.
    pub fn acts(&self) -> bool {
        self.end != 0.0 && self.gravity.as_ref().is_some_and(|g| g.scalar != 0.0)
    }

    /// (direction vector, distance, the curves' time), None outside.
    pub fn inside(&self, p: &Vector3) -> Option<(Vector3, f64, f64)> {
        let (q, d) = match self.shape {
            2 => {
                let q = [p[0], 0.0, p[2]];
                (q, (q[0] * q[0] + q[2] * q[2]).sqrt())
            }
            3 => (*p, p[0].abs().max(p[1].abs()).max(p[2].abs())),
            _ => (*p, (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()),
        };
        let outside = self.end < d
            || d < self.start
            || (self.shape == 1 && p[1] < 0.0)
            || (self.shape == 2 && 0.5 * self.length <= p[1].abs());
        if outside {
            return None;
        }
        let t = ((d.min(self.end) - self.start) / (self.end - self.start)).max(0.0);
        Some((q, d, if t.is_finite() { t } else { 0.0 }))
    }

    /// dv = this x dir, before the multiplier and the step.
    pub fn gravity_at(&self, d: f64, t: f64, rs: u32) -> f64 {
        let g = curve_at(
            self.gravity.as_ref(),
            t,
            generate_random(rs, GAME_HASH_FIELD_GRAVITY, 0),
        );
        let focus = self.start + self.focus * (self.end - self.start);
        -g * GRAVITY_SCALE * if d < focus { -1.0 } else { 1.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine(pub [[f64; 4]; 3]);

impl Affine {
    pub fn from_cols(c: &[[f32; 4]; 4]) -> Affine {
        Affine(std::array::from_fn(|r| {
            std::array::from_fn(|k| c[k][r] as f64)
        }))
    }

    pub fn point(&self, p: &Vector3) -> Vector3 {
        let m = &self.0;
        std::array::from_fn(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3])
    }

    pub fn vector(&self, v: &Vector3) -> Vector3 {
        let m = &self.0;
        std::array::from_fn(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2])
    }

    pub fn inverse(&self) -> Option<Affine> {
        let m = &self.0;
        let a = [
            [m[0][0], m[0][1], m[0][2]],
            [m[1][0], m[1][1], m[1][2]],
            [m[2][0], m[2][1], m[2][2]],
        ];
        let det = a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
            - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
            + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
        if !(det.abs() > 1e-300) {
            return None;
        }
        let inv = [
            [
                (a[1][1] * a[2][2] - a[1][2] * a[2][1]) / det,
                (a[0][2] * a[2][1] - a[0][1] * a[2][2]) / det,
                (a[0][1] * a[1][2] - a[0][2] * a[1][1]) / det,
            ],
            [
                (a[1][2] * a[2][0] - a[1][0] * a[2][2]) / det,
                (a[0][0] * a[2][2] - a[0][2] * a[2][0]) / det,
                (a[0][2] * a[1][0] - a[0][0] * a[1][2]) / det,
            ],
            [
                (a[1][0] * a[2][1] - a[1][1] * a[2][0]) / det,
                (a[0][1] * a[2][0] - a[0][0] * a[2][1]) / det,
                (a[0][0] * a[1][1] - a[0][1] * a[1][0]) / det,
            ],
        ];
        let t = [m[0][3], m[1][3], m[2][3]];
        Some(Affine(std::array::from_fn(|r| {
            let tr = -(inv[r][0] * t[0] + inv[r][1] * t[1] + inv[r][2] * t[2]);
            [inv[r][0], inv[r][1], inv[r][2], tr]
        })))
    }
}

#[derive(Clone, Debug)]
pub struct ActingField {
    pub params: std::rc::Rc<FieldParams>,
    pub world: Affine,
    pub inv: Affine,
}

#[derive(Clone, Debug)]
pub struct Externals {
    pub multiplier: Option<MinMaxCurve>,
    /// ParticleSystemGameObjectFilter: 0 LayerMask, 1 List, 2 LayerMaskAndList
    pub filter: i64,
    pub mask: u32,
    /// Node indices of the system's prefab (-1: none).
    pub list: Vec<i64>,
}

impl Externals {
    /// None also for a multiplier of 0 or less (Update returns at once).
    pub fn parse(m: &Value) -> Option<Externals> {
        if !m.is_object() || m["enabled"].as_bool() == Some(false) {
            return None;
        }
        let multiplier = MinMaxCurve::parse(&m["multiplierCurve"])
            .or_else(|| m["multiplier"].as_f64().map(MinMaxCurve::constant));
        if multiplier.as_ref().is_some_and(|c| !(c.scalar > 0.0)) {
            return None;
        }
        Some(Externals {
            multiplier,
            filter: m["influenceFilter"].as_i64().unwrap_or(0),
            mask: m["influenceMask"]["m_Bits"]
                .as_u64()
                .map_or(u32::MAX, |b| b as u32),
            list: m["influenceList"].as_array().map_or(Vec::new(), |l| {
                l.iter().map(|x| x.as_i64().unwrap_or(-1)).collect()
            }),
        })
    }

    /// ExternalForcesModule::IsAffectedBy.
    pub fn selects(&self, layer: u32, own_node: Option<u32>) -> bool {
        let by_mask = self.mask & (1u32 << layer.min(31)) != 0;
        let by_list = own_node.is_some_and(|n| self.list.contains(&(n as i64)));
        match self.filter {
            1 => by_list,
            2 => by_mask || by_list,
            _ => by_mask,
        }
    }

    pub fn multiplier_at(&self, x: f64, rs: u32) -> f64 {
        match &self.multiplier {
            Some(c) => curve_at(
                Some(c),
                x,
                generate_random(rs, GAME_HASH_EXTERNAL_MULTIPLIER, 0),
            ),
            None => 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn shapes_focus_filter() {
        let sphere = FieldParams::parse(
            &json!({"m_Shape": 0, "m_StartRange": 1.0, "m_EndRange": 5.0, "m_GravityFocus": 0.5, "m_GravityCurve": {"m": 0, "s": 2.0}}),
        );
        assert!(sphere.acts() && sphere.unported.is_empty());
        assert!(
            sphere.inside(&[0.5, 0.0, 0.0]).is_none() && sphere.inside(&[0.0, 5.1, 0.0]).is_none()
        );
        let (q, d, t) = sphere.inside(&[0.0, 3.0, 4.0]).unwrap();
        assert_eq!((q, d, t), ([0.0, 3.0, 4.0], 5.0, 1.0));
        let (_, d, t) = sphere.inside(&[2.0, 0.0, 0.0]).unwrap();
        assert!((d - 2.0).abs() < 1e-12 && (t - 0.25).abs() < 1e-12);
        // focus radius 3: pulled in outside it, pushed out inside
        assert_eq!(sphere.gravity_at(4.0, 0.75, 7), -60.0);
        assert_eq!(sphere.gravity_at(2.0, 0.25, 7), 60.0);
        let hemi = FieldParams {
            shape: 1,
            ..sphere.clone()
        };
        assert!(
            hemi.inside(&[0.0, -2.0, 0.0]).is_none() && hemi.inside(&[0.0, 2.0, 0.0]).is_some()
        );
        let cyl = FieldParams {
            shape: 2,
            length: 2.0,
            ..sphere.clone()
        };
        let (q, d, _) = cyl.inside(&[3.0, 0.5, 0.0]).unwrap();
        assert_eq!((q, d), ([3.0, 0.0, 0.0], 3.0));
        assert!(cyl.inside(&[3.0, 1.0, 0.0]).is_none(), "half the length");
        let bx = FieldParams {
            shape: 3,
            ..sphere.clone()
        };
        let (q, d, _) = bx.inside(&[1.5, -4.0, 2.0]).unwrap();
        assert_eq!((q, d), ([1.5, -4.0, 2.0], 4.0));
        // a zero end range never acts; the unported terms are named
        assert!(!FieldParams::parse(
            &json!({"m_EndRange": 0.0, "m_GravityCurve": {"m": 0, "s": 2.0}})
        )
        .acts());
        let odd = FieldParams::parse(
            &json!({"m_EndRange": 1.0, "m_DragCurve": {"m": 0, "s": 1.0}, "m_RotationRandomness": [0.0, 0.5], "vectorField": true}),
        );
        assert_eq!(
            odd.unported,
            vec!["rotation randomness", "drag", "vector field"]
        );
        let e = Externals::parse(&json!({"enabled": true, "multiplierCurve": {"m": 0, "s": 1.3}, "influenceFilter": 1, "influenceMask": {"m_Bits": 4294967295u32}, "influenceList": [4, null, -1]})).unwrap();
        assert!(e.selects(0, Some(4)) && !e.selects(0, Some(3)) && !e.selects(0, None));
        assert!((e.multiplier_at(0.3, 9) - 1.3).abs() < 1e-12);
        let m = Externals {
            filter: 0,
            mask: 1 << 12,
            ..e.clone()
        };
        assert!(m.selects(12, None) && !m.selects(0, Some(4)));
        let both = Externals {
            filter: 2,
            mask: 1 << 12,
            ..e
        };
        assert!(both.selects(12, None) && both.selects(0, Some(4)) && !both.selects(0, None));
        // the inverse of a rotated, scaled, translated affine
        let a = Affine([
            [0.0, -2.0, 0.0, 1.0],
            [2.0, 0.0, 0.0, -3.0],
            [0.0, 0.0, 0.5, 7.0],
        ]);
        let p = [0.3, -1.2, 4.0];
        let back = a.inverse().unwrap().point(&a.point(&p));
        assert!((0..3).all(|i| (back[i] - p[i]).abs() < 1e-12), "{back:?}");
    }
}
