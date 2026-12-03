//! Materials: which ported shader draws a Unity material, with which keyword variant and render state.
//!
//! Each shader family turns a materials.json entry (shader, keywords, queue, properties) into a define set, a parameter
//! block and texture slots; the render state is the shader's ShaderLab pass state, constant or property-driven.

use crate::env::srgb_to_linear;
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU32, Ordering};

/// Diagnostics (bsr-shot `--engine-ab <bits>`): material features switched off, read when an environment loads.
pub static ENGINE_AB: AtomicU32 = AtomicU32::new(0);
/// CustomParticles DISTORTION_SIMPLE / SECONDARY_COLOR / _SECONDARY_UVS_IMPORT mask layers / _SecondaryColor off.
pub const AB_CP_SECONDARY: u32 = 1;
pub const AB_SL_COLOR_ARRAY: u32 = 2;
/// The legacy Animations not bound.
pub const AB_LEGACY_ANIM: u32 = 4;
/// CustomParticles CUSTOM_WRAPPING / MIPMAP_BIAS and the FloatFx _MainTex_ST / _CustomPadding vectors off.
pub const AB_CP_VISOR: u32 = 8;
/// SimpleLit ENABLE_RIM_DIM / _RIMLIGHT_LERP / _RIMLIGHT_ADDITIVE / _RimLightColor off.
pub const AB_SL_RIM: u32 = 16;
/// Custom/UnlitSpectrogram not drawn.
pub const AB_UNLIT_SPECTROGRAM: u32 = 32;
pub const AB_CP_DISSOLVE: u32 = 64;
pub const AB_CP_PIXELATE: u32 = 128;
pub const AB_CP_MESH_PACKING: u32 = 256;
/// SimpleLit DISSOLVE* and ENABLE_EMISSION_ANGLE_DISAPPEAR off.
pub const AB_SL_DISSOLVE: u32 = 512;
pub const AB_SL_FLIPBOOK: u32 = 1024;
/// Mirrored renderers keep the unmirrored culling.
pub const AB_MIRRORED_WINDING: u32 = 2048;

pub fn engine_ab(bit: u32) -> bool {
    ENGINE_AB.load(Ordering::Relaxed) & bit != 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Family {
    /// Placeholder for opaque materials whose shader is not ported.
    Debug,
    SimpleLit,
    CustomParticles,
    /// Custom/ParametricBoxFakeGlow.
    FakeGlow,
    Mirror,
    /// Custom/SetDepthOnly / Custom/SimpleStencil: no color writes.
    DepthOnly,
    /// A tube's body: Custom/TransparentNeonLight / Custom/OpaqueNeonLight.
    Neon,
    /// A tube's baked glow: Custom/Parametric3SliceSprite.
    Sprite3,
    /// BloomPrePassBackgroundColorsGradient and Custom/BloomSkyboxQuad.
    Sky,
    WaterLit,
    /// Custom/CloudsLitTransparent.
    Clouds,
    Rain,
    /// Custom/BloomPrePassLine.
    PrepassLine,
    Spectrogram,
    Glowing,
    /// Custom/SimpleLightning.
    Lightning,
    CloudsOpaque,
    UnlitSpectrogram,
    /// Classic/Stage (bsr-classic's pack).
    Classic,
}

const COMMON: &str = include_str!("shaders/common.wgsl");

/// Frame group (group 0) bindings, a bit per binding number.
const fn frame_set(bindings: &[u32]) -> u32 {
    let mut m = 0;
    let mut i = 0;
    while i < bindings.len() {
        m |= 1 << bindings[i];
        i += 1;
    }
    m
}

/// The frame group layouts of the environment's pipelines: each a superset of what its families read, and within the
/// WebGPU default of 16 sampled textures per stage with a material's TEXTURE_SLOTS (the whole frame group is not).
pub const FRAME_SCENE: u32 = frame_set(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 12, 13, 14, 18, 19]);
pub const FRAME_MIRROR: u32 = frame_set(&[0, 1, 2, 5, 6, 7, 8, 10, 13, 14]);
pub const FRAME_PARTICLES: u32 = frame_set(&[0, 1, 2, 6, 7, 8, 15, 16, 17]);
pub const FRAME_LINES: u32 = frame_set(&[0, 5, 9, 11, 12]);

impl Family {
    pub fn frame_bindings(self) -> u32 {
        match self {
            Family::Mirror => FRAME_MIRROR,
            Family::CustomParticles => FRAME_PARTICLES,
            Family::PrepassLine => FRAME_LINES,
            _ => FRAME_SCENE,
        }
    }

    pub fn of(shader: &str) -> Option<Family> {
        match shader {
            "Custom/SimpleLit" => Some(Family::SimpleLit),
            "Custom/CustomParticles" => Some(Family::CustomParticles),
            "Custom/ParametricBoxFakeGlow" => Some(Family::FakeGlow),
            "Custom/Mirror" => Some(Family::Mirror),
            "Custom/SetDepthOnly" | "Custom/SimpleStencil" => Some(Family::DepthOnly),
            "Custom/TransparentNeonLight" | "Custom/OpaqueNeonLight" => Some(Family::Neon),
            "Custom/Parametric3SliceSprite" => Some(Family::Sprite3),
            "Custom/Spectrogram" => Some(Family::Spectrogram),
            "Custom/WaterLit" => Some(Family::WaterLit),
            "Custom/CloudsLitTransparent" => Some(Family::Clouds),
            "Custom/Rain" => Some(Family::Rain),
            "Custom/Glowing" => Some(Family::Glowing),
            "Custom/SimpleLightning" => Some(Family::Lightning),
            "Custom/CloudsOpaque" => Some(Family::CloudsOpaque),
            "Custom/UnlitSpectrogram" if !engine_ab(AB_UNLIT_SPECTROGRAM) => Some(Family::UnlitSpectrogram),
            "Classic/Stage" => Some(Family::Classic),
            _ => None,
        }
    }

    pub fn source(self) -> String {
        let own = match self {
            Family::Debug => include_str!("shaders/debug_lit.wgsl"),
            Family::SimpleLit => include_str!("shaders/simple_lit.wgsl"),
            Family::CustomParticles => include_str!("shaders/custom_particles.wgsl"),
            Family::FakeGlow => include_str!("shaders/fake_glow.wgsl"),
            Family::Mirror => include_str!("shaders/mirror.wgsl"),
            Family::DepthOnly => include_str!("shaders/depth_only.wgsl"),
            Family::Neon => include_str!("shaders/neon.wgsl"),
            Family::Sprite3 => include_str!("shaders/sprite3.wgsl"),
            Family::Sky => include_str!("shaders/sky.wgsl"),
            Family::PrepassLine => include_str!("shaders/prepass_line.wgsl"),
            Family::Spectrogram => include_str!("shaders/spectrogram.wgsl"),
            Family::WaterLit => include_str!("shaders/water_lit.wgsl"),
            Family::Clouds => include_str!("shaders/clouds.wgsl"),
            Family::Rain => include_str!("shaders/rain.wgsl"),
            Family::Glowing => include_str!("shaders/glowing.wgsl"),
            Family::Lightning => include_str!("shaders/lightning.wgsl"),
            Family::CloudsOpaque => include_str!("shaders/clouds_opaque.wgsl"),
            Family::UnlitSpectrogram => include_str!("shaders/unlit_spectrogram.wgsl"),
            Family::Classic => include_str!("shaders/classic.wgsl"),
        };
        format!("{COMMON}\n{own}")
    }

    /// The program under `defines`, declaring only the frame bindings of its layout (a FRAME_B<n> define each).
    pub fn wgsl(self, defines: &BTreeSet<String>) -> Result<String, crate::preprocess::PreprocessError> {
        let mut d = defines.clone();
        let set = self.frame_bindings();
        d.extend((0..32).filter(|b| set & (1 << b) != 0).map(|b| format!("FRAME_B{b}")));
        crate::preprocess::preprocess(&self.source(), &d)
    }

    pub fn fragment_entry(self, defines: &BTreeSet<String>) -> &'static str {
        match self {
            Family::Sky if defines.contains("SKY_BOX") => "fs_skybox",
            Family::Sky => "fs_gradient",
            _ => "fs_main",
        }
    }

    /// False for the line and the sky, which build their vertices.
    pub fn vertex_buffer(self) -> bool {
        !matches!(self, Family::Sky | Family::PrepassLine)
    }

    /// The fragment programs ending in common.wgsl `blend_fold`.
    fn folds_blend(self) -> bool {
        matches!(self, Family::SimpleLit | Family::WaterLit | Family::Spectrogram | Family::Neon)
    }
}

/// A pipeline's blend as drawn, and the fragment program's fold define. A destination-independent blend (One Zero with
/// alpha Zero Zero / SrcAlpha Zero, Add) is drawn with blending off and its alpha folded in the shader: same values, but
/// D3D12 4x MSAA with blending on stored run-to-run varying values at overlapping fragments (NVIDIA).
pub fn gpu_blend(family: Family, state: &RenderState) -> (Option<wgpu::BlendState>, Option<&'static str>) {
    use wgpu::{BlendFactor as B, BlendOperation as O};
    let Some(b) = state.blend else { return (None, None) };
    let dst_free = b.color.dst_factor == B::Zero && b.alpha.dst_factor == B::Zero && b.color.operation == O::Add && b.alpha.operation == O::Add;
    if !dst_free || b.color.src_factor != B::One || !family.folds_blend() {
        return (Some(b), None);
    }
    match b.alpha.src_factor {
        B::Zero => (None, Some("BLEND_FOLD_A0")),
        B::SrcAlpha => (None, Some("BLEND_FOLD_A2")),
        B::One => (None, None),
        _ => (Some(b), None),
    }
}

/// UnityEngine.Rendering.BlendMode -> wgpu.
fn blend_factor(v: i64) -> Option<wgpu::BlendFactor> {
    use wgpu::BlendFactor as B;
    Some(match v {
        0 => B::Zero,
        1 => B::One,
        2 => B::Dst,
        3 => B::Src,
        4 => B::OneMinusDst,
        5 => B::SrcAlpha,
        6 => B::OneMinusSrc,
        7 => B::DstAlpha,
        8 => B::OneMinusDstAlpha,
        9 => B::SrcAlphaSaturated,
        10 => B::OneMinusSrcAlpha,
        _ => return None,
    })
}

/// UnityEngine.Rendering.BlendOp (the classic ops).
fn blend_op(v: i64) -> wgpu::BlendOperation {
    use wgpu::BlendOperation as O;
    match v {
        1 => O::Subtract,
        2 => O::ReverseSubtract,
        3 => O::Min,
        4 => O::Max,
        _ => O::Add,
    }
}

/// UnityEngine.Rendering.CompareFunction for depth: Unity flips it on reversed-Z platforms (D3D11).
fn depth_compare(v: i64) -> wgpu::CompareFunction {
    use wgpu::CompareFunction as C;
    match v {
        1 => C::Never,
        2 => C::Greater,
        3 => C::Equal,
        4 => C::GreaterEqual,
        5 => C::Less,
        6 => C::NotEqual,
        7 => C::LessEqual,
        // 0 Disabled, 8 Always
        _ => C::Always,
    }
}

/// CompareFunction for stencil (not reversed; Disabled = Always).
fn stencil_compare(v: i64) -> wgpu::CompareFunction {
    use wgpu::CompareFunction as C;
    match v {
        1 => C::Never,
        2 => C::Less,
        3 => C::Equal,
        4 => C::LessEqual,
        5 => C::Greater,
        6 => C::NotEqual,
        7 => C::GreaterEqual,
        _ => C::Always,
    }
}

