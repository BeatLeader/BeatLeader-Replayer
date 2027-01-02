use super::*;

mod arena;
mod frame_values;
mod materials;
mod plans;
#[cfg(test)]
mod tests;

pub(super) use arena::{Arena, Region};
pub(super) use frame_values::{d3d_projection, gl_ortho, gl_perspective, FrameValues};
pub(super) use plans::{fill_plan, write_member, write_values, BlockPlan, MatSlot, MemberPlan};

/// (name, value, components written, a color: gamma -> linear)
pub(super) type Override = (String, [f32; 4], u8, bool);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ValueSource {
    Object,
    ObjectInv,
    View,
    ViewInv,
    ViewProj,
    ViewProjInv,
    /// the projection the device sees (GL: the OpenGL projection; D3D: the GPU projection, flipped,
    /// reversed Z)
    Proj,
    ProjInv,
    /// unity_CameraProjection: OpenGL-style on every device
    CamProj,
    CamProjInv,
    /// unity_WorldToCamera: Unity's camera space, +z forward, unlike the view matrix's -z
    CamView,
    CamViewInv,
    ModelView,
    ModelViewProj,
    Time,
    SinTime,
    CosTime,
    TimeParameters,
    DeltaTime,
    CameraPos,
    ProjectionParams,
    ScreenParams,
    ZBufferParams,
    Zero,
    One,
    WorldTransform,
    LodFade,
    SpecHdr,
    LightColor,
    LightPos,
    AmbientSky,
    AmbientEquator,
    AmbientGround,
    FogColor,
    FogParams,
    FogStart,
    FogEnd,
    FogDensity,
    Sh(u8),
    StereoScaleOffset,
    RenderingLayer,
    ScreenTexel,
    /// unity_4LightPosX0 / Y0 / Z0 / unity_4LightAtten0 (0..3)
    Vertex4(u8),
    LightColors,
    NamedTexel(u16),
    /// unity_SpecCube0_BoxMin / BoxMax / ProbePosition, unity_SpecCube1_* (0..5)
    SpecBox(u8),
    OcclusionSelector,
    /// unity_LightShadowBias, _LightShadowData, unity_ShadowFadeCenterAndType,
    /// _LightPositionRange, _LightProjectionParams
    Shadow(u8),
    ShadowOffsets,
    OrthoParams,
    WorldToLight,
    WorldToShadow,
    BloomFog(BloomFogGlobal),
}

/// BoxMin.w = the probe's blend weight, ProbePosition.w > 0 = box projection.
pub(super) type SpecBoxes = [[f32; 4]; 6];

pub(super) const SPEC_DEFAULT: SpecBoxes = [
    [0.0, 0.0, 0.0, 1.0],
    [0.0, 0.0, 0.0, 1.0],
    [0.0; 4],
    [0.0, 0.0, 0.0, 1.0],
    [0.0, 0.0, 0.0, 1.0],
    [0.0; 4],
];

impl ValueSource {
    pub(super) fn matrix(name: &str) -> Option<ValueSource> {
        Some(match name {
            "unity_ObjectToWorld" | "unity_MatrixPreviousM" => ValueSource::Object,
            "unity_WorldToObject" | "unity_MatrixPreviousMI" => ValueSource::ObjectInv,
            "unity_MatrixV" | "unity_StereoMatrixV" => ValueSource::View,
            "unity_MatrixInvV" | "unity_StereoMatrixInvV" => ValueSource::ViewInv,
            "unity_WorldToCamera" | "unity_StereoWorldToCamera" => ValueSource::CamView,
            "unity_CameraToWorld" | "unity_StereoCameraToWorld" => ValueSource::CamViewInv,
            "unity_MatrixVP"
            | "unity_StereoMatrixVP"
            | "unity_MatrixPreviousVP"
            | "unity_MatrixNonJitteredVP" => ValueSource::ViewProj,
            "unity_MatrixInvVP" => ValueSource::ViewProjInv,
            "glstate_matrix_projection" | "unity_StereoMatrixP" => ValueSource::Proj,
            "unity_MatrixInvP" => ValueSource::ProjInv,
            "unity_CameraProjection" => ValueSource::CamProj,
            "unity_CameraInvProjection" => ValueSource::CamProjInv,
            "unity_WorldToLight" => ValueSource::WorldToLight,
            "unity_WorldToShadow" => ValueSource::WorldToShadow,
            "unity_MatrixMV" | "glstate_matrix_modelview0" => ValueSource::ModelView,
            "unity_MatrixMVP" | "glstate_matrix_mvp" => ValueSource::ModelViewProj,
            _ => return None,
        })
    }

