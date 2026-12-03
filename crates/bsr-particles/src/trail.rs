//! The TrailModule: a trail behind each particle (PerParticle) or ribbons through the particles (Ribbon). Seek-pure: a
//! trail's points are the particle's states at earlier ages, not a recorded history.
//!
//! A record = [`TRAIL_POINTS`] points, head (newest) first, two vec4 each: (world position, width) and (the Color32
//! bits, the texture coordinate along the trail, 0, 0); the engine makes the camera-facing strip.
//!
//! Approximations: points at evenly spaced ages (Unity drops a vertex per `minVertexDistance` moved); width and color
//! are the particle's current ones along the whole trail; ribbons run newest to oldest particle (unverified).

use serde_json::Value;

use crate::curve::{mmc, mmg, Mmc, Mmg};

pub const TRAIL_POINTS: usize = 13;
/// vec4s per trail record.
pub const TRAIL_STRIDE: u32 = 2 * TRAIL_POINTS as u32;

#[derive(Debug, Clone)]
pub struct Trail {
    /// ParticleSystemTrailMode: 0 PerParticle, 1 Ribbon
    pub mode: i64,
    pub ratio: f64,
    pub lifetime: Option<Mmc>,
    pub width: Option<Mmc>,
    pub color_trail: Option<Mmg>,
    pub color_life: Option<Mmg>,
    pub inherit_color: bool,
    pub size_affects_width: bool,
    pub size_affects_lifetime: bool,
    pub ribbons: usize,
    /// ParticleSystemTrailTextureMode: 0 Stretch, 1 Tile, 2 DistributePerSegment, 3 RepeatPerSegment
    pub texture_mode: i64,
    pub attach_to_transform: bool,
    /// The vertices stay where they were dropped, not moving with a Local-space system (needs a pose history).
    pub world_space: bool,
    /// Off: a dead particle's trail stays until its vertices expire (needs a pose history).
    pub die_with_particles: bool,
    /// Sets how many points a long trail gets.
    pub min_vertex_distance: f64,
}

impl Trail {
    pub fn parse(m: &Value) -> Option<Trail> {
        if !m.is_object() || m["enabled"].as_bool() == Some(false) || m["enabled"].as_i64() == Some(0) {
            return None;
        }
        let b = |k: &str, d: bool| match &m[k] {
            Value::Bool(x) => *x,
            Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
            _ => d,
        };
        Some(Trail {
            mode: m["mode"].as_i64().unwrap_or(0),
            ratio: m["ratio"].as_f64().unwrap_or(1.0),
            lifetime: Mmc::parse(&m["lifetime"]),
            width: Mmc::parse(&m["widthOverTrail"]),
            color_trail: Mmg::parse(&m["colorOverTrail"]),
            color_life: Mmg::parse(&m["colorOverLifetime"]),
            inherit_color: b("inheritParticleColor", true),
            size_affects_width: b("sizeAffectsWidth", true),
            size_affects_lifetime: b("sizeAffectsLifetime", false),
            ribbons: m["ribbonCount"].as_i64().unwrap_or(1).max(1) as usize,
            texture_mode: m["textureMode"].as_i64().unwrap_or(0),
            attach_to_transform: b("attachRibbonsToTransform", false),
            world_space: b("worldSpace", false),
            die_with_particles: b("dieWithParticles", true),
            min_vertex_distance: m["minVertexDistance"].as_f64().unwrap_or(0.2).max(1e-3),
        })
    }

    /// The longest a trail can last (seconds) for particles living up to `life_max`; 0 for a size-scaled lifetime (not
    /// bounded).
    pub fn max_duration(&self, life_max: f64) -> f64 {
        if self.size_affects_lifetime {
            return 0.0;
        }
        crate::curve::mmc_max_abs(self.lifetime.as_ref()) * life_max
    }

    /// The trail's lifetime in seconds (the curve is a fraction of the particle's lifetime) at normalized age `x`.
    pub fn duration(&self, life: f64, x: f64, r: f64, size: f64) -> f64 {
        let d = mmc(self.lifetime.as_ref(), x, r).max(0.0) * life;
        if self.size_affects_lifetime {
            d * size
        } else {
            d
        }
    }

    /// (width, rgba) at `t` along a trail (0 the head, 1 the tail) of a particle at normalized age `x`.
    pub fn point(&self, t: f64, x: f64, r: f64, size: f64, particle_color: [f64; 4]) -> (f64, [f64; 4]) {
        let w = if self.width.is_some() { mmc(self.width.as_ref(), t, r) } else { 1.0 } * if self.size_affects_width { size } else { 1.0 };
        let mut c = if self.inherit_color { particle_color } else { [1.0; 4] };
        if self.color_trail.is_some() {
            let ct = mmg(self.color_trail.as_ref(), t, r);
            for i in 0..4 {
                c[i] *= ct[i];
            }
        }
        if self.color_life.is_some() {
            let cl = mmg(self.color_life.as_ref(), x, r);
            for i in 0..4 {
                c[i] *= cl[i];
            }
        }
        (w, c)
    }
}