/// UnityEngine.Rendering.StencilOp.
fn stencil_op(v: i64) -> wgpu::StencilOperation {
    use wgpu::StencilOperation as S;
    match v {
        1 => S::Zero,
        2 => S::Replace,
        3 => S::IncrementClamp,
        4 => S::DecrementClamp,
        5 => S::Invert,
        6 => S::IncrementWrap,
        7 => S::DecrementWrap,
        _ => S::Keep,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stencil {
    pub reference: u32,
    pub read_mask: u32,
    pub write_mask: u32,
    pub compare: wgpu::CompareFunction,
    pub pass: wgpu::StencilOperation,
    pub fail: wgpu::StencilOperation,
    pub depth_fail: wgpu::StencilOperation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RenderState {
    pub blend: Option<wgpu::BlendState>,
    pub depth_write: bool,
    pub depth_compare: wgpu::CompareFunction,
    pub cull: Option<wgpu::Face>,
    pub stencil: Option<Stencil>,
    /// ColorMask 0 (SetDepthOnly, SimpleStencil).
    pub color_write: bool,
}

/// A pass-state value: a constant of the shader or a material property.
#[derive(Clone, Copy)]
pub enum V {
    C(i64),
    P(&'static str, i64),
}

/// A shader's ShaderLab pass state; -1 alpha factors repeat the color ones.
pub struct PassState {
    pub src: V,
    pub dst: V,
    pub src_a: V,
    pub dst_a: V,
    pub op: V,
    pub zwrite: V,
    pub ztest: V,
    pub cull: V,
    pub color_write: bool,
}

pub const SIMPLE_LIT_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 0),
    src_a: V::P("_BlendSrcFactorA", -1),
    dst_a: V::P("_BlendDstFactorA", -1),
    op: V::C(0),
    zwrite: V::P("_ZWrite", 1),
    ztest: V::P("_ZTest", 4),
    cull: V::P("_Cull", 2),
    color_write: true,
};

pub const CUSTOM_PARTICLES_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 1),
    src_a: V::P("_BlendSrcFactorA", 0),
    dst_a: V::P("_BlendDstFactorA", 1),
    op: V::P("_BlendOp", 0),
    zwrite: V::P("_CustomZWrite", 0),
    ztest: V::P("_ZTest", 4),
    cull: V::P("_CullMode", 0),
    color_write: true,
};

pub const FAKE_GLOW_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 1),
    src_a: V::P("_BlendSrcFactorA", 0),
    dst_a: V::P("_BlendDstFactorA", 1),
    op: V::C(0),
    zwrite: V::C(0),
    ztest: V::C(4),
    cull: V::C(0),
    color_write: true,
};

pub const MIRROR_STATE: PassState = PassState {
    src: V::C(1),
    dst: V::C(0),
    src_a: V::C(1),
    dst_a: V::C(0),
    op: V::C(0),
    zwrite: V::C(1),
    ztest: V::C(4),
    cull: V::C(2),
    color_write: true,
};

pub const SET_DEPTH_ONLY_STATE: PassState = PassState {
    src: V::C(1),
    dst: V::C(0),
    src_a: V::C(1),
    dst_a: V::C(0),
    op: V::C(0),
    zwrite: V::P("_ZWrite", 0),
    ztest: V::C(4),
    cull: V::C(2),
    color_write: false,
};

pub const SIMPLE_STENCIL_STATE: PassState = PassState {
    src: V::C(0),
    dst: V::C(1),
    src_a: V::C(0),
    dst_a: V::C(1),
    op: V::C(0),
    zwrite: V::C(0),
    ztest: V::C(4),
    cull: V::P("_Cull", 2),
    color_write: false,
};

pub const SPECTROGRAM_STATE: PassState = PassState {
    src: V::C(1),
    dst: V::C(0),
    src_a: V::C(1),
    dst_a: V::C(0),
    op: V::C(0),
    zwrite: V::P("_ZWrite", 1),
    ztest: V::C(4),
    cull: V::C(2),
    color_write: true,
};

pub const WATER_LIT_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 0),
    src_a: V::P("_BlendSrcFactorA", 0),
    dst_a: V::P("_BlendDstFactorA", 0),
    op: V::C(0),
    zwrite: V::P("_ZWrite", 1),
    ztest: V::C(4),
    cull: V::P("_Cull", 2),
    color_write: true,
};

pub const CLOUDS_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 5),
    dst: V::P("_BlendDstFactor", 10),
    src_a: V::P("_BlendSrcFactorA", 0),
    dst_a: V::P("_BlendDstFactorA", 1),
    op: V::C(0),
    zwrite: V::P("_ZWrite", 0),
    ztest: V::C(4),
    cull: V::P("_Cull", 0),
    color_write: true,
};

pub const RAIN_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 1),
    src_a: V::P("_BlendSrcFactorA", 0),
    dst_a: V::P("_BlendDstFactorA", 1),
    op: V::P("_BlendOp", 0),
    zwrite: V::C(0),
    ztest: V::P("_ZTest", 4),
    cull: V::P("_CullMode", 0),
    color_write: true,
};

pub const TRANSPARENT_NEON_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 1),
    src_a: V::P("_BlendSrcFactorA", 1),
    dst_a: V::P("_BlendDstFactorA", 1),
    op: V::P("_BlendOp", 0),
    zwrite: V::C(0),
    ztest: V::C(4),
    cull: V::P("_CullMode", 2),
    color_write: true,
};

pub const OPAQUE_NEON_STATE: PassState = PassState {
    src: V::C(1),
    dst: V::C(0),
    src_a: V::C(1),
    dst_a: V::C(0),
    op: V::C(0),
    zwrite: V::C(1),
    ztest: V::C(4),
    cull: V::C(2),
    color_write: true,
};

pub const SPRITE3_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 1),
    src_a: V::P("_BlendSrcFactorA", 1),
    dst_a: V::P("_BlendDstFactorA", 1),
    op: V::P("_BlendOp", 0),
    zwrite: V::C(0),
    ztest: V::P("_ZTest", 4),
    cull: V::P("_CullMode", 0),
    color_write: true,
};

impl RenderState {
    /// The ShaderLab defaults.
    pub const OPAQUE: RenderState = RenderState {
        blend: None,
        depth_write: true,
        depth_compare: wgpu::CompareFunction::GreaterEqual,
        cull: Some(wgpu::Face::Back),
        stencil: None,
        color_write: true,
    };

    /// For a mirrored transform: Unity reverses the winding, so the other side is culled.
    pub fn winding_flipped(self) -> RenderState {
        let cull = match self.cull {
            Some(wgpu::Face::Back) => Some(wgpu::Face::Front),
            Some(wgpu::Face::Front) => Some(wgpu::Face::Back),
            None => None,
        };
        RenderState { cull, ..self }
    }

    /// One One, no depth: the pre-pass light lines and the AfterBlur gradient.
    pub fn additive(op: wgpu::BlendOperation) -> RenderState {
        let c = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: op };
        RenderState { blend: Some(wgpu::BlendState { color: c, alpha: c }), depth_write: false, depth_compare: wgpu::CompareFunction::Always, cull: None, stencil: None, color_write: true }
    }

    /// Absent properties take the shader's defaults.
    pub fn from_entry(entry: &Value, s: &PassState) -> RenderState {
        let p = &entry["params"];
        let val = |v: V| match v {
            V::C(c) => c,
            V::P(name, d) => p[name].as_f64().map_or(d, |x| x.round() as i64),
        };
        let mut r = RenderState::OPAQUE;
        r.color_write = s.color_write;
        let src = val(s.src);
        let dst = val(s.dst);
        let src_a = match val(s.src_a) {
            -1 => src,
            v => v,
        };
        let dst_a = match val(s.dst_a) {
            -1 => dst,
            v => v,
        };
        let op = blend_op(val(s.op));
        if let (Some(sf), Some(df), Some(saf), Some(daf)) = (blend_factor(src), blend_factor(dst), blend_factor(src_a), blend_factor(dst_a)) {
            let identity = src == 1 && dst == 0 && src_a == 1 && dst_a == 0 && op == wgpu::BlendOperation::Add;
            if !identity {
                // Min / Max ignore the factors (WebGPU requires them One)
                let minmax = matches!(op, wgpu::BlendOperation::Min | wgpu::BlendOperation::Max);
                let one = wgpu::BlendFactor::One;
                r.blend = Some(wgpu::BlendState {
                    color: wgpu::BlendComponent { src_factor: if minmax { one } else { sf }, dst_factor: if minmax { one } else { df }, operation: op },
                    alpha: wgpu::BlendComponent { src_factor: if minmax { one } else { saf }, dst_factor: if minmax { one } else { daf }, operation: op },
                });
            }
        }
        r.depth_write = val(s.zwrite) != 0;
        r.depth_compare = depth_compare(val(s.ztest));
        r.cull = match val(s.cull) {
            0 => None,
            1 => Some(wgpu::Face::Front),
            _ => Some(wgpu::Face::Back),
        };
        // the forward pass's resolved Stencil block, Unity enums
        let st = &entry["stencil"];
        if st.is_object() {
            let g = |k: &str, d: i64| st[k].as_i64().unwrap_or(d);
            r.stencil = Some(Stencil {
                reference: g("ref", 0) as u32,
                read_mask: g("readMask", 255) as u32,
                write_mask: g("writeMask", 255) as u32,
                compare: stencil_compare(g("comp", 8)),
                pass: stencil_op(g("pass", 0)),
                fail: stencil_op(g("fail", 0)),
                depth_fail: stencil_op(g("zFail", 0)),
            });
        }
        r
    }

    /// Drawn back to front in its queue.
    pub fn blended(&self) -> bool {
        self.blend.is_some()
    }
}

/// The material as the game renders it with the global MAIN_EFFECT_ENABLED keyword off (the Bloom off): the MainEffect
/// white boost types boost like their always-on siblings, SimpleLit reads _EmissionFogSuppression for
/// _MainEffectFogSuppression, CustomParticles drops _BloomMultiplier, the neon shaders compile a white boost of their own.
pub fn main_effect_off(entry: &Value) -> Value {
    let mut e = entry.clone();
    let mut swapped = false;
    if let Some(list) = e["keywords"].as_array_mut() {
        for k in list.iter_mut() {
            let to = match k.as_str() {
                Some("_WHITEBOOSTTYPE_MAINEFFECT") => "_WHITEBOOSTTYPE_ALWAYS",
                Some("_VERTEX_WHITEBOOSTTYPE_MAINEFFECT") => "_VERTEX_WHITEBOOSTTYPE_ALWAYS",
                Some("_RIM_WHITEBOOSTTYPE_MAINEFFECT") => "_RIM_WHITEBOOSTTYPE_ALWAYS",
                Some("_EMISSIONCOLORTYPE_MAINEFFECT") => "_EMISSIONCOLORTYPE_WHITEBOOST",
                _ => continue,
            };
            *k = Value::String(to.to_string());
            swapped = true;
        }
    }
    match e["shader"].as_str().unwrap_or("") {
        "Custom/SimpleLit" => {
            let v = e["params"]["_EmissionFogSuppression"].as_f64().unwrap_or(0.0);
            e["params"]["_MainEffectFogSuppression"] = Value::from(v);
        }
        "Custom/CustomParticles" if swapped => e["params"]["_BloomMultiplier"] = Value::from(1.0),
        _ => {}
    }
    e["mainEffectOff"] = Value::Bool(true);
    e
}

