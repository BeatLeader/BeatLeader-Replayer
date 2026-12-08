use crate::env::srgb_to_linear;
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU32, Ordering};

mod custom_particles;
mod entry;
mod families;
mod pass_states;
mod render_state;
mod simple_lit;
#[cfg(test)]
mod tests;

pub use custom_particles::{custom_particles, CustomParticlesParams};
use entry::{atlas3d, b, dissolve_space, flag};
pub use entry::{keywords, main_effect_off, param, param4, texture_st};
pub use families::{
    classic, clouds, clouds_opaque, depth_only, fake_glow, glowing, lightning, mirror, neon, rain,
    spectrogram, sprite3, unlit_spectrogram, water_lit, ClassicParams, CloudsOpaqueParams,
    CloudsParams, FakeGlowParams, GlowingParams, LightningParams, MirrorParams, NeonParams,
    RainParams, SpectrogramParams, UnlitSpectrogramParams, WaterLitParams,
};
pub use pass_states::{
    CLOUDS_OPAQUE_STATE, CLOUDS_STATE, CUSTOM_PARTICLES_STATE, FAKE_GLOW_STATE, GLOWING_STATE,
    LIGHTNING_STATE, MIRROR_STATE, OPAQUE_NEON_STATE, RAIN_STATE, SET_DEPTH_ONLY_STATE,
    SIMPLE_LIT_STATE, SIMPLE_STENCIL_STATE, SPECTROGRAM_STATE, SPRITE3_STATE,
    TRANSPARENT_NEON_STATE, UNLIT_SPECTROGRAM_STATE, WATER_LIT_STATE,
};
pub use render_state::{gpu_blend, PassState, RenderState, Stencil, V};
pub use simple_lit::{simple_lit, SimpleLitParams};

/// bsr-shot `--engine-ab <bits>`: material features switched off, read when an environment loads.
pub static ENGINE_AB: AtomicU32 = AtomicU32::new(0);
/// CustomParticles DISTORTION_SIMPLE / SECONDARY_COLOR / _SECONDARY_UVS_IMPORT mask layers /
/// _SecondaryColor off.
pub const AB_CP_SECONDARY: u32 = 1;
pub const AB_SL_COLOR_ARRAY: u32 = 2;
/// The legacy Animations not bound.
pub const AB_LEGACY_ANIM: u32 = 4;
/// CustomParticles CUSTOM_WRAPPING / MIPMAP_BIAS and the FloatFx _MainTex_ST / _CustomPadding
/// vectors off.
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
    /// Opaque materials whose shader is not ported.
    Debug,
    SimpleLit,
    CustomParticles,
    /// Custom/ParametricBoxFakeGlow
    FakeGlow,
    Mirror,
    /// Custom/SetDepthOnly / Custom/SimpleStencil
    DepthOnly,
    /// Custom/TransparentNeonLight / Custom/OpaqueNeonLight
    Neon,
    /// Custom/Parametric3SliceSprite
    Sprite3,
    /// BloomPrePassBackgroundColorsGradient and Custom/BloomSkyboxQuad
    Sky,
    WaterLit,
    /// Custom/CloudsLitTransparent
    Clouds,
    Rain,
    /// Custom/BloomPrePassLine
    PrepassLine,
    Spectrogram,
    Glowing,
    /// Custom/SimpleLightning
    Lightning,
    CloudsOpaque,
    UnlitSpectrogram,
    /// Classic/Stage (bsr-classic's pack)
    Classic,
}

const COMMON: &str = include_str!("../shaders/common.wgsl");

const fn frame_set(bindings: &[u32]) -> u32 {
    let mut m = 0;
    let mut i = 0;
    while i < bindings.len() {
        m |= 1 << bindings[i];
        i += 1;
    }
    m
}

/// Each a superset of what its families read, within the WebGPU default of 16 sampled textures per
/// stage with a material's TEXTURE_SLOTS (the whole frame group is not).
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
            "Custom/UnlitSpectrogram" if !engine_ab(AB_UNLIT_SPECTROGRAM) => {
                Some(Family::UnlitSpectrogram)
            }
            "Classic/Stage" => Some(Family::Classic),
            _ => None,
        }
    }

    pub fn source(self) -> String {
        let own = match self {
            Family::Debug => include_str!("../shaders/debug_lit.wgsl"),
            Family::SimpleLit => include_str!("../shaders/simple_lit.wgsl"),
            Family::CustomParticles => include_str!("../shaders/custom_particles.wgsl"),
            Family::FakeGlow => include_str!("../shaders/fake_glow.wgsl"),
            Family::Mirror => include_str!("../shaders/mirror.wgsl"),
            Family::DepthOnly => include_str!("../shaders/depth_only.wgsl"),
            Family::Neon => include_str!("../shaders/neon.wgsl"),
            Family::Sprite3 => include_str!("../shaders/sprite3.wgsl"),
            Family::Sky => include_str!("../shaders/sky.wgsl"),
            Family::PrepassLine => include_str!("../shaders/prepass_line.wgsl"),
            Family::Spectrogram => include_str!("../shaders/spectrogram.wgsl"),
            Family::WaterLit => include_str!("../shaders/water_lit.wgsl"),
            Family::Clouds => include_str!("../shaders/clouds.wgsl"),
            Family::Rain => include_str!("../shaders/rain.wgsl"),
            Family::Glowing => include_str!("../shaders/glowing.wgsl"),
            Family::Lightning => include_str!("../shaders/lightning.wgsl"),
            Family::CloudsOpaque => include_str!("../shaders/clouds_opaque.wgsl"),
            Family::UnlitSpectrogram => include_str!("../shaders/unlit_spectrogram.wgsl"),
            Family::Classic => include_str!("../shaders/classic.wgsl"),
        };
        format!("{COMMON}\n{own}")
    }

    /// Declares only the frame bindings of its layout (a FRAME_B<n> define each).
    pub fn wgsl(
        self,
        defines: &BTreeSet<String>,
    ) -> Result<String, crate::preprocess::PreprocessError> {
        let mut d = defines.clone();
        let set = self.frame_bindings();
        d.extend(
            (0..32)
                .filter(|b| set & (1 << b) != 0)
                .map(|b| format!("FRAME_B{b}")),
        );
        crate::preprocess::preprocess(&self.source(), &d)
    }

    pub fn fragment_entry(self, defines: &BTreeSet<String>) -> &'static str {
        match self {
            Family::Sky if defines.contains("SKY_BOX") => "fs_skybox",
            Family::Sky => "fs_gradient",
            _ => "fs_main",
        }
    }

    pub fn vertex_buffer(self) -> bool {
        !matches!(self, Family::Sky | Family::PrepassLine)
    }

    fn folds_blend(self) -> bool {
        matches!(
            self,
            Family::SimpleLit | Family::WaterLit | Family::Spectrogram | Family::Neon
        )
    }
}

pub struct FamilyMaterial {
    pub defines: BTreeSet<String>,
    pub params: Vec<u8>,
    pub slots: Vec<&'static str>,
    pub state: RenderState,
}
