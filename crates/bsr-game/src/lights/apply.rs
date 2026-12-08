//! What each light component does with the color LightWithIdManager hands it (ColorWasSet)

use serde_json::Value;

use super::env::{boolv, f32v, i32v, light_id_of};
use super::scheme::{gamma_to_linear, grayscale, linear, linear_to_gamma, Color, CLEAR};

#[derive(Clone, Debug)]
pub(crate) enum Params {
    /// TubeBloomPrePassLightWithId: _setColorOnly keeps the tube's serialized alpha.
    Tube {
        set_color_only: bool,
        own_alpha: f32,
    },
    StaticTube {
        color: Color,
    },
    Instanced(Instanced),
    Material(Material),
    Sprite(Sprite),
    /// RectangleFakeGlowLightWithId: a *= _alphaMul, floored to _minAlpha; rgb as given.
    FakeGlow {
        alpha_mul: f32,
        min_alpha: Option<f32>,
    },
    /// ParticleSystemLightWithId(s): main.startColor
    Particles {
        set_color_only: bool,
        start_alpha: f32,
        min_alpha: f32,
        intensity: f32,
    },
    /// ColorArrayLightWithIds: the slot stores color.linear (alpha unchanged).
    ColorArray,
    Mixed(Mixed),
}

/// `_multiplyColorByAlpha`: a bool, or (1.41+) 0 no, 1 BeforeApplyingMinAlpha
fn mul_by_alpha_of(v: &Value) -> i32 {
    match v {
        Value::Bool(b) => *b as i32,
        v => i32v(v, 0),
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Instanced {
    intensity: f32,
    min_alpha: f32,
    saturate: bool,
    mul_by_alpha: i32,
    hdr: bool,
    set_color_only: bool,
    inverse_alpha: bool,
    mul_with_alpha: bool,
    pub disable_on_zero_alpha: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Material {
    alpha_intensity: f32,
    set_alpha_only: bool,
    set_color_only: bool,
    alpha_into_color: bool,
    mul_with_alpha: bool,
    mul_color: bool,
    color_multiplier: f32,
    /// The material's own color (Awake: sharedMaterial.GetColor).
    authored: Color,
}

#[derive(Clone, Debug)]
pub(crate) struct Sprite {
    mul_by_alpha: i32,
    set_color_only: bool,
    authored_alpha: f32,
    min_alpha: f32,
    intensity: f32,
    hide_if_out_of_range: bool,
    hide_min: f32,
    hide_max: f32,
}

/// MixedLightsColorSetterRuntimeLightWithIds / MaterialLightWithIds
#[derive(Clone, Debug)]
pub(crate) struct Mixed {
    pub entries: Vec<(i32, f32)>,
    mix: RuntimeMix,
    light_multiplier: f32,
    material_light_with_ids: bool,
    alpha_into_color: bool,
    set_alpha_only: bool,
    inverse_alpha: bool,
    multiply_with_alpha: bool,
    pub disable_on_zero_alpha: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RuntimeMix {
    pub intensity: f32,
    pub max_intensity: f32,
    pub multiply_color_by_alpha: bool,
    /// ColorMixAndWeightingApproach: 0 Maximum, 1 FractionAndSum.
    pub mix_type: i32,
}

impl RuntimeMix {
    pub fn parse(v: &Value) -> RuntimeMix {
        RuntimeMix {
            intensity: f32v(&v["intensity"], 1.0),
            max_intensity: f32v(&v["maxIntensity"], 1.0),
            multiply_color_by_alpha: boolv(&v["multiplyColorByAlpha"], true),
            mix_type: i32v(&v["mixType"], 0),
        }
    }

    /// RuntimeLightWithIds.ProcessNewColorData over (entry color, intensity)
    pub fn process(&self, entries: impl Iterator<Item = (Color, f32)>) -> Color {
        let mut c = CLEAR;
        for (col, ei) in entries {
            let mut a = col[3] * ei;
            if self.mix_type == 0 {
                a = a.max(0.0).sqrt();
            }
            let (mut r, mut g, mut b) = (col[0], col[1], col[2]);
            if self.multiply_color_by_alpha {
                r *= a;
                g *= a;
                b *= a;
            }
            if self.mix_type == 0 {
                c[0] = c[0].max(r);
                c[1] = c[1].max(g);
                c[2] = c[2].max(b);
                c[3] = c[3].max(a);
            } else {
                c[0] += r;
                c[1] += g;
                c[2] += b;
            }
        }
        if self.multiply_color_by_alpha {
            for x in c.iter_mut() {
                *x *= self.intensity;
            }
            let gray = grayscale(c);
            if gray > self.max_intensity {
                let k = gray / self.max_intensity;
                for x in c.iter_mut() {
                    *x /= k;
                }
            }
        } else {
            c[3] = (c[3] * self.intensity).min(self.max_intensity);
        }
        c
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Applied {
    pub color: Color,
    pub visible: bool,
}

impl Params {
    pub fn instanced(component: &Value) -> Params {
        Params::Instanced(Instanced {
            intensity: f32v(&component["intensity"], 1.0),
            min_alpha: f32v(&component["minAlpha"], 0.0),
            saturate: boolv(&component["saturateIntensity"], false),
            mul_by_alpha: mul_by_alpha_of(&component["multiplyColorByAlpha"]),
            hdr: boolv(&component["hdr"], false),
            set_color_only: boolv(&component["setColorOnly"], false),
            inverse_alpha: boolv(&component["inverseAlpha"], false),
            mul_with_alpha: boolv(&component["multiplyColorWithAlpha"], false),
            disable_on_zero_alpha: boolv(&component["disableOnZeroAlpha"], false),
        })
    }

    pub fn material(component: &Value, authored: Color) -> Params {
        Params::Material(Material {
            alpha_intensity: f32v(&component["alphaIntensity"], 1.0),
            set_alpha_only: boolv(&component["setAlphaOnly"], false),
            set_color_only: boolv(&component["setColorOnly"], false),
            alpha_into_color: boolv(&component["alphaIntoColor"], false),
            mul_with_alpha: boolv(&component["multiplyColorWithAlpha"], false),
            mul_color: boolv(&component["multiplyColor"], false),
            color_multiplier: f32v(&component["colorMultiplier"], 1.0),
            authored,
        })
    }

    pub fn sprite(component: &Value, authored_alpha: f32) -> Params {
        Params::Sprite(Sprite {
            mul_by_alpha: mul_by_alpha_of(&component["multiplyColorByAlpha"]),
            set_color_only: boolv(&component["setColorOnly"], false),
            authored_alpha,
            min_alpha: f32v(&component["minAlpha"], 0.0),
            intensity: f32v(&component["intensity"], 1.0),
            hide_if_out_of_range: boolv(&component["hideIfAlphaOutOfRange"], false),
            hide_min: f32v(&component["hideAlphaRangeMin"], 0.0),
            hide_max: f32v(&component["hideAlphaRangeMax"], 1.0),
        })
    }

    pub fn mixed(tag: &Value) -> Params {
        let entries = tag["lightIds"].as_array().map_or(Vec::new(), |a| {
            a.iter()
                .filter_map(|e| Some((light_id_of(&e["lightId"])?, f32v(&e["intensity"], 1.0))))
                .collect()
        });
        Params::Mixed(Mixed {
            entries,
            mix: RuntimeMix::parse(tag),
            light_multiplier: f32v(&tag["lightMultiplier"], 1.0),
            material_light_with_ids: tag["class"].as_str() == Some("materialLightWithIds"),
            alpha_into_color: boolv(&tag["alphaIntoColor"], false),
            set_alpha_only: boolv(&tag["setAlphaOnly"], false),
            inverse_alpha: boolv(&tag["inverseAlpha"], false),
            multiply_with_alpha: boolv(&tag["multiplyWithAlpha"], false),
            disable_on_zero_alpha: boolv(&tag["disableOnZeroAlpha"], false),
        })
    }

    /// ColorWasSet of the unit's class for the color it received
    pub fn apply(&self, c: Color, mixed_colors: &mut dyn Iterator<Item = (Color, f32)>) -> Applied {
        match self {
            Params::Tube {
                set_color_only,
                own_alpha,
            } => {
                let mut c = c;
                if *set_color_only {
                    c[3] = *own_alpha;
                }
                Applied {
                    color: c,
                    visible: true,
                }
            }
            Params::StaticTube { color } => Applied {
                color: *color,
                visible: true,
            },
            // InstancedMaterialLightWithId: a = max(_minAlpha, a) * _intensity
            Params::Instanced(p) => {
                let in_a = c[3];
                let mut a = if p.set_color_only {
                    in_a
                } else {
                    let a = in_a.max(p.min_alpha) * p.intensity;
                    if p.saturate {
                        a.clamp(0.0, 1.0)
                    } else {
                        a
                    }
                };
                let (mut r, mut g, mut b) = (c[0], c[1], c[2]);
                let k = match p.mul_by_alpha {
                    1 => in_a,
                    2 => a,
                    _ => 1.0,
                };
                r *= k;
                g *= k;
                b *= k;
                if p.hdr {
                    r *= p.intensity;
                    g *= p.intensity;
                    b *= p.intensity;
                    a *= p.intensity;
                }
                if p.inverse_alpha {
                    a = 1.0 - a;
                }
                let m = if p.mul_with_alpha { a } else { 1.0 };
                Applied {
                    color: [r * m, g * m, b * m, a],
                    visible: !p.disable_on_zero_alpha || a > 0.01,
                }
            }
            // MaterialLightWithId: _setAlphaOnly keeps the material's rgb, _alphaIntoColor writes
            Params::Material(p) => {
                let a = c[3] * p.alpha_intensity;
                let (mut r, mut g, mut b) = (c[0], c[1], c[2]);
                let mut out_a = a;
                if p.set_alpha_only {
                    r = p.authored[0];
                    g = p.authored[1];
                    b = p.authored[2];
                }
                if p.set_color_only {
                    out_a = p.authored[3];
                }
                if !p.set_alpha_only && p.alpha_into_color {
                    r = a;
                    g = a;
                    b = a;
                    if !p.set_color_only {
                        out_a = 1.0;
                    }
                }
                let mut m = 1.0;
                if p.mul_with_alpha {
                    m *= a;
                }
                if p.mul_color {
                    m *= p.color_multiplier;
                }
                Applied {
                    color: [r * m, g * m, b * m, out_a],
                    visible: true,
                }
            }
            // SpriteLightWithId: rgb *= a before (1) or after (2) the _minAlpha floor
            Params::Sprite(p) => {
                let (mut r, mut g, mut b) = (c[0], c[1], c[2]);
                let mut a = c[3];
                if p.mul_by_alpha == 1 {
                    r *= a;
                    g *= a;
                    b *= a;
                }
                a = if p.set_color_only {
                    p.authored_alpha
                } else {
                    a.max(p.min_alpha)
                };
                if p.mul_by_alpha == 2 {
                    r *= a;
                    g *= a;
                    b *= a;
                }
                let c01 = |v: f32| v.clamp(0.0, 1.0);
                let i = p.intensity;
                let visible = !p.hide_if_out_of_range || (a >= p.hide_min && a <= p.hide_max);
                Applied {
                    color: [c01(r * i), c01(g * i), c01(b * i), c01(a * i)],
                    visible,
                }
            }
            Params::FakeGlow {
                alpha_mul,
                min_alpha,
            } => {
                let mut a = c[3] * alpha_mul;
                if let Some(m) = min_alpha {
                    if a < *m {
                        a = *m;
                    }
                }
                Applied {
                    color: [c[0], c[1], c[2], a],
                    visible: true,
                }
            }
            Params::Particles {
                set_color_only,
                start_alpha,
                min_alpha,
                intensity,
            } => {
                let a = if *set_color_only {
                    *start_alpha
                } else {
                    min_alpha.max(c[3] * intensity)
                };
                Applied {
                    color: [c[0], c[1], c[2], a],
                    visible: true,
                }
            }
            Params::ColorArray => Applied {
                color: linear(c),
                visible: true,
            },
            // ProcessNewColorData * _lightMultiplier, then MaterialPropertyBlockColorSetter
            Params::Mixed(p) => {
                let mut m = p.mix.process(mixed_colors);
                for x in m.iter_mut() {
                    *x *= p.light_multiplier;
                }
                if p.material_light_with_ids {
                    if p.alpha_into_color && !p.set_alpha_only {
                        m[0] = m[3];
                        m[1] = m[3];
                        m[2] = m[3];
                    }
                } else {
                    if p.inverse_alpha {
                        m[3] = 1.0 - m[3];
                    }
                    if p.multiply_with_alpha {
                        m[0] *= m[3];
                        m[1] *= m[3];
                        m[2] *= m[3];
                    }
                }
                Applied {
                    color: m,
                    visible: !p.disable_on_zero_alpha || m[3] > 0.01,
                }
            }
        }
    }
}

/// An InstancedMaterialLightWithId driven from outside the light show
#[derive(Clone, Debug)]
pub struct InstancedLight(Instanced);

impl InstancedLight {
    pub fn parse(meta: &Value) -> InstancedLight {
        match Params::instanced(meta) {
            Params::Instanced(p) => InstancedLight(p),
            _ => unreachable!(),
        }
    }

    /// The serialized _intensity.
    pub fn intensity(&self) -> f32 {
        self.0.intensity
    }

    pub fn color(&self, c: [f32; 4], intensity: f32) -> ([f32; 4], bool) {
        let mut p = self.0.clone();
        p.intensity = intensity;
        let a = Params::Instanced(p).apply(c, &mut std::iter::empty());
        (a.color, a.visible)
    }
}

/// DirectionalLightWithIds with _setIntensityOnly: _defaultColor.ColorWithValue(color.a)
pub(crate) fn color_with_value(default: Color, value: f32) -> Color {
    let v = default[0].max(default[1]).max(default[2]);
    if v <= 0.0 {
        return [value, value, value, default[3]];
    }
    let s = value / v;
    [default[0] * s, default[1] * s, default[2] * s, default[3]]
}

/// LightmapLightWithIds.ProcessNewColorData: (lightmap, probe) colors for one bake id
pub(crate) fn lightmap_light(
    entries: &[(Color, f32, f32)],
    mix_type: i32,
    intensity: f32,
    probe_intensity: f32,
) -> (Color, Color) {
    let mut lm = CLEAR;
    let mut pr = CLEAR;
    for &(c, ei, probe_mult) in entries {
        // lightmap: rgb * (intensity * a); probe: rgb * LinearToGamma(a) * intensity
        let n3 = ei * c[3];
        let l3 = [c[0] * n3, c[1] * n3, c[2] * n3, c[3]];
        let n4 = linear_to_gamma(c[3]) * ei;
        let c4 = [
            c[0] * n4,
            c[1] * n4,
            c[2] * n4,
            c[3] * 2.0 * ei * probe_mult,
        ];
        if mix_type == 0 {
            for i in 0..3 {
                lm[i] = lm[i].max(l3[i]);
            }
            for i in 0..4 {
                pr[i] = pr[i].max(c4[i]);
            }
        } else {
            for i in 0..4 {
                lm[i] += l3[i];
                pr[i] += c4[i];
            }
        }
    }
    let lm = [
        lm[0] * intensity,
        lm[1] * intensity,
        lm[2] * intensity,
        lm[3] * intensity,
    ];
    let pr = [
        pr[0] * probe_intensity,
        pr[1] * probe_intensity,
        pr[2] * probe_intensity,
        pr[3] * probe_intensity,
    ];
    (linear(lm), linear(pr))
}

/// LightmapLightsWithIds.ProcessNewColorData: one shared grayscale normalizer, then per entry
pub(crate) fn lightmap_lights(
    entries: &[(Color, f32, f32)],
    max_total: f32,
    mut out: impl FnMut(usize, Color, Color),
) {
    let num: f32 = entries.iter().map(|&(c, _, w)| grayscale(c) * w).sum();
    let value = linear_to_gamma(if num > max_total {
        max_total / num
    } else {
        1.0
    });
    for (i, &(c, ei, _)) in entries.iter().enumerate() {
        let n2 = ei * value * c[3];
        let lm = [c[0] * n2, c[1] * n2, c[2] * n2, c[3]];
        let n3 = linear_to_gamma(c[3]) * value;
        let pr = [c[0] * n3, c[1] * n3, c[2] * n3, c[3] * 2.0 * value];
        out(i, linear(lm), linear(pr));
    }
}

/// LightManager: (color * intensity).linear of a DirectionalLight (rgb only).
pub(crate) fn dir_light_color(c: Color, intensity: f32) -> [f32; 3] {
    [
        gamma_to_linear(c[0] * intensity),
        gamma_to_linear(c[1] * intensity),
        gamma_to_linear(c[2] * intensity),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_mix_maximum() {
        let m = RuntimeMix {
            intensity: 1.0,
            max_intensity: 1.0,
            multiply_color_by_alpha: true,
            mix_type: 0,
        };
        let c = m.process([([1.0, 0.0, 0.0, 0.25], 1.0)].into_iter());
        assert_eq!(c, [0.5, 0.0, 0.0, 0.5]);
        let m = RuntimeMix {
            intensity: 4.0,
            ..m
        };
        let c = m.process([([1.0, 1.0, 1.0, 1.0], 1.0)].into_iter());
        assert!(
            (grayscale(c) - 1.0).abs() < 1e-5 && (c[3] - 1.0).abs() < 1e-5,
            "{c:?}"
        );
    }

    #[test]
    fn instanced_min_alpha_and_hdr() {
        let p = Params::Instanced(Instanced {
            intensity: 2.0,
            min_alpha: 0.4,
            saturate: false,
            mul_by_alpha: 1,
            hdr: true,
            set_color_only: false,
            inverse_alpha: false,
            mul_with_alpha: false,
            disable_on_zero_alpha: false,
        });
        let a = p.apply([1.0, 0.5, 0.0, 0.0], &mut std::iter::empty());
        assert_eq!(a.color, [0.0, 0.0, 0.0, 1.6]);
    }

    #[test]
    fn hsv_value() {
        assert_eq!(
            color_with_value([0.0, 0.5, 1.0, 1.0], 0.5),
            [0.0, 0.25, 0.5, 1.0]
        );
        assert_eq!(
            color_with_value([0.0, 0.0, 0.0, 1.0], 0.3),
            [0.3, 0.3, 0.3, 1.0]
        );
    }
}