pub fn keywords(entry: &Value) -> BTreeSet<String> {
    entry["keywords"].as_array().map(|a| a.iter().filter_map(|k| k.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

pub fn param(entry: &Value, name: &str, default: f32) -> f32 {
    let v = &entry["params"][name];
    v.as_f64().or_else(|| v.get(0).and_then(Value::as_f64)).map_or(default, |v| v as f32)
}

/// A color/vector param; the entry's linearParams come out linear.
pub fn param4(entry: &Value, name: &str, default: [f32; 4]) -> [f32; 4] {
    let Some(a) = entry["params"][name].as_array() else { return default };
    let mut v = default;
    for (i, x) in a.iter().take(4).enumerate() {
        v[i] = x.as_f64().unwrap_or(default[i] as f64) as f32;
    }
    let linear = entry["linearParams"].as_array().is_some_and(|l| l.iter().any(|p| p.as_str() == Some(name)));
    if linear {
        for c in &mut v[..3] {
            *c = srgb_to_linear(*c);
        }
    }
    v
}

/// (scale.xy, offset.xy) of a `tex:<slot>` param.
pub fn texture_st(entry: &Value, slot: &str) -> [f32; 4] {
    let t = &entry["params"][format!("tex:{slot}")];
    let f = |v: &Value, i: usize, d: f64| v.get(i).and_then(|x| x.as_f64()).unwrap_or(d) as f32;
    [f(&t["scale"], 0, 1.0), f(&t["scale"], 1, 1.0), f(&t["offset"], 0, 0.0), f(&t["offset"], 1, 0.0)]
}

fn flag(entry: &Value, name: &str) -> f32 {
    b(param(entry, name, 0.0) != 0.0)
}

fn b(v: bool) -> f32 {
    if v {
        1.0
    } else {
        0.0
    }
}

/// The _DISSOLVE_SPACE_* keyword as 0 object / 1 world / 2 world centered.
fn dissolve_space(on: impl Fn(&str) -> bool) -> f32 {
    if on("_DISSOLVE_SPACE_WORLD_CENTERED") {
        2.0
    } else if on("_DISSOLVE_SPACE_WORLD") {
        1.0
    } else {
        0.0
    }
}

/// A family's variant, parameter block, texture slots (binding order) and state for a material.
pub struct FamilyMaterial {
    pub defines: BTreeSet<String>,
    pub params: Vec<u8>,
    pub slots: Vec<&'static str>,
    pub state: RenderState,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SimpleLitParams {
    pub color: [f32; 4],
    pub nominal_diffuse: [f32; 4],
    pub ppl_color: [f32; 4],
    pub ppl_pos: [f32; 4],
    pub diffuse_st: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub d: [f32; 4],
    pub e: [f32; 4],
    pub f: [f32; 4],
    pub g: [f32; 4],
    pub h: [f32; 4],
    pub fog: [f32; 4],
    pub fog2: [f32; 4],
    pub em_tex_color: [f32; 4],
    pub em_tex_st: [f32; 4],
    pub em_mask_st: [f32; 4],
    pub em_speed: [f32; 4],
    pub em_a: [f32; 4],
    pub em_b: [f32; 4],
    pub em_color: [f32; 4],
    pub em_v: [f32; 4],
    pub em_sec_st: [f32; 4],
    pub em_sec_speed: [f32; 4],
    pub color_fog: [f32; 4],
    pub dirt_st: [f32; 4],
    pub dist_st: [f32; 4],
    pub dist: [f32; 4],
    pub disp: [f32; 4],
    pub disp2: [f32; 4],
    pub sph: [f32; 4],
    pub mpm_st: [f32; 4],
    pub dd_st: [f32; 4],
    pub sec_uv: [f32; 4],
    pub par_st: [f32; 4],
    pub par_a: [f32; 4],
    pub par_b: [f32; 4],
    pub par_color: [f32; 4],
    pub irid: [f32; 4],
    pub lk_a: [f32; 4],
    pub lk_b: [f32; 4],
    pub lk_scale_map: [f32; 4],
    pub lk_rot_map: [f32; 4],
    pub lk_radial_map: [f32; 4],
    pub lk_x_map: [f32; 4],
    pub lk_y_map: [f32; 4],
    pub lk_z_map: [f32; 4],
    pub lk_emis_map: [f32; 4],
    pub sdf_a: [f32; 4],
    pub sdf_off: [f32; 4],
    pub sdf_pan: [f32; 4],
    pub atl6: [f32; 4],
    pub atl6b: [f32; 4],
    pub atl7: [f32; 4],
    pub atl7b: [f32; 4],
    pub grad: [f32; 4],
    pub grad_st: [f32; 4],
    pub vd: [f32; 4],
    pub vd_st: [f32; 4],
    pub vd_speed: [f32; 4],
    pub vd3_off: [f32; 4],
    pub vd3_pan: [f32; 4],
    pub rim: [f32; 4],
    pub rim2: [f32; 4],
    pub rim_light: [f32; 4],
    pub rim_light2: [f32; 4],
    pub dissolve: [f32; 4],
    pub dissolve2: [f32; 4],
    pub dissolve_color: [f32; 4],
    pub dissolve3: [f32; 4],
    pub em_angle: [f32; 4],
    pub flipbook: [f32; 4],
    pub flipbook2: [f32; 4],
}

/// A Texture3D the exporter flattened into a 2D atlas (z slices in tiles of (width + 2) x (height + 2), a one-texel
/// repeat border each): ((width, height, depth, tilesX), (atlas w, atlas h)).
fn atlas3d(entry: &Value, slot: &str) -> ([f32; 4], [f32; 4]) {
    let t = &entry["params"][format!("tex:{slot}")]["tex3d"];
    let f = |k: &str| t[k].as_f64().unwrap_or(1.0) as f32;
    ([f("width"), f("height"), f("depth"), f("tilesX")], [f("tilesX") * (f("width") + 2.0), f("tilesY") * (f("height") + 2.0), 0.0, 0.0])
}

pub fn simple_lit(entry: &Value, has_texture: impl Fn(&str) -> bool) -> FamilyMaterial {
    let kw = keywords(entry);
    let mut defines = BTreeSet::new();
    let on = |k: &str| kw.contains(k);
    let mut def = |d: &str| {
        defines.insert(d.to_string());
    };
    if on("BOTH_SIDES_DIFFUSE") {
        def("SL_BOTH_SIDES");
    }
    if on("_ACES_APPROACH_BEFORE_EMISSIVE") {
        def("SL_ACES_BEFORE_EMISSIVE");
    }
    if on("_VERTEXMODE_COLOR") {
        def("SL_VERTEX_COLOR");
    }
    if on("PRECISE_NORMAL") {
        def("SL_PRECISE_NORMAL");
    }
    if on("DIFFUSE_TEXTURE") && has_texture("_DiffuseTexture") {
        def("SL_DIFFUSE_TEX");
    }
    if on("GROUND_FADE") {
        def("SL_GROUND_FADE");
    }
    if on("REFLECTION_PROBE") {
        def("SL_REFLECTION_PROBE");
        if on("REFLECTION_PROBE_BOX_PROJECTION") {
            def("SL_PROBE_BOX");
        }
        if on("REFLECTION_PROBE_BOX_PROJECTION_OFFSET") {
            def("SL_PROBE_BOX_OFFSET");
        }
        if on("REFLECTION_STATIC") {
            def("SL_PROBE_STATIC");
        }
        if on("_PROBE_CALCULATION_PRECISE") {
            def("SL_PROBE_PRECISE");
        }
        if on("SPECULAR_ANTIFLICKER") {
            def("SL_ANTIFLICKER");
        }
    }
    // the packed map: smoothness, B occlusion, G emission; not gated on the emission chain
    let mpm = on("METAL_SMOOTHNESS_TEXTURE") && has_texture("_MetalSmoothnessTex");
    if mpm {
        def("SL_MPM");
        if on("OCCLUSION") && on("_OCCLUSION_SOURCE_MPM_B") {
            def("SL_MPM_OCCLUSION");
        }
        if on("_SMOOTHNESS_TEXTURE_MPM_A") {
            def("SL_MPM_SMOOTH_A");
        } else if on("_SMOOTHNESS_TEXTURE_MPM_G_ROUGHNESS") {
            def("SL_MPM_SMOOTH_G");
        }
    }
    let mpm_emission = mpm && on("_EMISSION_TEXTURE_SOURCE_MPM_G");
    // the emission value is the global SDF point field (+ the _SDFNoiseTex atlas, in slot 6 where no packed map is)
    let sdf_emission = on("_EMISSION_TEXTURE_SOURCE_SDF") && !mpm;
    let emission = on("_EMISSIONTEXTURE_SIMPLE") && (has_texture("_EmissionTex") || mpm_emission || sdf_emission);
    if emission {
        def("SL_EMISSION");
        if mpm_emission {
            def("SL_MPM_EMISSION");
        } else if sdf_emission {
            def("SL_EMISSION_SDF");
        }
        if on("_MASKBLEND_ADD") {
            def("SL_EMISSION_MASK_ADD");
        }
        if on("SECONDARY_UVS_EMISSION") {
            def("SL_EMISSION_SEC_UV");
        }
        // the masks at the mesh's TEXCOORD1
        if on("_SECONDARY_UVS_IMPORT") {
            if on("SECONDARY_UVS_EMISSION_MASK") && on("EMISSION_MASK") && has_texture("_EmissionMask") {
                def("SL_EM_MASK_UV2");
            }
            if on("SECONDARY_UVS_EMISSION_MASK2") && on("SECONDARY_EMISSION_MASK") && has_texture("_SecondaryEmissionMask") {
                def("SL_SEC_EM_MASK_UV2");
            }
        }
        if on("_EMISSIONCOLORTYPE_WHITEBOOST") {
            def("SL_EMISSION_WB");
        }
        if on("SECONDARY_EMISSION_MASK") && has_texture("_SecondaryEmissionMask") {
            def("SL_SEC_EMISSION_MASK");
        }
    }
    let vertex_emission = on("_VERTEXMODE_EMISSION") || on("_VERTEXMODE_EMISSIVE_MULT_ADD");
    if vertex_emission {
        def("SL_VERTEX_EMISSION");
        if on("_VERTEXMODE_EMISSIVE_MULT_ADD") {
            def("SL_VE_MULT_ADD");
        }
    }
    if on("COLOR_BY_FOG") {
        def("SL_COLOR_BY_FOG");
    }
    if on("MESH_PACKING") {
        def("SL_MESH_PACKING");
    }
    // the emission tint is the renderer's _ColorsArray[round(uv2.x·10 + uv2.y + _ColorsArrayOffset)]
    if emission && on("COLOR_ARRAY") && !engine_ab(AB_SL_COLOR_ARRAY) {
        def("SL_COLOR_ARRAY");
    }
    // the other distortion targets are not ported
    if emission && on("DISTORTION_SIMPLE") && on("_DISTORTION_TARGET_EMISSIONTEX") && has_texture("_DistortionTex") {
        def("SL_DISTORTION");
    }
    // the displacement mask takes slot 7 where no detail map is
    if on("_VERTEXMODE_DISPLACEMENT") {
        def("SL_DISPLACEMENT");
        if on("VERTEXDISPLACEMENT_MASK") && !(on("OCCLUSION_DETAIL") && has_texture("_DirtDetailTex")) {
            if on("_VERTEXDISPLACEMENT_MASK_SOURCE_3D_TEXTURE") {
                if has_texture("_VertexDisplacement3DTexture") {
                    def("SL_VDISP_MASK_3D");
                }
            } else if has_texture("_VertexDisplacementMask") {
                def("SL_VDISP_MASK");
            }
        }
        if on("DISPLACEMENT_SPATIAL") {
            def("SL_DISPLACEMENT_SPATIAL");
            if on("DISPLACEMENT_BIDIRECTIONAL") {
                def("SL_DISPLACEMENT_BIDIR");
            }
        }
        if on("_SPECTROGRAM_FLAT") {
            def("SL_SPECTRO_FLAT");
        }
    }
    if on("USE_SPHERICAL_NORMAL_OFFSET") {
        def("SL_SPH_NORMAL");
    }
    if on("HEIGHT_FOG_DEPTH_SOFTEN") {
        def("SL_FOG_SOFTEN");
    }
    if on("TEXTURE3D_LOOKUP") {
        def("SL_TEX3D_LOOKUP");
        if on("TEXTURE3D_EMISSION") && emission {
            def("SL_TEX3D_EMISSION");
        }
    }
    if on("LIGHTMAP") {
        def("SL_LIGHTMAP");
    }
    if on("OCCLUSION") && !on("_OCCLUSION_SOURCE_MPM_B") && has_texture("_DirtTex") {
        def("SL_DIRT_OCCLUSION");
        if on("SPECULAR") {
            def("SL_DIRT_OCC_SPEC");
        }
        if on("SECONDARY_UVS_OCCLUSION") && on("_SECONDARY_UVS_IMPORT") {
            def("SL_DIRT_OCC_SEC_UV");
        }
    }
    if on("OCCLUSION_DETAIL") && has_texture("_DirtDetailTex") {
        def("SL_OCCL_DETAIL");
        if on("SECONDARY_UVS_OCCLUSION_DETAIL") {
            def("SL_OCCL_DETAIL_SEC_UV");
        }
    }
    // _PARALLAX_FLEXIBLE_REFLECTED alone compiles the feature out
    let parallax = on("_PARALLAX_FLEXIBLE") && has_texture("_ParallaxMap");
    if parallax {
        defines.insert("SL_PARALLAX".to_string());
        for (k, d) in [("_PARALLAX_FLEXIBLE_REFLECTED", "SL_PARALLAX_REFL"), ("_PARALLAX_MASKING_VERTEX_COLOR", "SL_PARALLAX_MASK_VCOL"), ("PARALLAX_IRIDESCENCE", "SL_PARALLAX_IRID")] {
            if on(k) {
                defines.insert(d.to_string());
            }
        }
    }
    // the gradient LUT takes slot 8 where no parallax map is
    let gradient = emission && !parallax && on("_EMISSIONCOLORTYPE_GRADIENT") && has_texture("_EmissionGradientTex");
    if gradient {
        defines.insert("SL_EMISSION_GRADIENT".to_string());
    }
    if on("OCCLUSION_BEFORE_EMISSION") && (defines.contains("SL_DIRT_OCCLUSION") || defines.contains("SL_OCCL_DETAIL")) {
        defines.insert("SL_OCCL_BEFORE_EMISSION".to_string());
    }
    let im = param4(entry, "_InputUvMultiplier", [1.0, 1.0, 0.0, 0.0]);
    let add_uv = if on("_SECONDARY_UVS_ADDITIVE_OFFSET") { param4(entry, "_AdditiveUVOffset", [0.0; 4]) } else { [0.0; 4] };
    let pp = param4(entry, "_PrivatePointLightPosition", [0.0; 4]);
    let box_size = param4(entry, "_ReflectionProbeBoxProjectionSizeOffset", [0.0; 4]);
    let box_pos = param4(entry, "_ReflectionProbeBoxProjectionPositionOffset", [0.0; 4]);
    let speed = param4(entry, "_EmissionTexSpeed", [0.0; 4]);
    let mspeed = param4(entry, "_EmissionMaskSpeed", [0.0; 4]);
    let sspeed = param4(entry, "_SecondaryEmissionMaskSpeed", [0.0; 4]);
    let dist_axes = param4(entry, "_DistortionAxes", [1.0, 1.0, 0.0, 0.0]);
    let dist_pan = param4(entry, "_DistortionPanning", [0.0; 4]);
    let disp_axes = param4(entry, "_DisplacementAxisMultiplier", [1.0; 4]);
    let sph_center = param4(entry, "_SphericalNormalOffsetCenter", [0.0; 4]);
    let fog_sup = entry["params"]["_MainEffectFogSuppression"].as_f64().or_else(|| entry["params"]["_EmissionFogSuppression"].as_f64()).unwrap_or(0.0) as f32;
    // the pan clock runs without _CUSTOM_TIME_FREEZE
    let live_clock = b((emission || vertex_emission || parallax) && !on("_CUSTOM_TIME_FREEZE"));
    let par_speed = param4(entry, "_ParallaxTexSpeed", [0.0; 4]);
    let (atl6, atl6b) = atlas3d(entry, "_SDFNoiseTex");
    let (atl7, atl7b) = atlas3d(entry, "_VertexDisplacement3DTexture");
    let sdf_off = param4(entry, "_SDFNoiseOffset", [0.0; 4]);
    let sdf_pan = param4(entry, "_SDFNoisePanning", [0.0; 4]);
    let vd_speed = param4(entry, "_VertexDisplacementMaskSpeed", [0.0; 4]);
    let slot6 = if defines.contains("SL_EMISSION_SDF") { "_SDFNoiseTex" } else { "_MetalSmoothnessTex" };
    let slot7 = if defines.contains("SL_VDISP_MASK_3D") {
        "_VertexDisplacement3DTexture"
    } else if defines.contains("SL_VDISP_MASK") {
        "_VertexDisplacementMask"
    } else {
        "_DirtDetailTex"
    };
    let slot8 = if defines.contains("SL_EMISSION_GRADIENT") { "_EmissionGradientTex" } else { "_ParallaxMap" };
    let irid_axes = param4(entry, "_IridescenceAxesMultiplier", [1.0, 2.0, 3.0, 0.0]);
    let p = SimpleLitParams {
        color: param4(entry, "_Color", [1.0; 4]),
        nominal_diffuse: param4(entry, "_NominalDiffuseLevel", [0.0; 4]),
        ppl_color: param4(entry, "_PrivatePointLightColor", [0.0; 4]),
        ppl_pos: [pp[0], pp[1], pp[2], flag(entry, "_PointLightPositionLocal")],
        diffuse_st: texture_st(entry, "_DiffuseTexture"),
        a: [param(entry, "_Metallic", 0.0), param(entry, "_Smoothness", 0.0), param(entry, "_SpecularIntensity", 1.0), param(entry, "_AmbientMinimalValue", 0.0)],
        b: [param(entry, "_AmbientMultiplier", 1.0), flag(entry, "_EnableDiffuse"), flag(entry, "_EnableSpecular"), flag(entry, "_EnableLightFalloff")],
        c: [flag(entry, "_PrivatePointLight"), param(entry, "_PrivatePointLightIntensity", 1.0), im[0], im[1]],
        d: [param(entry, "_BothSidesDiffuseMultiplier", 1.0), param(entry, "_GroundFadeScale", 1.0), param(entry, "_GroundFadeOffset", 1.0), param(entry, "_FogSoftenOffset", 0.0)],
        e: [param(entry, "_ReflectionProbeIntensity", 1.0), param(entry, "_ReflectionProbeGrayscale", 0.0), param(entry, "_ColoredMetalMultiplier", 0.0), param(entry, "_WhiteOffset", 0.0)],
        f: [box_size[0], box_size[1], box_size[2], param(entry, "_AntiflickerStrength", 0.0)],
        g: [box_pos[0], box_pos[1], box_pos[2], param(entry, "_AntiflickerDistanceScale", 0.0)],
        h: [param(entry, "_AntiflickerDistanceOffset", 0.0), param(entry, "_OcclusionIntensity", 1.0), param(entry, "_OcclusionDetailIntensity", 0.0), param(entry, "_FogSoften", 1.0)],
        fog: [param(entry, "_FogScale", 1.0), param(entry, "_FogStartOffset", 0.0), flag(entry, "_EnableHeightFog"), b(on("FOG"))],
        fog2: [param(entry, "_FogHeightScale", 1.0), param(entry, "_FogHeightOffset", 0.0), b(on("NOISE_DITHERING") || param(entry, "_EnableNoiseDithering", 0.0) != 0.0), live_clock],
        em_tex_color: param4(entry, "_EmissionTexColor", [1.0; 4]),
        em_tex_st: texture_st(entry, "_EmissionTex"),
        em_mask_st: texture_st(entry, "_EmissionMask"),
        em_speed: [speed[0], speed[1], mspeed[0], mspeed[1]],
        em_a: [param(entry, "_EmissionBrightness", 1.0), param(entry, "_EmissionMaskIntensity", 1.0), param(entry, "_EmissionTexBloomIntensity", 1.0), param(entry, "_EmissionTexWhiteboostMultiplier", 1.0)],
        em_b: [fog_sup, param(entry, "_TimeOffset", 0.0), b(on("EMISSION_MASK") && has_texture("_EmissionMask")), param(entry, "_SecondaryEmissionMaskIntensity", 1.0)],
        em_color: param4(entry, "_EmissionColor", [1.0; 4]),
        em_v: [param(entry, "_EmissionThreshold", 0.0), param(entry, "_EmissionStrength", 1.0), param(entry, "_EmissionBloomIntensity", 1.0), b(on("_VERTEX_WHITEBOOSTTYPE_ALWAYS"))],
        em_sec_st: texture_st(entry, "_SecondaryEmissionMask"),
        em_sec_speed: [sspeed[0], sspeed[1], 0.0, 0.0],
        color_fog: [
            param(entry, "_ColorFogMultiplier", 1.0),
            if on("FOG_COLOR_HIGHLIGHT") { param(entry, "_ColorFogHighlightMultiplier", 0.0) } else { 0.0 },
            param(entry, "_ColorFogInfluence", 1.0),
            param(entry, "_ColorFogMax", 1.0),
        ],
        dirt_st: texture_st(entry, "_DirtTex"),
        dist_st: texture_st(entry, "_DistortionTex"),
        dist: [dist_axes[0], dist_axes[1], dist_pan[0], dist_pan[1]],
        disp: [disp_axes[0], disp_axes[1], disp_axes[2], param(entry, "_DisplacementStrength", 0.0)],
        disp2: [param(entry, "_DistortionStrength", 0.0), param(entry, "_SpectrogramData", 0.0), param(entry, "_SphericalNormalOffsetIntensity", 0.0), 0.0],
        sph: [sph_center[0], sph_center[1], sph_center[2], 0.0],
        mpm_st: texture_st(entry, "_MetalSmoothnessTex"),
        dd_st: texture_st(entry, "_DirtDetailTex"),
        sec_uv: [add_uv[0], add_uv[1], 0.0, 0.0],
        par_st: texture_st(entry, "_ParallaxMap"),
        par_a: [par_speed[0], par_speed[1], param(entry, "_Layers", 3.0).min(8.0), param(entry, "_StartOffset", 0.0)],
        par_b: [param(entry, "_OffsetStep", 0.0), param(entry, "_ParallaxIntensity", 1.0), param(entry, "_ParallaxIntensity_Step", 0.0), param(entry, "_IridescenceTiling", 0.25)],
        par_color: param4(entry, "_ParallaxColor", [1.0; 4]),
        irid: [irid_axes[0], irid_axes[1], irid_axes[2], param(entry, "_IridescenceColorInfluence", 0.0)],
        lk_a: [param(entry, "_LookupMaxScale", 1.0), param(entry, "_LookupRotationMultiplier", 0.0), param(entry, "_LookupRadialDisplacementScale", 1.0), param(entry, "_LookupXYZDisplacementScale", 0.0)],
        lk_b: [param(entry, "_LookupEmissiveModulationStrength", 1.0), 0.0, 0.0, 0.0],
        lk_scale_map: param4(entry, "_LookupScaleMapping", [0.0; 4]),
        lk_rot_map: param4(entry, "_LookupRotationMapping", [0.0; 4]),
        lk_radial_map: param4(entry, "_LookupRadialDisplacementMapping", [0.0; 4]),
        lk_x_map: param4(entry, "_LookupXDisplacementMapping", [0.0; 4]),
        lk_y_map: param4(entry, "_LookupYDisplacementMapping", [0.0; 4]),
        lk_z_map: param4(entry, "_LookupZDisplacementMapping", [0.0; 4]),
        lk_emis_map: param4(entry, "_LookupEmissiveMapping", [0.0; 4]),
        sdf_a: [param(entry, "_SDFPointIntensity", 1.0), param(entry, "_SDFNegativeIntensity", 0.5), param(entry, "_SDFNoiseIntensity", 0.0), param(entry, "_SDFNoiseScale", 0.0)],
        sdf_off: [sdf_off[0], sdf_off[1], sdf_off[2], 0.0],
        sdf_pan: [sdf_pan[0], sdf_pan[1], sdf_pan[2], 0.0],
        atl6,
        atl6b,
        atl7,
        atl7b,
        grad: [param(entry, "_EmissionGradientPanningSpeed", 0.0), param(entry, "_EmissionGradientPosition", 0.0), param(entry, "_EmissionGradientIntensity", 1.0), 0.0],
        grad_st: texture_st(entry, "_EmissionGradientTex"),
        vd: [param(entry, "_VertexDisplacementMaskMultiplier", 1.0), param(entry, "_VertexDisplacementMaskOffset", 0.0), param(entry, "_VertexDisplacement3DTexScale", 1.0), 0.0],
        vd_st: texture_st(entry, "_VertexDisplacementMask"),
        vd_speed: [vd_speed[0], vd_speed[1], 0.0, 0.0],
        vd3_off: param4(entry, "_VertexDisplacement3DTexOffset", [0.0; 4]),
        vd3_pan: param4(entry, "_VertexDisplacement3DTexPanning", [0.0; 4]),
        rim: [param(entry, "_RimOffset", 0.0), param(entry, "_RimScale", 1.0), param(entry, "_RimCameraDistanceOffset", 0.0), param(entry, "_RimCameraDistanceScale", 0.0)],
        rim2: [param(entry, "_RimDarkening", 0.0), param(entry, "_RimSmoothness", 0.0), 0.0, 0.0],
        rim_light: param4(entry, "_RimLightColor", [1.0; 4]),
        rim_light2: [param(entry, "_RimLightIntensity", 1.0), param(entry, "_RimLightEdgeStart", 0.0), param(entry, "_RimLightBloomIntensity", 0.0), 0.0],
        dissolve: {
            let a = param4(entry, "_DissolveAxisVector", [0.0, 1.0, 0.0, 0.0]);
            [a[0], a[1], a[2], param(entry, "_DissolveOffset", 0.0)]
        },
        dissolve2: [param(entry, "_DissolveStartValue", 0.0), param(entry, "_DissolveEndValue", 0.0), param(entry, "_DissolveProgress", 0.0), param(entry, "_InvertDissolve", 0.0)],
        dissolve_color: {
            let c = param4(entry, "_DissolveColor", [1.0; 4]);
            [c[0], c[1], c[2], if on("DISSOLVE_COLOR") { c[3] } else { 0.0 }]
        },
        dissolve3: [param(entry, "_DissolveColorIntensity", 1.0), param(entry, "_CutColorFalloff", 1.0), param(entry, "_CutColorBacksideFalloff", 1.0), dissolve_space(on)],
        em_angle: [param(entry, "_ThresholdAngle", 1.0), 0.0, 0.0, 0.0],
        flipbook: [param(entry, "_FlipbookColumns", 1.0).max(1.0), param(entry, "_FlipbookRows", 1.0).max(1.0), param(entry, "_FlipbookNonloopableFrames", 0.0), param(entry, "_FlipbookSpeed", 1.0)],
        flipbook2: [param(entry, "_StartTime", 0.0), 0.0, 0.0, 0.0],
    };
    // a tile sheet of four sub-frames per tile on the song clock (FLIPBOOK_BLENDING_OFF: one channel)
    if on("_EMISSIONTEXTURE_FLIPBOOK") && has_texture("_EmissionTex") && !engine_ab(AB_SL_FLIPBOOK) {
        defines.insert("SL_EMISSION_FLIPBOOK".to_string());
        if !on("FLIPBOOK_BLENDING_OFF") {
            defines.insert("SL_EMISSION_FLIPBOOK_BLEND".to_string());
        }
    }
    if !engine_ab(AB_SL_DISSOLVE) {
        if on("DISSOLVE") {
            defines.insert("SL_DISSOLVE".to_string());
            if on("DISSOLVE_PROGRESS") {
                defines.insert("SL_DISSOLVE_PROGRESS".to_string());
            }
        }
        if on("ENABLE_EMISSION_ANGLE_DISAPPEAR") && defines.contains("SL_EMISSION") {
            defines.insert("SL_EMISSION_ANGLE".to_string());
        }
    }
    if !engine_ab(AB_SL_RIM) {
        if on("ENABLE_RIM_DIM") && defines.contains("SL_REFLECTION_PROBE") {
            defines.insert("SL_RIM_DIM".to_string());
            if on("INVERT_RIM_DIM") {
                defines.insert("SL_RIM_DIM_INVERT".to_string());
            }
        }
        if on("_RIMLIGHT_ADDITIVE") {
            defines.insert("SL_RIMLIGHT_ADDITIVE".to_string());
        } else if on("_RIMLIGHT_LERP") {
            defines.insert("SL_RIMLIGHT_LERP".to_string());
        }
    }
    FamilyMaterial {
        defines,
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec!["_DiffuseTexture", "_EmissionTex", "_EmissionMask", "_SecondaryEmissionMask", "_DirtTex", "_DistortionTex", slot6, slot7, slot8],
        state: RenderState::from_entry(entry, &SIMPLE_LIT_STATE),
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CustomParticlesParams {
    pub color: [f32; 4],
    pub main_st: [f32; 4],
    pub mask_st: [f32; 4],
    pub mask2_st: [f32; 4],
    pub pan: [f32; 4],
    pub pan2: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub d: [f32; 4],
    pub e: [f32; 4],
    pub f: [f32; 4],
    pub mask: [f32; 4],
    pub mask2: [f32; 4],
    pub grad: [f32; 4],
    pub view_align: [f32; 4],
    pub spec: [f32; 4],
    pub disp_st: [f32; 4],
    pub disp: [f32; 4],
    pub disp_axes: [f32; 4],
    pub flipbook: [f32; 4],
    pub flipbook2: [f32; 4],
    pub dist_st: [f32; 4],
    pub dist: [f32; 4],
    pub dist_axes: [f32; 4],
    pub sec_st: [f32; 4],
    pub sec_color: [f32; 4],
    pub sec_pan: [f32; 4],
    pub custom: [f32; 4],
    pub dissolve: [f32; 4],
    pub dissolve2: [f32; 4],
    /// z: the material's _MeshPackingId (read by a renderer without a MaterialPropertyValuesSetter).
    pub pixelate: [f32; 4],
}

/// `main_texture`: the material binds a _MainTex texture.
pub fn custom_particles(entry: &Value, has_texture: impl Fn(&str) -> bool, main_texture: bool) -> FamilyMaterial {
    let kw = keywords(entry);
    let on = |k: &str| kw.contains(k);
    let pan = param4(entry, "_UvPanning", [0.0; 4]);
    let mpan = param4(entry, "_MaskPanning", [0.0; 4]);
    let m2pan = param4(entry, "_Mask2Panning", [0.0; 4]);
    let dpan = param4(entry, "_DisplacementPanning", [0.0; 4]);
    let dist_pan = param4(entry, "_DistortionPanning", [0.0; 4]);
    let dist_axes = param4(entry, "_DistortionAxes", [1.0; 4]);
    let sec_pan = param4(entry, "_SecondaryColorPanning", [0.0; 4]);
    let custom_pad = param4(entry, "_CustomPadding", [0.0; 4]);
    let dissolve_axis = param4(entry, "_DissolveAxisVector", [0.0, 1.0, 0.0, 0.0]);
    let pixel_res = param4(entry, "_PixelateResolution", [64.0, 64.0, 0.0, 0.0]);
    let wants_tex = param(entry, "_UseMainTex", 1.0) > 0.5;
    // _UseMainTex with no serialized texture: assigned at runtime (burn marks, video); empty until then
    let alpha_mul = if wants_tex && !main_texture { 0.0 } else { param(entry, "_AlphaMultiplier", 1.0) };
    let fog_kw = kw.iter().any(|k| k.starts_with("_FOGTYPE_"));
    let wb_always = on("_WHITEBOOSTTYPE_ALWAYS");
    let wb_kw = on("_WHITEBOOSTTYPE_MAINEFFECT") || wb_always;
    let p = CustomParticlesParams {
        color: param4(entry, "_Color", [1.0; 4]),
        main_st: texture_st(entry, "_MainTex"),
        mask_st: texture_st(entry, "_MaskTex"),
        mask2_st: texture_st(entry, "_Mask2Tex"),
        pan: [pan[0], pan[1], mpan[0], mpan[1]],
        pan2: [m2pan[0], m2pan[1], param(entry, "_TimeOffset", 0.0), param(entry, "_Custom_Time", 0.0)],
        a: [param(entry, "_Intensity", 1.0), alpha_mul, b(param(entry, "_SquareAlpha", 1.0) > 0.5), b(wants_tex && main_texture)],
        b: [b(param(entry, "_EnableTextureColor", 0.0) > 0.5), param(entry, "_AlphaChannel", 0.0), b(param(entry, "_EnableVertexColor", 0.0) > 0.5), param(entry, "_VertexChannels", 0.0)],
        c: [b(on("VERTEX_SQUARE_ALPHA")), b(param(entry, "_RedIsVertexAlpha", 0.0) > 0.5), param(entry, "_Billboard", 0.0), param(entry, "_BillboardScale", 1.0)],
        d: [if fog_kw { param(entry, "_FogType", 0.0) } else { 0.0 }, param(entry, "_FogScale", 1.0), param(entry, "_FogStartOffset", 0.0), flag(entry, "_EnableHeightFog")],
        e: [param(entry, "_FogHeightScale", 1.0), param(entry, "_FogHeightOffset", 0.0), b(wb_always), param(entry, "_QuestWhiteboostMultiplier", 1.0)],
        f: [
            if on("REMAP_WHITEBOOST_START") { param(entry, "_WhiteboostRemapStart", 0.0) } else { 0.0 },
            if wb_kw { param(entry, "_BloomMultiplier", 1.0) } else { 1.0 },
            b(on("NOISE_DITHERING")),
            if on("_CUTOUTTYPE_ALPHA_CLIP") { param(entry, "_CutoutThreshold", param(entry, "_Cutout", 0.5)) } else { -1.0 },
        ],
        mask: [b(param(entry, "_EnableMask", 0.0) > 0.5 && has_texture("_MaskTex")), b(param(entry, "_MaskRedIsAlpha", 0.0) > 0.5), param(entry, "_MaskBlend", 0.0), param(entry, "_MaskStrength", 1.0)],
        mask2: [b(param(entry, "_EnableMask2", 0.0) > 0.5 && has_texture("_Mask2Tex")), b(param(entry, "_Mask2RedIsAlpha", 0.0) > 0.5), param(entry, "_Mask2Blend", 0.0), param(entry, "_Mask2Strength", 1.0)],
        grad: [b(param(entry, "_UseColor_Gradient", 0.0) > 0.5 && has_texture("_ColorGradient")), param(entry, "_GradientPosition", 0.5), param(entry, "_GradientPanningSpeed", 0.0), b(param(entry, "_GradientUseAlpha", 0.0) > 0.5)],
        view_align: [flag(entry, "_EnableViewAlignDisappear"), param(entry, "_ViewAlignFactor", 1.5), param(entry, "_ViewAlignOffset", 0.0), flag(entry, "_SquareAngleForViewAlignDisappear")],
        spec: [param(entry, "_SpectrogramBaseValue", 0.2), param(entry, "_SpectrogramRange", 0.2), 0.0, 0.0],
        disp_st: texture_st(entry, "_DisplacementTex"),
        disp: [dpan[0], dpan[1], param(entry, "_DisplacementPanningSpeed", 1.0), param(entry, "_DisplacementStrength", 0.1)],
        disp_axes: param4(entry, "_DisplacementAxes", [1.0, 1.0, 1.0, 0.0]),
        flipbook: [param(entry, "_FlipbookColumns", 1.0).max(1.0), param(entry, "_FlipbookRows", 1.0).max(1.0), param(entry, "_FlipbookNonloopableFrames", 0.0), param(entry, "_FlipbookSpeed", 1.0)],
        flipbook2: [param(entry, "_StartTime", 0.0), 0.0, 0.0, 0.0],
        dist_st: texture_st(entry, "_DistortionTex"),
        dist: [dist_pan[0], dist_pan[1], param(entry, "_DistortionStrength", 0.0), 0.0],
        dist_axes: [dist_axes[0], dist_axes[1], 0.0, 0.0],
        sec_st: texture_st(entry, "_SecondaryColorTex"),
        sec_color: param4(entry, "_SecondaryColor", [1.0; 4]),
        sec_pan: [sec_pan[0], sec_pan[1], 0.0, 0.0],
        custom: [custom_pad[0], custom_pad[1], if on("MIPMAP_BIAS") && !engine_ab(AB_CP_VISOR) { param(entry, "_MipmapBias", 0.0) } else { 0.0 }, 0.0],
        dissolve: [dissolve_axis[0], dissolve_axis[1], dissolve_axis[2], param(entry, "_DissolveOffset", 0.0)],
        dissolve2: [param(entry, "_DissolveGradientWidth", 1.0), param(entry, "_InvertDissolve", 0.0), dissolve_space(on), 0.0],
        pixelate: [
            param(entry, "_FlipbookColumns", 1.0) * pixel_res[0],
            param(entry, "_FlipbookRows", 1.0) * pixel_res[1],
            param(entry, "_MeshPackingId", 0.0),
            0.0,
        ],
    };
    let mut defines = BTreeSet::new();
    if on("COLOR_ARRAY") {
        defines.insert("CP_COLOR_ARRAY".to_string());
    }
    if on("SPECTROGRAM_COLOR") {
        defines.insert("CP_SPECTROGRAM".to_string());
    }
    if on("VERTEX_DISPLACEMENT") && on("SPATIAL_DISPLACEMENT") && has_texture("_DisplacementTex") {
        defines.insert("CP_DISPLACEMENT".to_string());
        if on("_SPECTROGRAM_FULL") {
            defines.insert("CP_SPECTROGRAM_FULL".to_string());
        }
    }
    if on("_CURVE_VERTICES_AROUND_Z") {
        defines.insert("CP_CURVE_Z".to_string());
    }
    let secondary = !engine_ab(AB_CP_SECONDARY);
    if on("DISTORTION_SIMPLE") && has_texture("_DistortionTex") && secondary {
        defines.insert("CP_DISTORTION".to_string());
    }
    if on("SECONDARY_COLOR") && has_texture("_SecondaryColorTex") && secondary {
        defines.insert("CP_SECONDARY_COLOR".to_string());
    }
    if on("CUSTOM_WRAPPING") && !engine_ab(AB_CP_VISOR) {
        defines.insert("CP_CUSTOM_WRAP".to_string());
    }
    // the mask layers at the mesh's TEXCOORD1
    if on("_SECONDARY_UVS_IMPORT") && secondary {
        if on("SECONDARY_UVS_MASK") {
            defines.insert("CP_MASK_UV2".to_string());
        }
        if on("SECONDARY_UVS_MASK2") {
            defines.insert("CP_MASK2_UV2".to_string());
        }
    }
    if on("TEXTURE_FLIPBOOK") {
        defines.insert("CP_FLIPBOOK".to_string());
        if !on("FLIPBOOK_BLENDING_OFF") {
            defines.insert("CP_FLIPBOOK_BLEND".to_string());
        }
    }
    // DISSOLVE_PROGRESS_FROM_VERTEX_ALPHA changes nothing in the game's variants
    if on("DISSOLVE") && !engine_ab(AB_CP_DISSOLVE) {
        defines.insert("CP_DISSOLVE".to_string());
    }
    if on("PIXELATE") && !engine_ab(AB_CP_PIXELATE) {
        defines.insert("CP_PIXELATE".to_string());
    }
    if on("MESH_PACKING") && !engine_ab(AB_CP_MESH_PACKING) {
        defines.insert("CP_MESH_PACKING".to_string());
    }
    FamilyMaterial {
        defines,
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec!["_MainTex", "_MaskTex", "_Mask2Tex", "_ColorGradient", "_DisplacementTex", "_DistortionTex", "_SecondaryColorTex"],
        state: RenderState::from_entry(entry, &CUSTOM_PARTICLES_STATE),
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct FakeGlowParams {
    pub color: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
}

pub fn fake_glow(entry: &Value, main_texture: bool) -> FamilyMaterial {
    let wb = param(entry, "_EnableMainEffectWhiteBoost", 0.0) > 0.5 && param(entry, "_WhiteBoostType", 0.0).round() == 2.0;
    let p = FakeGlowParams {
        color: param4(entry, "_Color", [1.0; 4]),
        a: [param(entry, "_AngleDisappearParam", 1.0), param(entry, "_FogScale", 1.0), param(entry, "_FogStartOffset", 0.0), b(wb)],
        b: [b(main_texture), 0.0, 0.0, 0.0],
    };
    FamilyMaterial { defines: BTreeSet::new(), params: bytemuck::bytes_of(&p).to_vec(), slots: vec!["_MainTex"], state: RenderState::from_entry(entry, &FAKE_GLOW_STATE) }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MirrorParams {
    pub a: [f32; 4],
    pub normal_st: [f32; 4],
    pub scroll: [f32; 4],
    pub b: [f32; 4],
    pub dirt_st: [f32; 4],
    pub fog: [f32; 4],
    pub tint: [f32; 4],
}

pub fn mirror(entry: &Value, has_texture: impl Fn(&str) -> bool) -> FamilyMaterial {
    let kw = keywords(entry);
    let scroll = param4(entry, "_TextureScrolling", [0.0; 4]);
    let dscroll = param4(entry, "_DetailNormalTexScrolling", [0.0; 4]);
    let normal = has_texture("_NormalTex");
    let mut defines = BTreeSet::new();
    if kw.contains("LIGHTMAP") {
        defines.insert("MIRROR_LIGHTMAP".to_string());
    }
    let p = MirrorParams {
        a: [param(entry, "_ReflectionIntensity", 0.5), param(entry, "_BumpIntensity", 0.1), b(normal), b(normal && kw.contains("DETAIL_NORMAL_MAP"))],
        normal_st: texture_st(entry, "_NormalTex"),
        scroll: [scroll[0], scroll[1], dscroll[0], dscroll[1]],
        b: [param(entry, "_DetailNormalTextureScale", 1.0), param(entry, "_DetailNormalIntensity", 0.0), b(kw.contains("ENABLE_DIRT") && has_texture("_DirtTex")), param(entry, "_DirtIntensity", 0.0)],
        dirt_st: texture_st(entry, "_DirtTex"),
        fog: [param(entry, "_FogScale", 1.0), param(entry, "_FogStartOffset", 0.0), b(kw.contains("DIFFUSE")), param(entry, "_Metallic", 0.0)],
        tint: param4(entry, "_TintColor", [1.0; 4]),
    };
    FamilyMaterial { defines, params: bytemuck::bytes_of(&p).to_vec(), slots: vec!["_NormalTex", "_DirtTex"], state: RenderState::from_entry(entry, &MIRROR_STATE) }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct WaterLitParams {
    pub color: [f32; 4],
    pub a: [f32; 4],
    pub normal: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub f: [f32; 4],
    pub g: [f32; 4],
    pub fog: [f32; 4],
}

pub fn water_lit(entry: &Value, has_texture: impl Fn(&str) -> bool) -> FamilyMaterial {
    let kw = keywords(entry);
    let on = |k: &str| kw.contains(k);
    let mut defines = BTreeSet::new();
    let mut def = |d: &str| {
        defines.insert(d.to_string());
    };
    if on("NORMAL_MAP") && has_texture("_NormalTexture") {
        def("WL_NORMAL_MAP");
        if on("DETAIL_NORMAL_MAP") {
            def("WL_DETAIL_NORMAL_MAP");
        }
    }
    if on("REFLECTION_PROBE") {
        def("WL_PROBE");
        if on("REFLECTION_PROBE_BOX_PROJECTION") {
            def("WL_PROBE_BOX");
            if on("REFLECTION_PROBE_BOX_PROJECTION_OFFSET") {
                def("WL_PROBE_BOX_OFFSET");
            }
        }
    }
    if on("FOG") {
        def("WL_FOG");
        if on("HEIGHT_FOG") {
            def("WL_HEIGHT_FOG");
        }
    }
    if on("NOISE_DITHERING") {
        def("WL_DITHER");
    }
    if on("Z_FADE") {
        def("WL_Z_FADE");
    }
    if on("LIGHTMAP") {
        def("WL_LIGHTMAP");
    }
    let st = texture_st(entry, "_NormalTexture");
    let scroll = param4(entry, "_NormalTexScrolling", [0.0; 4]);
    let dscroll = param4(entry, "_DetailNormalTexScrolling", [0.0; 4]);
    let so = param4(entry, "_ReflectionProbeBoxProjectionSizeOffset", [0.0; 4]);
    let po = param4(entry, "_ReflectionProbeBoxProjectionPositionOffset", [0.0; 4]);
    let p = WaterLitParams {
        color: param4(entry, "_Color", [1.0; 4]),
        a: [param(entry, "_Metallic", 0.0), param(entry, "_Smoothness", 0.5), param(entry, "_ReflectionProbeIntensity", 1.0), param(entry, "_FallingFogStartOffset", 0.0)],
        normal: [st[0], st[1], scroll[0], scroll[1]],
        b: [param(entry, "_NormalScale", 1.0), param(entry, "_NormalScaleVertical", 1.0), param(entry, "_DetailNormalTextureScale", 1.0), param(entry, "_DetailNormalIntensity", 0.0)],
        c: [dscroll[0], dscroll[1], param(entry, "_ZFadePosition", 0.0), param(entry, "_ZFadeScale", 1.0)],
        f: [so[0], so[1], so[2], 0.0],
        g: [po[0], po[1], po[2], 0.0],
        fog: [param(entry, "_FogScale", 1.0), param(entry, "_FogStartOffset", 0.0), param(entry, "_FogHeightScale", 1.0), param(entry, "_FogHeightOffset", 0.0)],
    };
    FamilyMaterial { defines, params: bytemuck::bytes_of(&p).to_vec(), slots: vec!["_NormalTexture"], state: RenderState::from_entry(entry, &WATER_LIT_STATE) }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CloudsParams {
    pub color: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub d: [f32; 4],
    pub diffuse_st: [f32; 4],
    pub distort_st: [f32; 4],
}

/// Custom/CloudsLitTransparent: the game's only variant (BillieClouds).
pub fn clouds(entry: &Value) -> FamilyMaterial {
    let speeds = param4(entry, "_RotateLayerSpeeds", [0.0; 4]);
    let dspeed = param4(entry, "_DistortTexSpeed", [0.0; 4]);
    let p = CloudsParams {
        color: param4(entry, "_Color", [1.0; 4]),
        a: [speeds[0], speeds[1], speeds[2], param(entry, "_BackLightingBoost", 1.0)],
        b: [param(entry, "_VertexWaveFrequency", 4.0), param(entry, "_VertexWaveAmplitude", 0.03), param(entry, "_FadeBottomMin", 0.0), param(entry, "_FadeBottomMax", 1.0)],
        c: [param(entry, "_RunwayFadeOffset", 0.0), param(entry, "_RunwayFadeScale", 1.0), param(entry, "_DistortAmount", 0.0), 0.0],
        d: [dspeed[0], dspeed[1], 0.0, 0.0],
        diffuse_st: texture_st(entry, "_DiffuseTexture"),
        distort_st: texture_st(entry, "_DistortTex"),
    };
    FamilyMaterial { defines: BTreeSet::new(), params: bytemuck::bytes_of(&p).to_vec(), slots: vec!["_DiffuseTexture", "_DistortTex"], state: RenderState::from_entry(entry, &CLOUDS_STATE) }
}

pub const CLOUDS_OPAQUE_STATE: PassState = PassState {
    src: V::C(1),
    dst: V::C(0),
    src_a: V::C(-1),
    dst_a: V::C(-1),
    op: V::C(0),
    zwrite: V::C(1),
    ztest: V::C(4),
    cull: V::P("_Cull", 0),
    color_write: true,
};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CloudsOpaqueParams {
    pub main_st: [f32; 4],
    pub noise_st: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
}

/// INVERT_DIFFUSE_NORMAL is on in both of the game's materials: the shader assumes it. An unassigned _NoiseTex is white.
pub fn clouds_opaque(entry: &Value) -> FamilyMaterial {
    let kw = keywords(entry);
    let mut defines = BTreeSet::new();
    for (k, d) in [("DIFFUSE", "CO_DIFFUSE"), ("ENABLE_FOG", "CO_FOG"), ("ENABLE_NOISE_DITHERING", "CO_DITHER"), ("ENABLE_WORLD_NOISE", "CO_WORLD_NOISE")] {
        if kw.contains(k) {
            defines.insert(d.to_string());
        }
    }
    let scroll = param4(entry, "_WorldNoiseScrolling", [0.0; 4]);
    let p = CloudsOpaqueParams {
        main_st: texture_st(entry, "_MainTex"),
        noise_st: texture_st(entry, "_NoiseTex"),
        a: [scroll[0], scroll[1], param(entry, "_Speed", 1.0), param(entry, "_HeightFogOffset", 0.0)],
        b: [param(entry, "_WorldNoiseIntensityOffset", 0.0), param(entry, "_WorldNoiseIntensityScale", 1.0), param(entry, "_FogScale", 1.0), param(entry, "_FogStartOffset", 0.0)],
    };
    FamilyMaterial { defines, params: bytemuck::bytes_of(&p).to_vec(), slots: vec!["_MainTex", "_NoiseTex"], state: RenderState::from_entry(entry, &CLOUDS_OPAQUE_STATE) }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RainParams {
    pub color: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub main_st: [f32; 4],
}

pub fn rain(entry: &Value) -> FamilyMaterial {
    let pan = param4(entry, "_UvPanning", [0.0; 4]);
    let p = RainParams {
        color: param4(entry, "_Color", [1.0; 4]),
        a: [param(entry, "_Intensity", 1.0), param(entry, "_AlphaMultiplier", 1.0), param(entry, "_AlphaFromFog", 0.5), param(entry, "_Speed", 1.0)],
        b: [param(entry, "_Height", 10.0), param(entry, "_TopEnd", 1.0), param(entry, "_TopFadeScale", 1.0), param(entry, "_BottomEnd", 1.0)],
        c: [param(entry, "_BottomFadeScale", 1.0), pan[0], pan[1], 0.0],
        main_st: texture_st(entry, "_MainTex"),
    };
    FamilyMaterial { defines: BTreeSet::new(), params: bytemuck::bytes_of(&p).to_vec(), slots: vec!["_MainTex"], state: RenderState::from_entry(entry, &RAIN_STATE) }
}

pub fn depth_only(entry: &Value) -> FamilyMaterial {
    let stencil_shader = entry["shader"].as_str() == Some("Custom/SimpleStencil");
    let state = RenderState::from_entry(entry, if stencil_shader { &SIMPLE_STENCIL_STATE } else { &SET_DEPTH_ONLY_STATE });
    FamilyMaterial { defines: BTreeSet::new(), params: vec![0; 16], slots: vec![], state }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct NeonParams {
    pub fog: [f32; 4],
    pub fog2: [f32; 4],
    /// A MaterialLightWithId mesh's color until its light sets one (NEON_MESH).
    pub color: [f32; 4],
    pub wn: [f32; 4],
    pub wn2: [f32; 4],
}

/// The ENABLE_WORLD_NOISE defines (`<prefix>_WORLD_NOISE[_WARP]`) and parameters of a TransparentNeonLight /
/// Parametric3SliceSprite material.
fn world_noise_terms(entry: &Value, prefix: &str, defines: &mut BTreeSet<String>) -> ([f32; 4], [f32; 4]) {
    let kw = keywords(entry);
    if kw.contains("ENABLE_WORLD_NOISE") {
        defines.insert(format!("{prefix}_WORLD_NOISE"));
        if kw.contains("WORLD_NOISE_WARP") {
            defines.insert(format!("{prefix}_WORLD_NOISE_WARP"));
        }
    }
    let s = param4(entry, "_WorldNoiseScrolling", [0.0; 4]);
    (
        [param(entry, "_WorldNoiseScale", 1.0), param(entry, "_WorldNoiseIntensityScale", 1.0), param(entry, "_WorldNoiseIntensityOffset", 0.0), param(entry, "_NoiseWarpSkewStrength", 0.0)],
        [s[0], s[1], s[2], param(entry, "_NoiseWarpZoomStrength", 0.0)],
    )
}

pub fn neon(entry: &Value) -> FamilyMaterial {
    let kw = keywords(entry);
    let opaque = entry["shader"].as_str() == Some("Custom/OpaqueNeonLight");
    let mut defines = BTreeSet::new();
    if opaque {
        defines.insert("NEON_OPAQUE".to_string());
    }
    // with the main effect off both shaders boost toward white
    if entry["mainEffectOff"].as_bool() == Some(true) {
        defines.insert("NEON_WHITE_BOOST".to_string());
    }
    let fade = !opaque && kw.contains("ENABLE_WORLD_SPACE_FADE");
    let (wn, wn2) = if opaque { ([0.0; 4], [0.0; 4]) } else { world_noise_terms(entry, "NEON", &mut defines) };
    let p = NeonParams {
        fog: [param(entry, "_FogScale", 1.0), param(entry, "_FogStartOffset", 0.0), flag(entry, "_EnableHeightFog"), b(fade)],
        fog2: [param(entry, "_FogHeightScale", 1.0), param(entry, "_FogHeightOffset", 0.0), param(entry, "_WorldSpaceFadePos", 0.0), param(entry, "_WorldSpaceFadeSlope", 1.0)],
        color: param4(entry, "_Color", [1.0; 4]),
        wn,
        wn2,
    };
    let state = RenderState::from_entry(entry, if opaque { &OPAQUE_NEON_STATE } else { &TRANSPARENT_NEON_STATE });
    FamilyMaterial { defines, params: bytemuck::bytes_of(&p).to_vec(), slots: vec![], state }
}

pub const LIGHTNING_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 0),
    dst: V::P("_BlendDstFactor", 0),
    src_a: V::P("_BlendSrcFactorA", 0),
    dst_a: V::P("_BlendDstFactorA", 10),
    op: V::P("_BlendOp", 0),
    zwrite: V::C(0),
    ztest: V::P("_ZTest", 4),
    cull: V::P("_CullMode", 0),
    color_write: true,
};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LightningParams {
    pub color: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub d: [f32; 4],
}

/// The ENABLE_TARGET_POINT variants. _Color is not a declared property of the shader: used as serialized.
pub fn lightning(entry: &Value) -> FamilyMaterial {
    let kw = keywords(entry);
    let p = LightningParams {
        color: {
            let a = entry["params"]["_Color"].as_array();
            [0, 1, 2, 3].map(|i| a.and_then(|a| a.get(i)).and_then(Value::as_f64).unwrap_or(1.0) as f32)
        },
        a: [param(entry, "_NoiseSmallScale", 1.0), param(entry, "_SmallScaleNoiseStrength", 2.0), param(entry, "_SmallScaleNoiseScrollingSpeed", 5.0), param(entry, "_NoiseBigScale", 0.1)],
        b: [param(entry, "_BigScaleNoiseStrength", 5.0), param(entry, "_BigScaleNoiseScrollingSpeed", 1.0), param(entry, "_Extrude", 1.0), param(entry, "_EdgeFadeStrength", 5.0)],
        c: [param(entry, "_XNoiseOffsetStrength", 0.5), param(entry, "_ColorBoost", 1.0), param(entry, "_WhiteBoost", 0.2), b(kw.contains("ENABLE_TIME_OFFSET"))],
        d: [param(entry, "_TimeOffset", 0.1), 0.0, 0.0, 0.0],
    };
    FamilyMaterial { defines: BTreeSet::new(), params: bytemuck::bytes_of(&p).to_vec(), slots: vec!["_MainTex", "_NoiseTex", "_TimingTex"], state: RenderState::from_entry(entry, &LIGHTNING_STATE) }
}

pub const UNLIT_SPECTROGRAM_STATE: PassState = PassState {
    src: V::P("_BlendSrcFactor", 1),
    dst: V::P("_BlendDstFactor", 10),
    src_a: V::P("_BlendSrcFactorA", 0),
    dst_a: V::P("_BlendDstFactorA", 10),
    op: V::C(0),
    zwrite: V::C(0),
    ztest: V::C(4),
    cull: V::C(0),
    color_write: true,
};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UnlitSpectrogramParams {
    pub color: [f32; 4],
    pub a: [f32; 4],
}

pub fn unlit_spectrogram(entry: &Value) -> FamilyMaterial {
    let p = UnlitSpectrogramParams {
        color: param4(entry, "_Color", [1.0; 4]),
        a: [param(entry, "_SpectrogramScale", 0.5), param(entry, "_FogStartOffset", 0.0), param(entry, "_FogScale", 1.0), 0.0],
    };
    FamilyMaterial { defines: BTreeSet::new(), params: bytemuck::bytes_of(&p).to_vec(), slots: vec![], state: RenderState::from_entry(entry, &UNLIT_SPECTROGRAM_STATE) }
}

pub const GLOWING_STATE: PassState = PassState {
    src: V::C(1),
    dst: V::C(0),
    src_a: V::C(1),
    dst_a: V::C(0),
    op: V::C(0),
    zwrite: V::C(1),
    ztest: V::C(4),
    cull: V::C(2),
    color_write: true,
};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GlowingParams {
    pub color: [f32; 4],
    pub a: [f32; 4],
}

pub fn glowing(entry: &Value) -> FamilyMaterial {
    let fso = &entry["params"]["_FogStartOffset"];
    // JSON has no infinity: the entry spells it as a string; the shader gets a flag
    let inf = fso.as_str().is_some_and(|s| s == "Infinity") || fso.as_f64().is_some_and(f64::is_infinite);
    let p = GlowingParams {
        color: param4(entry, "_Color", [1.0, 0.0, 0.0, 0.0]),
        a: [if inf { 0.0 } else { param(entry, "_FogStartOffset", 0.0) }, b(inf), param(entry, "_FogScale", 1.0), 0.0],
    };
    FamilyMaterial { defines: BTreeSet::new(), params: bytemuck::bytes_of(&p).to_vec(), slots: vec![], state: RenderState::from_entry(entry, &GLOWING_STATE) }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ClassicParams {
    pub color: [f32; 4],
    pub a: [f32; 4],
}

/// Classic/Stage: `_Color` (gamma rgb, a = brightness; the light's property-block _Color replaces it), `_Mode` (0 stage,
/// 1 back glow, 2 neon, 3 laser core, 4 floor, 5 audio columns, 6 twister). Three states: opaque, blended (1) and
/// additive (2, 3); the bloom mask alpha stays 0.
pub fn classic(entry: &Value) -> FamilyMaterial {
    let mode = param(entry, "_Mode", 0.0);
    let p = ClassicParams { color: param4(entry, "_Color", [1.0; 4]), a: [mode, 0.0, 0.0, 0.0] };
    let keep = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
    let blended = |dst: wgpu::BlendFactor| RenderState {
        blend: Some(wgpu::BlendState { color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: dst, operation: wgpu::BlendOperation::Add }, alpha: keep }),
        depth_write: false,
        cull: None,
        ..RenderState::OPAQUE
    };
    let state = match mode as u32 {
        1 => blended(wgpu::BlendFactor::OneMinusSrcAlpha),
        2 | 3 => blended(wgpu::BlendFactor::One),
        _ => RenderState::OPAQUE,
    };
    FamilyMaterial { defines: BTreeSet::new(), params: bytemuck::bytes_of(&p).to_vec(), slots: vec!["_MainTex"], state }
}

pub fn sprite3(entry: &Value) -> FamilyMaterial {
    let kw = keywords(entry);
    let on = |k: &str| kw.contains(k);
    let mut defines = BTreeSet::new();
    let mut def = |d: &str| {
        defines.insert(d.to_string());
    };
    if on("ALPHA_WIDTH_SCALE") {
        def("SPR_ALPHA_WIDTH_SCALE");
    }
    // SQUARE_ALPHA squares the brightness (vis·B)²; tex.a² is unconditional
    if on("SQUARE_ALPHA") {
        def("SPR_SQUARE_BRIGHTNESS");
    }
    // the in-shader white boost only for _WHITEBOOSTTYPE_ALWAYS (MAINEFFECT compiles out with the main effect on)
    if on("_WHITEBOOSTTYPE_ALWAYS") {
        def("SPR_WHITE_BOOST");
    }
    if on("ENABLE_ANGLE_DISAPPEAR") {
        def("SPR_ANGLE_DISAPPEAR");
    }
    if on("ENABLE_NOISE_DITHERING") {
        def("SPR_NOISE_DITHERING");
    }
    if on("ENABLE_WORLD_SPACE_FADE") {
        def("SPR_WORLD_SPACE_FADE");
    }
    let billboard = on("ENABLE_Y_AXIS_BILLBOARD");
    let (wn, wn2) = world_noise_terms(entry, "SPR", &mut defines);
    let p = NeonParams {
        fog: [param(entry, "_FogScale", 1.0), param(entry, "_FogStartOffset", 0.0), flag(entry, "_EnableHeightFog"), b(billboard)],
        fog2: [param(entry, "_FogHeightScale", 1.0), param(entry, "_FogHeightOffset", 0.0), param(entry, "_WorldSpaceFadePos", 0.0), param(entry, "_WorldSpaceFadeSlope", 1.0)],
        color: [1.0; 4],
        wn,
        wn2,
    };
    let mut state = RenderState::from_entry(entry, &SPRITE3_STATE);
    // the Y-axis billboard always faces the camera
    if billboard {
        state.cull = None;
    }
    FamilyMaterial { defines, params: bytemuck::bytes_of(&p).to_vec(), slots: vec!["_MainTex"], state }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SpectrogramParams {
    pub color: [f32; 4],
    pub peak: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
}

/// _SpectrogramData comes from the scene uniforms.
pub fn spectrogram(entry: &Value) -> FamilyMaterial {
    let kw = keywords(entry);
    let p = SpectrogramParams {
        color: param4(entry, "_Color", [1.0; 4]),
        peak: param4(entry, "_PeakOffset", [0.0, 10.0, 0.0, 0.0]),
        a: [param(entry, "_Metallic", 0.0), param(entry, "_Smoothness", 0.0), param(entry, "_SpecularIntensity", 1.0), param(entry, "_FogScale", 1.0)],
        b: [param(entry, "_FogStartOffset", 0.0), b(kw.contains("DIFFUSE")), b(kw.contains("SPECULAR")), b(kw.contains("LIGHT_FALLOFF"))],
    };
    FamilyMaterial { defines: BTreeSet::new(), params: bytemuck::bytes_of(&p).to_vec(), slots: vec![], state: RenderState::from_entry(entry, &SPECTROGRAM_STATE) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destination_independent_blends_fold() {
        use wgpu::{BlendFactor as B, BlendOperation as O};
        let st = |src, dst, src_a, dst_a| RenderState {
            blend: Some(wgpu::BlendState {
                color: wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation: O::Add },
                alpha: wgpu::BlendComponent { src_factor: src_a, dst_factor: dst_a, operation: O::Add },
            }),
            ..RenderState::OPAQUE
        };
        assert_eq!(gpu_blend(Family::SimpleLit, &st(B::One, B::Zero, B::Zero, B::Zero)), (None, Some("BLEND_FOLD_A0")));
        assert_eq!(gpu_blend(Family::SimpleLit, &st(B::One, B::Zero, B::SrcAlpha, B::Zero)), (None, Some("BLEND_FOLD_A2")));
        assert_eq!(gpu_blend(Family::Neon, &st(B::One, B::Zero, B::Zero, B::Zero)), (None, Some("BLEND_FOLD_A0")));
        // blends that read the destination stay
        for s in [st(B::One, B::One, B::Zero, B::One), st(B::One, B::Zero, B::Zero, B::SrcAlpha), st(B::SrcAlpha, B::OneMinusSrcAlpha, B::Zero, B::Zero)] {
            assert_eq!(gpu_blend(Family::SimpleLit, &s), (s.blend, None));
        }
        let a0 = st(B::One, B::Zero, B::Zero, B::Zero);
        assert_eq!(gpu_blend(Family::CustomParticles, &a0), (a0.blend, None));
        assert_eq!(gpu_blend(Family::SimpleLit, &RenderState::OPAQUE), (None, None));
    }

    /// Every variant declares and reads only its layout's frame bindings and the material slots.
    #[test]
    fn families_read_only_their_frame_bindings() {
        let mut union: std::collections::BTreeMap<String, BTreeSet<u32>> = Default::default();
        let mut most_varyings = (0, String::new());
        for (f, defs) in variant_sets() {
            let d: BTreeSet<String> = defs.iter().map(|s| s.to_string()).collect();
            let src = f.wgsl(&d).unwrap();
            for (_, gv) in naga::front::wgsl::parse_str(&src).unwrap().global_variables.iter() {
                if let Some(b) = gv.binding.as_ref().filter(|b| b.group == 0) {
                    assert!(f.frame_bindings() & (1 << b.binding) != 0, "{f:?} {defs:?} declares frame binding {}, not in its layout", b.binding);
                }
            }
            for (stage, entry, locs, builtins) in crate::limits::inter_stage(&src) {
                assert!(locs + builtins <= wgpu::Limits::default().max_inter_stage_shader_variables, "{f:?} {defs:?} {entry} ({stage:?}): {locs} locations + {builtins} built-ins");
                if locs + builtins > most_varyings.0 {
                    most_varyings = (locs + builtins, format!("{f:?} {defs:?} {entry}"));
                }
            }
            for (stage, entry, used) in crate::limits::used_bindings(&src) {
                for &(group, binding) in &used {
                    match group {
                        0 => {
                            assert!(f.frame_bindings() & (1 << binding) != 0, "{f:?} {defs:?} {entry} ({stage:?}) reads frame binding {binding}, not in its layout");
                            union.entry(format!("{f:?}")).or_default().insert(binding);
                        }
                        1 => assert!(binding <= 2 * crate::env::TEXTURE_SLOTS, "{f:?} {defs:?} {entry}: material binding {binding}"),
                        _ => panic!("{f:?} {defs:?} {entry}: group {group}"),
                    }
                }
            }
        }
        for (f, b) in &union {
            println!("{f}: frame bindings read {b:?}");
        }
        println!("most inter-stage variables: {} ({})", most_varyings.0, most_varyings.1);
    }

    /// Every family's keyword-less variant, full ones, and the environments' combinations.
    fn variant_sets() -> Vec<(Family, Vec<&'static str>)> {
        vec![
            (Family::Debug, vec![]),
            (Family::SimpleLit, vec![]),
            (Family::SimpleLit, vec!["SL_EMISSION", "SL_EMISSION_WB", "SL_SEC_EMISSION_MASK", "SL_VERTEX_EMISSION", "SL_VE_MULT_ADD", "SL_COLOR_BY_FOG", "SL_MESH_PACKING", "SL_REFLECTION_PROBE", "SL_PROBE_BOX", "SL_ANTIFLICKER", "SL_DIFFUSE_TEX", "SL_GROUND_FADE"]),
            (Family::CustomParticles, vec![]),
            (Family::CustomParticles, vec!["CP_PARTICLE"]),
            (Family::CustomParticles, vec!["CP_PARTICLE", "CP_SOFT"]),
            (Family::FakeGlow, vec![]),
            (Family::Mirror, vec![]),
            (Family::DepthOnly, vec![]),
            (Family::Neon, vec![]),
            (Family::Neon, vec!["NEON_OPAQUE"]),
            (Family::Sprite3, vec![]),
            (Family::Sprite3, vec!["SPR_ALPHA_WIDTH_SCALE", "SPR_SQUARE_BRIGHTNESS", "SPR_WHITE_BOOST", "SPR_ANGLE_DISAPPEAR", "SPR_NOISE_DITHERING", "SPR_WORLD_SPACE_FADE"]),
            (Family::Sky, vec![]),
            (Family::PrepassLine, vec![]),
            (Family::Spectrogram, vec![]),
            (Family::SimpleLit, vec!["SL_LIGHTMAP", "SL_DIRT_OCCLUSION", "SL_DIRT_OCC_SPEC", "SL_DIRT_OCC_SEC_UV"]),
            (Family::SimpleLit, vec!["SL_DIRT_OCCLUSION", "SL_OCCL_BEFORE_EMISSION", "SL_ACES_BEFORE_EMISSIVE"]),
            (Family::SimpleLit, vec!["SL_EMISSION", "SL_DISTORTION", "SL_DISPLACEMENT", "SL_SPECTRO_FLAT", "SL_SPH_NORMAL"]),
            (Family::SimpleLit, vec!["SL_DISPLACEMENT", "SL_DISPLACEMENT_SPATIAL", "SL_DISPLACEMENT_BIDIR"]),
            (Family::SimpleLit, vec!["SL_DISPLACEMENT", "SL_DISPLACEMENT_SPATIAL"]),
            (Family::Mirror, vec!["MIRROR_LIGHTMAP"]),
            (Family::WaterLit, vec![]),
            (Family::WaterLit, vec!["WL_NORMAL_MAP", "WL_DETAIL_NORMAL_MAP", "WL_PROBE", "WL_PROBE_BOX", "WL_PROBE_BOX_OFFSET", "WL_FOG", "WL_HEIGHT_FOG", "WL_DITHER", "WL_Z_FADE", "WL_LIGHTMAP"]),
            (Family::Clouds, vec![]),
            (Family::Rain, vec![]),
            (Family::UnlitSpectrogram, vec![]),
            (Family::CustomParticles, vec!["CP_DISTORTION", "CP_SECONDARY_COLOR", "CP_MASK_UV2", "CP_MASK2_UV2", "CP_CUSTOM_WRAP"]),
            (Family::SimpleLit, vec!["SL_EMISSION", "SL_COLOR_ARRAY", "SL_REFLECTION_PROBE", "SL_RIM_DIM", "SL_RIM_DIM_INVERT", "SL_RIMLIGHT_LERP"]),
            (Family::SimpleLit, vec!["SL_REFLECTION_PROBE", "SL_RIM_DIM", "SL_RIMLIGHT_ADDITIVE"]),
            (Family::Glowing, vec![]),
            (Family::Lightning, vec![]),
            (Family::CustomParticles, vec!["CP_COLOR_ARRAY", "CP_SPECTROGRAM"]),
            (Family::CustomParticles, vec!["CP_DISPLACEMENT", "CP_SPECTROGRAM_FULL", "CP_CURVE_Z"]),
            (Family::CustomParticles, vec!["CP_DISPLACEMENT"]),
            (Family::CustomParticles, vec!["CP_FLIPBOOK", "CP_FLIPBOOK_BLEND"]),
            (Family::CustomParticles, vec!["CP_FLIPBOOK"]),
            (Family::CustomParticles, vec!["CP_FLIPBOOK", "CP_DISSOLVE", "CP_PIXELATE"]),
            (Family::SimpleLit, vec!["SL_MPM", "SL_MPM_SMOOTH_A", "SL_EMISSION", "SL_MPM_EMISSION", "SL_EMISSION_WB", "SL_EMISSION_ANGLE", "SL_DISSOLVE", "SL_DISSOLVE_PROGRESS", "SL_REFLECTION_PROBE", "SL_RIM_DIM"]),
            (Family::SimpleLit, vec!["SL_DISSOLVE"]),
            (Family::SimpleLit, vec!["SL_EMISSION_FLIPBOOK", "SL_VERTEX_EMISSION", "SL_MESH_PACKING", "SL_REFLECTION_PROBE"]),
            (Family::SimpleLit, vec!["SL_EMISSION_FLIPBOOK", "SL_EMISSION_FLIPBOOK_BLEND"]),
            (Family::CustomParticles, vec!["CP_DISSOLVE", "CP_MESH_PACKING", "CP_DISPLACEMENT"]),
            (Family::CustomParticles, vec!["CP_PARTICLE", "CP_DISSOLVE", "CP_SOFT"]),
            (Family::Neon, vec!["NEON_GEOMETRY"]),
            (Family::Neon, vec!["NEON_GEOMETRY", "NEON_OPAQUE"]),
            (Family::Neon, vec!["NEON_MESH", "NEON_OPAQUE"]),
            (Family::CloudsOpaque, vec![]),
            (Family::CloudsOpaque, vec!["CO_DIFFUSE", "CO_FOG", "CO_DITHER", "CO_WORLD_NOISE"]),
            (Family::SimpleLit, vec!["SL_MPM", "SL_MPM_OCCLUSION", "SL_MPM_SMOOTH_G", "SL_OCCL_DETAIL", "SL_OCCL_DETAIL_SEC_UV", "SL_OCCL_BEFORE_EMISSION", "SL_EMISSION", "SL_EM_MASK_UV2", "SL_SEC_EMISSION_MASK", "SL_SEC_EM_MASK_UV2", "SL_REFLECTION_PROBE"]),
            (Family::SimpleLit, vec!["SL_MPM", "SL_MPM_SMOOTH_A", "SL_EMISSION", "SL_MPM_EMISSION", "SL_OCCL_DETAIL", "SL_DIRT_OCCLUSION", "SL_DIRT_OCC_SEC_UV"]),
            (Family::SimpleLit, vec!["SL_EMISSION", "SL_EMISSION_SEC_UV", "SL_OCCL_DETAIL"]),
            (Family::SimpleLit, vec!["SL_EMISSION", "SL_TEX3D_LOOKUP", "SL_TEX3D_EMISSION", "SL_SPH_NORMAL", "SL_DISPLACEMENT"]),
            (Family::SimpleLit, vec!["SL_EMISSION", "SL_EMISSION_SDF", "SL_EMISSION_GRADIENT", "SL_EMISSION_MASK_ADD", "SL_SEC_EMISSION_MASK", "SL_DISPLACEMENT", "SL_DISPLACEMENT_SPATIAL", "SL_DISPLACEMENT_BIDIR", "SL_VDISP_MASK"]),
            (Family::SimpleLit, vec!["SL_EMISSION", "SL_EMISSION_SDF", "SL_EMISSION_GRADIENT", "SL_DISPLACEMENT", "SL_VDISP_MASK_3D"]),
            (Family::SimpleLit, vec!["SL_EMISSION", "SL_EMISSION_GRADIENT", "SL_DISTORTION"]),
            (Family::SimpleLit, vec!["SL_FOG_SOFTEN", "SL_DIRT_OCCLUSION"]),
            (Family::SimpleLit, vec!["SL_PARALLAX", "SL_PARALLAX_REFL", "SL_PARALLAX_IRID", "SL_REFLECTION_PROBE"]),
            (Family::SimpleLit, vec!["SL_PARALLAX", "SL_PARALLAX_MASK_VCOL", "SL_DIRT_OCCLUSION", "SL_OCCL_DETAIL"]),
            (Family::Neon, vec!["NEON_WORLD_NOISE"]),
            (Family::Neon, vec!["NEON_WORLD_NOISE", "NEON_WORLD_NOISE_WARP"]),
            (Family::Sprite3, vec!["SPR_WORLD_NOISE", "SPR_WORLD_NOISE_WARP", "SPR_WORLD_SPACE_FADE"]),
            (Family::Classic, vec![]),
            // gpu_blend's folded variants
            (Family::SimpleLit, vec!["BLEND_FOLD_A0"]),
            (Family::SimpleLit, vec!["SL_DISSOLVE", "SL_DISSOLVE_PROGRESS", "BLEND_FOLD_A2"]),
            (Family::WaterLit, vec!["BLEND_FOLD_A0"]),
            (Family::Spectrogram, vec!["BLEND_FOLD_A0"]),
            (Family::Neon, vec!["NEON_OPAQUE", "BLEND_FOLD_A0"]),
            (Family::Neon, vec!["NEON_MESH", "NEON_OPAQUE", "BLEND_FOLD_A2"]),
        ]
    }

    #[test]
    fn every_family_compiles() {
        for (f, defs) in variant_sets() {
            let d: BTreeSet<String> = defs.iter().map(|s| s.to_string()).collect();
            let src = f.wgsl(&d).unwrap();
            let module = naga::front::wgsl::parse_str(&src).unwrap_or_else(|e| panic!("{f:?} {defs:?}: {}", e.emit_to_string(&src)));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&module)
                .unwrap_or_else(|e| panic!("{f:?} {defs:?}: {}", e.emit_to_string(&src)));
        }
        let post = include_str!("shaders/post.wgsl");
        let module = naga::front::wgsl::parse_str(post).unwrap_or_else(|e| panic!("post: {}", e.emit_to_string(post)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&module).unwrap_or_else(|e| panic!("post: {}", e.emit_to_string(post)));
        // the classic object style's shaders (compiled only when a classic pack loads)
        let common = include_str!("shaders/objects/common.wgsl");
        let classic: [(&str, &str, &[&str]); 3] = [
            ("classic_note", include_str!("shaders/objects/classic_note.wgsl"), &[]),
            ("classic_note", include_str!("shaders/objects/classic_note.wgsl"), &["NOTE_DEBRIS"]),
            ("classic_wall", include_str!("shaders/objects/classic_wall.wgsl"), &[]),
        ];
        for (name, own, defs) in classic {
            let d: BTreeSet<String> = defs.iter().map(|s| s.to_string()).collect();
            let src = crate::preprocess::preprocess(&format!("{common}\n{own}"), &d).unwrap();
            let module = naga::front::wgsl::parse_str(&src).unwrap_or_else(|e| panic!("{name} {defs:?}: {}", e.emit_to_string(&src)));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&module).unwrap_or_else(|e| panic!("{name} {defs:?}: {}", e.emit_to_string(&src)));
        }
    }
}
