use super::*;

/// DrawData.extra.y / .z property codes (shaders/common.wgsl PROP_*).
pub const PROP_COLOR: f32 = 1.0;

pub const PROP_PPL_COLOR: f32 = 2.0;

pub const PROP_EMISSION_TEX_COLOR: f32 = 3.0;

pub const PROP_EMISSION_COLOR: f32 = 4.0;

pub const PROP_SPRITE_COLOR: f32 = 5.0;

pub const PROP_PARALLAX_COLOR: f32 = 6.0;

pub const PROP_SECONDARY_COLOR: f32 = 7.0;

pub const PROP_RIM_LIGHT_COLOR: f32 = 8.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct DrawData {
    pub world: [[f32; 4]; 4],
    pub normal: [[f32; 4]; 4],
    /// Linear: SetColor converts in a linear-space project.
    pub color: [f32; 4],
    pub color2: [f32; 4],
    /// Per-renderer family data (ParametricBoxFakeGlow: _SizeParams).
    pub params: [f32; 4],
    /// x: drawn, y / z: the property codes of `color` / `color2`, w: the FX_* bits set.
    pub extra: [f32; 4],
    /// FX_PROPERTIES components 0-3.
    pub fx: [f32; 4],
    /// SPEC_PROPERTIES and FX_PROPERTIES components 4-7.
    pub fx2: [f32; 4],
    /// _DisplacementAxisMultiplier (FX_DISPLACEMENT_AXES) or _MainTex_ST (FX_MAIN_ST).
    pub vec: [f32; 4],
}

/// FloatFx material floats: their `fx` / `fx2` component (0-7) and extra.w bit (shaders/common.wgsl
/// FX_*). Shared components belong to properties no material has together.
pub(super) const FX_PROPERTIES: [(&str, usize, u32); 12] = [
    ("_TimeOffset", 0, 1),
    ("_MaskStrength", 1, 2),
    ("_EmissionMaskIntensity", 2, 4),
    ("_SecondaryEmissionMaskIntensity", 3, 8),
    ("_OcclusionDetailIntensity", 1, 256),
    ("_IridescenceColorInfluence", 7, 512),
    ("_DisplacementStrength", 5, 32),
    ("_EmissionGradientPosition", 6, 1024),
    ("_SDFNoiseIntensity", 1, 2048),
    ("_SDFNoiseScale", 7, 4096),
    ("_EmissionBrightness", 2, 8192),
    ("_DissolveProgress", 4, 262144),
];

/// MaterialPropertyBlockColorSetter's _alphaProperty: the shader reads the block's
/// _EmissionTexColor.a for it.
pub(super) const FX_ALPHA_GRADIENT_INTENSITY: u32 = 16384;

/// VertexDisplacementFloatFxGroupEffectTarget's _DisplacementAxisMultiplier: DrawData.vec.
pub(super) const FX_DISPLACEMENT_AXES: u32 = 32768;

/// CombineGroupIdToVector4FloatFxGroupEffectTarget: _MainTex_ST in DrawData.vec, _CustomPadding in
/// fx2.xy.
pub(super) const FX_MAIN_ST: u32 = 65536;

pub(super) const FX_CUSTOM_PADDING: u32 = 131072;

pub(super) const SPEC_PROPERTIES: [(&str, usize, u32); 3] = [
    ("_DistortionStrength", 0, 16),
    ("_DisplacementStrength", 1, 32),
    ("_SpectrogramData", 2, 64),
];

/// FireEffect's _StartTime: DrawData.fx2.w.
pub(super) const FX_START_TIME: u32 = 128;

pub(super) fn prop_code(name: &str) -> f32 {
    match name {
        "_Color" => PROP_COLOR,
        "_PrivatePointLightColor" => PROP_PPL_COLOR,
        "_EmissionTexColor" => PROP_EMISSION_TEX_COLOR,
        "_EmissionColor" => PROP_EMISSION_COLOR,
        "_ParallaxColor" => PROP_PARALLAX_COLOR,
        "_SecondaryColor" if !material::engine_ab(material::AB_CP_SECONDARY) => {
            PROP_SECONDARY_COLOR
        }
        "_RimLightColor" if !material::engine_ab(material::AB_SL_RIM) => PROP_RIM_LIGHT_COLOR,
        _ => 0.0,
    }
}

pub(super) fn float_bit(name: &str) -> u32 {
    FX_PROPERTIES
        .iter()
        .chain(SPEC_PROPERTIES.iter())
        .find(|f| f.0 == name)
        .map_or(
            if name == "_StartTime" {
                FX_START_TIME
            } else {
                0
            },
            |f| f.2,
        )
}

impl EnvScene {
    pub(super) fn material_param(&self, mi: u32, name: &str, default: f32) -> f32 {
        self.materials[mi as usize]
            .as_ref()
            .map_or(default, |r| material::param(&r.entry, name, default))
    }
}
