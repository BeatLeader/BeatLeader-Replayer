use super::*;

mod cookie;
mod forward_add;
mod per_object;
#[cfg(test)]
mod tests;
mod vertex;

pub(super) use cookie::make_soft_cookie;
pub(super) use forward_add::f16_bits;
pub(super) use forward_add::{light_position, make_falloff, AddDraws, ADD_FACE, PROBE_ADD_FACE};
pub(super) use per_object::{box_sphere, ObjectLights};
use vertex::light_importance;
pub(super) use vertex::linear_light_color;

pub(super) struct Lighting {
    pub(super) light: Option<([f32; 4], [f32; 4])>,
    pub(super) ambient: Ambient,
    pub(super) fog: Fog,
    pub(super) vertex: VertexLights,
    pub(super) named: Vec<[f32; 4]>,
    /// unity_LightShadowBias, _LightShadowData, unity_ShadowFadeCenterAndType,
    /// _LightPositionRange, _LightProjectionParams
    pub(super) shadow: [[f32; 4]; 5],
    pub(super) world_to_light: Mat4,
    pub(super) world_to_shadow: Mat4,
    pub(super) shadow_offsets: [[f32; 4]; 4],
    pub(super) bloom_fog: BloomFogValues,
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
    pub(super) pixel: [PixelLight; MAX_PIXEL_LIGHTS],
}

