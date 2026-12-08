use super::*;

mod forward_add;
#[cfg(test)]
mod tests;
mod vertex;

pub(super) use forward_add::{f16_bits, f16_value, make_falloff, ADD_FACE};

pub(super) struct Lighting {
    pub(super) light: Option<([f32; 4], [f32; 4])>,
    pub(super) ambient: Ambient,
    pub(super) vertex: VertexLights,
    pub(super) named: Vec<[f32; 4]>,
    pub(super) shadow: [[f32; 4]; 3],
    pub(super) world_to_light: Mat4,
}

/// Shade4PointLights: unity_4LightAtten0 = 25 / range², colours linear x intensity.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct VertexLights {
    pub(super) count: usize,
    pub(super) x: [f32; 4],
    pub(super) y: [f32; 4],
    pub(super) z: [f32; 4],
    pub(super) atten: [f32; 4],
    pub(super) colors: [[f32; 4]; 4],
    pub(super) pixel_count: usize,
    pub(super) pixel: [[f32; 8]; 4],
}

/// UpdateFinalAmbientProbe's Trilight SH (a 2 x 2 texel cubemap on SH L2, cosine-convolved) as
/// ShadeSH9 reads it.
pub(super) fn trilight_sh(sky: f32, equator: f32, ground: f32) -> (f32, f32, f32, f32) {
    let k = sky + ground - 2.0 * equator;
    let c0 = (sky + ground + 4.0 * equator) / 6.0 - 5.0 * k / 96.0;
    let c1 = (sky - ground) / (3.0 * 1.5f32.sqrt());
    let c2 = 15.0 * k / 96.0;
    (c0 + 0.5 * c2, c1, -0.5 * c2, -0.5 * c2)
}

pub(super) fn spans_cover(spans: &[(f32, f32)], a: f32, b: f32) -> bool {
    let mut covered = a;
    for &(s, e) in spans {
        if covered >= b || s > covered {
            break;
        }
        covered = covered.max(e);
    }
    a.is_finite() && covered >= b
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct Ambient {
    pub(super) sh: [[f32; 4]; 7],
    pub(super) sky: [f32; 4],
    pub(super) equator: [f32; 4],
    pub(super) ground: [f32; 4],
}

impl VivifyRenderer {
    /// The brightest active directional light (not ForceVertex), linearized
    /// (lightsUseLinearIntensity false).
    pub(super) fn main_light(&self) -> Option<([f32; 4], [f32; 4])> {
        let (ii, ni, li) = self.main_light_node()?;
        let inst = &self.instances[ii];
        let l = &inst.nodes[ni].lights[li];
        let c = l.color;
        let fwd = inst.world[ni]
            .transform_vector3(Vec3::Z)
            .normalize_or_zero();
        let k = l.intensity;
        let g = crate::env::gamma_to_linear;
        Some((
            [-fwd.x, -fwd.y, -fwd.z, 0.0],
            [g(c[0] * k), g(c[1] * k), g(c[2] * k), 1.0],
        ))
    }

    pub(super) fn main_light_node(&self) -> Option<(usize, usize, usize)> {
        let mut best: Option<(f32, (usize, usize, usize))> = None;
        for (ii, inst) in self.instances.iter().enumerate() {
            if !self.active.get(ii).copied().unwrap_or(false) {
                continue;
            }
            for (ni, n) in inst.nodes.iter().enumerate() {
                if n.lights.is_empty() || !inst.active.get(ni).copied().unwrap_or(false) {
                    continue;
                }
                for (li, l) in n
                    .lights
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| l.enabled && l.kind == 1 && l.render_mode != 2)
                {
                    let c = l.color;
                    let brightness = l.intensity * (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]);
                    if best.as_ref().is_some_and(|b| b.0 >= brightness) {
                        continue;
                    }
                    best = Some((brightness, (ii, ni, li)));
                }
            }
        }
        best.map(|(_, at)| at)
    }

    /// DynamicGI.UpdateEnvironment after each set; zero until an event sets it.
    pub(super) fn ambient_at(&self, t: f32) -> Ambient {
        if let Some(c) = self.ambient_override {
            let mut a = Ambient {
                sky: [c[0], c[1], c[2], 1.0],
                equator: [c[0], c[1], c[2], 1.0],
                ground: [c[0], c[1], c[2], 1.0],
                sh: [[0.0; 4]; 7],
            };
            for k in 0..3 {
                a.sh[k][3] = c[k];
            }
            return a;
        }
        let rs = Target::RenderSettings;
        let v = |name: &str| match self.show.value(&rs, name, t) {
            Some(PropValue::V(v)) => Some(v),
            _ => None,
        };
        let lin = |c: [f32; 4]| {
            [
                crate::env::gamma_to_linear(c[0]),
                crate::env::gamma_to_linear(c[1]),
                crate::env::gamma_to_linear(c[2]),
                c[3],
            ]
        };
        // ambientLight is ambientSkyColor's other name
        let sky = v("ambientSkyColor").or(v("ambientLight"));
        let (equator, ground) = (v("ambientEquatorColor"), v("ambientGroundColor"));
        // before any event GameCore's RenderSettings: Flat ambient, sky black, ambient probe zero
        let mode = v("ambientMode").map_or(3, |m| m[0] as i64);
        if sky.is_none() && equator.is_none() && ground.is_none() && v("ambientMode").is_none() {
            return Ambient::default();
        }
        let mut a = Ambient {
            sky: lin(sky.unwrap_or([0.0, 0.0, 0.0, 1.0])),
            equator: lin(equator.unwrap_or([0.0, 0.176_704_15, 0.323_529_42, 0.0])),
            ground: lin(ground.unwrap_or([0.0, 0.333_328_25, 0.610_294_1, 0.0])),
            sh: [[0.0; 4]; 7],
        };
        match mode {
            3 => {
                for c in 0..3 {
                    a.sh[c][3] = a.sky[c];
                }
            }
            1 => {
                for c in 0..3 {
                    let (w, y, b, cc) = trilight_sh(a.sky[c], a.equator[c], a.ground[c]);
                    a.sh[c] = [0.0, y, 0.0, w];
                    a.sh[3 + c] = [0.0, 0.0, b, 0.0];
                    a.sh[6][c] = cc;
                }
            }
            // Skybox (0) / Custom (4): the probe of a skybox / a custom probe (not known here:
            // none)
            _ => {}
        }
        a
    }
}