/// rgba 0..1 as Color32 bits.
pub fn pack_color(c: [f64; 4]) -> u32 {
    let b = |v: f64| ((v.clamp(0.0, 1.0) * 255.0) + 0.5) as u32;
    b(c[0]) | b(c[1]) << 8 | b(c[2]) << 16 | b(c[3]) << 24
}

/// One trail point: (world position, width, rgba 0..1, t along the trail).
pub type TrailPoint = ([f64; 3], f64, [f64; 4], f64);

pub fn push_record(out: &mut Vec<[f32; 4]>, points: &[TrailPoint], texture_mode: i64) {
    push_record_from(out, points, texture_mode, 0, 0.0);
}

/// Appends one trail record whose first point is vertex `first` of its trail, the texture coordinate per
/// `texture_mode`: Stretch / DistributePerSegment t, Tile the distance from the head (in world units, from `u0`),
/// RepeatPerSegment the vertex index. Returns the last point's coordinate (a ribbon's next record goes on from it).
pub fn push_record_from(out: &mut Vec<[f32; 4]>, points: &[TrailPoint], texture_mode: i64, first: usize, u0: f64) -> f64 {
    let mut u = u0;
    let mut prev: Option<[f64; 3]> = None;
    for (j, (p, w, c, t)) in points.iter().enumerate() {
        if let Some(q) = prev {
            u += ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
        }
        prev = Some(*p);
        let uv = match texture_mode {
            1 => u,
            3 => (first + j) as f64,
            _ => *t,
        };
        out.push([p[0] as f32, p[1] as f32, p[2] as f32, *w as f32]);
        out.push([f32::from_bits(pack_color(*c)), uv as f32, 0.0, 0.0]);
    }
    u
}

/// Appends a trail of any length as records of TRAIL_POINTS points sharing their end points (the last one padded with
/// its final point); the texture coordinate runs on over the whole trail.
pub fn push_chunked(out: &mut Vec<[f32; 4]>, points: &[TrailPoint], texture_mode: i64) {
    let n = points.len();
    let (mut start, mut u0) = (0, 0.0);
    while start + 1 < n {
        let end = (start + TRAIL_POINTS - 1).min(n - 1);
        let mut rec = [points[end]; TRAIL_POINTS];
        rec[..=end - start].copy_from_slice(&points[start..=end]);
        u0 = push_record_from(out, &rec, texture_mode, start, u0);
        start = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_and_points() {
        let m = json!({
            "enabled": true, "mode": 0, "ratio": 1.0, "lifetime": {"m": 0, "s": 0.5}, "widthOverTrail": {"m": 0, "s": 0.2},
            "inheritParticleColor": true, "sizeAffectsWidth": true, "sizeAffectsLifetime": false, "ribbonCount": 1, "textureMode": 1,
            "colorOverTrail": {"m": 0, "a": [1.0, 1.0, 1.0, 0.5]}
        });
        let t = Trail::parse(&m).unwrap();
        assert_eq!(t.duration(4.0, 0.3, 0.5, 2.0), 2.0);
        let (w, c) = t.point(0.0, 0.3, 0.5, 2.0, [1.0, 0.0, 0.0, 1.0]);
        assert!((w - 0.4).abs() < 1e-9);
        assert_eq!(c, [1.0, 0.0, 0.0, 0.5]);
        assert!(Trail::parse(&json!({"enabled": false})).is_none());
        // Tile: the distance from the head; Stretch: t
        let pts = [([1.0, 2.0, 3.0], 0.5, [1.0; 4], 0.0), ([1.0, 2.0, 5.0], 0.25, [0.0, 0.0, 0.0, 1.0], 1.0)];
        let mut out = Vec::new();
        assert_eq!(push_record_from(&mut out, &pts, 1, 0, 1.0), 3.0);
        assert_eq!(out.len(), 4);
        assert_eq!(out[0], [1.0, 2.0, 3.0, 0.5]);
        assert_eq!((out[1][1], out[3][1]), (1.0, 3.0));
        assert_eq!(out[1][0].to_bits(), 0xffff_ffff);
        out.clear();
        push_record(&mut out, &pts, 0);
        assert_eq!((out[1][1], out[3][1]), (0.0, 1.0));
    }
}