    pub(super) fn vector(name: &str) -> Option<ValueSource> {
        Some(match name {
            "_Time" => ValueSource::Time,
            "_SinTime" => ValueSource::SinTime,
            "_CosTime" => ValueSource::CosTime,
            // the universal pipeline's names, .saber2 shaders
            "_TimeParameters" | "_LastTimeParameters" => ValueSource::TimeParameters,
            "_ScaledScreenParams" => ValueSource::ScreenParams,
            "_MainLightPosition" => ValueSource::LightPos,
            "_MainLightColor" => ValueSource::LightColor,
            "_GlossyEnvironmentColor" => ValueSource::AmbientSky,
            "unity_DeltaTime" => ValueSource::DeltaTime,
            "_WorldSpaceCameraPos" | "unity_StereoWorldSpaceCameraPos" => ValueSource::CameraPos,
            "_ProjectionParams" => ValueSource::ProjectionParams,
            "_ScreenParams" => ValueSource::ScreenParams,
            "_ZBufferParams" => ValueSource::ZBufferParams,
            "unity_OrthoParams" => ValueSource::OrthoParams,
            "unity_FogColor" => ValueSource::FogColor,
            "unity_FogParams" => ValueSource::FogParams,
            "unity_FogStart" => ValueSource::FogStart,
            "unity_FogEnd" => ValueSource::FogEnd,
            "unity_FogDensity" => ValueSource::FogDensity,
            "glstate_lightmodel_ambient"
            | "unity_StereoEyeIndex"
            | "_StereoActiveEye"
            | "unity_BaseInstanceID" => ValueSource::Zero,
            "unity_WorldTransformParams" => ValueSource::WorldTransform,
            "unity_LODFade" => ValueSource::LodFade,
            "unity_SpecCube0_HDR"
            | "unity_SpecCube1_HDR"
            | "unity_Lightmap_HDR"
            | "unity_DynamicLightmap_HDR" => ValueSource::SpecHdr,
            "_LightColor0" => ValueSource::LightColor,
            "_WorldSpaceLightPos0" => ValueSource::LightPos,
            "unity_AmbientSky" => ValueSource::AmbientSky,
            "unity_AmbientEquator" => ValueSource::AmbientEquator,
            "unity_AmbientGround" => ValueSource::AmbientGround,
            "unity_SHAr" => ValueSource::Sh(0),
            "unity_SHAg" => ValueSource::Sh(1),
            "unity_SHAb" => ValueSource::Sh(2),
            "unity_SHBr" => ValueSource::Sh(3),
            "unity_SHBg" => ValueSource::Sh(4),
            "unity_SHBb" => ValueSource::Sh(5),
            "unity_SHC" => ValueSource::Sh(6),
            "unity_StereoScaleOffset" => ValueSource::StereoScaleOffset,
            "unity_RenderingLayer" => ValueSource::RenderingLayer,
            "unity_ProbesOcclusion" => ValueSource::One,
            // a realtime light selects x, so UnitySampleBakedOcclusion = 1 (UNITY_LIGHT_ATTENUATION
            // without shadows returns it: zero would black out ForwardBase)
            "unity_OcclusionMaskSelector" => ValueSource::OcclusionSelector,
            "unity_4LightPosX0" => ValueSource::Vertex4(0),
            "unity_4LightPosY0" => ValueSource::Vertex4(1),
            "unity_4LightPosZ0" => ValueSource::Vertex4(2),
            "unity_4LightAtten0" => ValueSource::Vertex4(3),
            "unity_LightColor" => ValueSource::LightColors,
            "unity_SpecCube0_BoxMin" => ValueSource::SpecBox(0),
            "unity_SpecCube0_BoxMax" => ValueSource::SpecBox(1),
            "unity_SpecCube0_ProbePosition" => ValueSource::SpecBox(2),
            "unity_SpecCube1_BoxMin" => ValueSource::SpecBox(3),
            "unity_SpecCube1_BoxMax" => ValueSource::SpecBox(4),
            "unity_SpecCube1_ProbePosition" => ValueSource::SpecBox(5),
            "unity_LightShadowBias" => ValueSource::Shadow(0),
            "_LightShadowData" => ValueSource::Shadow(1),
            "unity_ShadowFadeCenterAndType" => ValueSource::Shadow(2),
            "_LightPositionRange" => ValueSource::Shadow(3),
            "_LightProjectionParams" => ValueSource::Shadow(4),
            "_ShadowOffsets" => ValueSource::ShadowOffsets,
            _ => return BloomFogGlobal::named(name).map(ValueSource::BloomFog),
        })
    }

    pub(super) fn per_object(self) -> bool {
        matches!(
            self,
            ValueSource::Object
                | ValueSource::ObjectInv
                | ValueSource::ModelView
                | ValueSource::ModelViewProj
                | ValueSource::WorldTransform
                | ValueSource::SpecBox(_)
                | ValueSource::Sh(_)
                | ValueSource::Vertex4(_)
                | ValueSource::LightColors
        )
    }
}

/// `Columns`: `hlslcc_mtx4x4` vec4 arrays (element e = column e % 4).
#[derive(Clone, Copy, Debug)]
pub(super) enum Write {
    Columns,
    Matrix,
    Vector,
}

#[derive(Default)]
pub(super) struct PropIndex {
    pub(super) written: HashMap<(Target, String), Vec<usize>>,
    pub(super) colors: std::collections::HashSet<String>,
}

/// Unity's linear-space material sheet: non-[HDR] colours and [Gamma] values converted gamma ->
/// linear.
pub(super) fn sheet_value(kind: i64, flags: i64, v: [f32; 4]) -> [f32; 4] {
    let g = crate::env::gamma_to_linear;
    let gamma = flags & 32 != 0;
    match kind {
        0 if flags & 16 == 0 => [g(v[0]), g(v[1]), g(v[2]), v[3]],
        1 if gamma => [g(v[0]), g(v[1]), g(v[2]), v[3]],
        2 | 3 if gamma => [g(v[0]), v[1], v[2], v[3]],
        _ => v,
    }
}