/// A renderer's per-pixel lights are bits of a u8.
pub(super) const MAX_PIXEL_LIGHTS: usize = 8;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct PixelLight {
    pub(super) kind: pack::AddLight,
    pub(super) shadow: pack::AddShadow,
    pub(super) position: Vec3,
    pub(super) rotation: Quat,
    pub(super) range: f32,
    pub(super) spot_angle: f32,
    pub(super) color: [f32; 4],
    pub(super) cookie: Option<usize>,
    pub(super) cookie_size: f32,
    pub(super) shadow_strength: f32,
    pub(super) shadow_bias: f32,
    pub(super) shadow_near_plane: f32,
    pub(super) shadow_resolution: i64,
    pub(super) culling_mask: u32,
    /// (instance, node, light)
    pub(super) id: (usize, usize, usize),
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

/// A Light of the capture's LightManager set, in the order FindActiveLights walks it: from its
/// prefab's (Clone) root down, each component's name and sibling index.
#[derive(Clone, Debug, Default)]
pub struct DumpLight {
    pub path: Vec<String>,
    pub siblings: Vec<usize>,
    pub forward: Option<[f32; 3]>,
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct Ambient {
    pub(super) sh: [[f32; 4]; 7],
    pub(super) sky: [f32; 4],
    pub(super) equator: [f32; 4],
    pub(super) ground: [f32; 4],
}

/// Unity binds RenderSettings' fog values whether or not fog is on (a PSX shader culls beyond
/// `unity_FogStart.z + unity_FogColor.a * 255`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fog {
    pub(super) color: [f32; 4],
    pub(super) params: [f32; 4],
    pub(super) start: f32,
    pub(super) end: f32,
    pub(super) density: f32,
}

impl Fog {
    fn new(color: [f32; 4], density: f32, start: f32, end: f32) -> Fog {
        let ln2 = std::f32::consts::LN_2;
        Fog {
            color: [
                crate::env::gamma_to_linear(color[0]),
                crate::env::gamma_to_linear(color[1]),
                crate::env::gamma_to_linear(color[2]),
                color[3],
            ],
            params: [
                density / ln2.sqrt(),
                density / ln2,
                -1.0 / (end - start),
                end / (end - start),
            ],
            start,
            end,
            density,
        }
    }
}

impl Default for Fog {
    /// GameCore's RenderSettings
    fn default() -> Fog {
        Fog::new([0.0, 0.0, 0.0, 1.0], 0.05, 0.0, 300.0)
    }
}

impl VivifyRenderer {
    pub(super) fn lighting(&self) -> Lighting {
        Lighting {
            light: self.light,
            ambient: self.ambient,
            fog: self.fog,
            vertex: self.vertex_lights,
            named: self.named_texels(),
            shadow: self.shadow_values(),
            world_to_light: Mat4::IDENTITY,
            world_to_shadow: Mat4::IDENTITY,
            shadow_offsets: [[0.0; 4]; 4],
            bloom_fog: self.game.bloom_fog,
        }
    }

    pub(super) fn fog_at(&self, t: f32) -> Fog {
        let rs = Target::RenderSettings;
        let v = |name: &str| match self.show.value(&rs, name, t) {
            Some(PropValue::V(v)) => Some(v),
            _ => None,
        };
        let d = Fog::default();
        Fog::new(
            v("fogColor").unwrap_or([0.0, 0.0, 0.0, 1.0]),
            v("fogDensity").map_or(d.density, |x| x[0]),
            v("fogStartDistance").map_or(d.start, |x| x[0]),
            v("fogEndDistance").map_or(d.end, |x| x[0]),
        )
    }

    /// The main directional light, linearized (lightsUseLinearIntensity false).
    pub(super) fn main_light(&self) -> Option<([f32; 4], [f32; 4])> {
        let (ii, ni, li) = self.main_light_node()?;
        let inst = &self.instances[ii];
        let l = inst.light(ni, li);
        let fwd = inst.world_rotation(ni) * Vec3::Z;
        Some(([-fwd.x, -fwd.y, -fwd.z, 0.0], linear_light_color(&l)))
    }

    /// The first directional light (not ForceVertex) of the largest importance, x16 for one
    /// casting shadows; among equals the first of the set's hash order (`light_order`), when known.
    pub(super) fn main_light_node(&self) -> Option<(usize, usize, usize)> {
        let tied = self.main_light_ties();
        let Some(order) = self.light_order.as_deref().filter(|_| tied.len() > 1) else {
            return tied.first().map(|t| t.0);
        };
        tied.iter()
            .map(|t| t.0)
            .min_by_key(|&at| self.dump_light_index(order, at).unwrap_or(usize::MAX))
    }

    fn main_light_ties(&self) -> Vec<((usize, usize, usize), f32)> {
        let mut tied: Vec<((usize, usize, usize), f32)> = Vec::new();
        for (ii, inst) in self.instances.iter().enumerate() {
            if !self.active.get(ii).copied().unwrap_or(false) {
                continue;
            }
            for (ni, n) in inst.nodes.iter().enumerate() {
                if n.lights.is_empty() || !inst.active.get(ni).copied().unwrap_or(false) {
                    continue;
                }
                for (li, l) in (0..n.lights.len())
                    .map(|li| (li, inst.light(ni, li)))
                    .filter(|(_, l)| l.kind == 1 && l.render_mode != 2 && self.realtime_light(l))
                {
                    let brightness = light_importance(&l) * if l.shadows != 0 { 16.0 } else { 1.0 };
                    if tied.first().is_some_and(|b| b.1 > brightness) {
                        continue;
                    }
                    if tied.first().is_some_and(|b| b.1 < brightness) {
                        tied.clear();
                    }
                    tied.push(((ii, ni, li), brightness));
                }
            }
        }
        tied
    }

    fn light_chain(&self, ii: usize, ni: usize) -> (Vec<String>, Vec<usize>) {
        let nodes = &self.instances[ii].nodes;
        let mut chain = vec![ni];
        while let Some(p) = nodes[chain[chain.len() - 1]].parent {
            chain.push(p);
        }
        chain.reverse();
        let names = chain
            .iter()
            .enumerate()
            .map(|(k, &n)| match k {
                0 => format!("{}(Clone)", nodes[n].name),
                _ => nodes[n].name.clone(),
            })
            .collect();
        let siblings = chain
            .iter()
            .map(|&n| {
                (0..n)
                    .filter(|&j| nodes[j].parent == nodes[n].parent)
                    .count()
            })
            .collect();
        (names, siblings)
    }

    fn dump_light_index(
        &self,
        order: &[DumpLight],
        (ii, ni, _): (usize, usize, usize),
    ) -> Option<usize> {
        let (names, siblings) = self.light_chain(ii, ni);
        let fwd = self.instances[ii].world_rotation(ni) * Vec3::Z;
        let hits: Vec<usize> = (0..order.len())
            .filter(|&k| {
                let d = &order[k];
                d.path == names
                    && (d.siblings.len() != siblings.len() || d.siblings[1..] == siblings[1..])
            })
            .collect();
        let miss = |k: usize| {
            order[k]
                .forward
                .map_or(f32::INFINITY, |f| (Vec3::from(f) - fwd).length())
        };
        hits.into_iter()
            .min_by(|&a, &b| miss(a).total_cmp(&miss(b)))
    }

    /// diagnostic: the main light candidates of equal importance, when more than one, and the pick
    pub fn main_light_tie(&self) -> Option<String> {
        let tied = self.main_light_ties();
        if tied.len() < 2 {
            return None;
        }
        let pick = self.main_light_node();
        let list: Vec<String> = tied
            .iter()
            .map(|&((ii, ni, li), b)| {
                let dump = self
                    .light_order
                    .as_deref()
                    .and_then(|o| self.dump_light_index(o, (ii, ni, li)))
                    .map_or("-".to_string(), |k| k.to_string());
                let (names, siblings) = self.light_chain(ii, ni);
                format!(
                    "{}instance {ii} {} {:?} light {li} importance {b} dump #{dump}",
                    if pick == Some((ii, ni, li)) { "* " } else { "" },
                    names.join("/"),
                    &siblings[1..],
                )
            })
            .collect();
        Some(format!(
            "{} tied ({}): {}",
            tied.len(),
            if self.light_order.is_some() {
                "hash order from the capture"
            } else {
                "first"
            },
            list.join("; ")
        ))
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
