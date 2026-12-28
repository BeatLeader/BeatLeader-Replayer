use super::*;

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
    /// z: the material's _MeshPackingId (read by a renderer without a
    /// MaterialPropertyValuesSetter).
    pub pixelate: [f32; 4],
}

pub fn custom_particles(
    entry: &Value,
    has_texture: impl Fn(&str) -> bool,
    main_texture: bool,
) -> FamilyMaterial {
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
    // _UseMainTex with no serialized texture: assigned at runtime (burn marks, video); empty until
    // then
    let alpha_mul = if wants_tex && !main_texture {
        0.0
    } else {
        param(entry, "_AlphaMultiplier", 1.0)
    };
    let fog_kw = kw.iter().any(|k| k.starts_with("_FOGTYPE_"));
    let wb_always = on("_WHITEBOOSTTYPE_ALWAYS");
    let wb_kw = on("_WHITEBOOSTTYPE_MAINEFFECT") || wb_always;
    let p = CustomParticlesParams {
        color: param4(entry, "_Color", [1.0; 4]),
        main_st: texture_st(entry, "_MainTex"),
        mask_st: texture_st(entry, "_MaskTex"),
        mask2_st: texture_st(entry, "_Mask2Tex"),
        pan: [pan[0], pan[1], mpan[0], mpan[1]],
        pan2: [
            m2pan[0],
            m2pan[1],
            param(entry, "_TimeOffset", 0.0),
            param(entry, "_Custom_Time", 0.0),
        ],
        a: [
            param(entry, "_Intensity", 1.0),
            alpha_mul,
            b(param(entry, "_SquareAlpha", 1.0) > 0.5),
            b(wants_tex && main_texture),
        ],
        b: [
            b(param(entry, "_EnableTextureColor", 0.0) > 0.5),
            param(entry, "_AlphaChannel", 0.0),
            b(param(entry, "_EnableVertexColor", 0.0) > 0.5),
            param(entry, "_VertexChannels", 0.0),
        ],
        c: [
            b(on("VERTEX_SQUARE_ALPHA")),
            b(param(entry, "_RedIsVertexAlpha", 0.0) > 0.5),
            param(entry, "_Billboard", 0.0),
            param(entry, "_BillboardScale", 1.0),
        ],
        d: [
            if fog_kw {
                param(entry, "_FogType", 0.0)
            } else {
                0.0
            },
            param(entry, "_FogScale", 1.0),
            param(entry, "_FogStartOffset", 0.0),
            flag(entry, "_EnableHeightFog"),
        ],
        e: [
            param(entry, "_FogHeightScale", 1.0),
            param(entry, "_FogHeightOffset", 0.0),
            b(wb_always),
            param(entry, "_QuestWhiteboostMultiplier", 1.0),
        ],
        f: [
            if on("REMAP_WHITEBOOST_START") {
                param(entry, "_WhiteboostRemapStart", 0.0)
            } else {
                0.0
            },
            if wb_kw {
                param(entry, "_BloomMultiplier", 1.0)
            } else {
                1.0
            },
            b(on("NOISE_DITHERING")),
            if on("_CUTOUTTYPE_ALPHA_CLIP") {
                param(entry, "_CutoutThreshold", param(entry, "_Cutout", 0.5))
            } else {
                -1.0
            },
        ],
        mask: [
            b(param(entry, "_EnableMask", 0.0) > 0.5 && has_texture("_MaskTex")),
            b(param(entry, "_MaskRedIsAlpha", 0.0) > 0.5),
            param(entry, "_MaskBlend", 0.0),
            param(entry, "_MaskStrength", 1.0),
        ],
        mask2: [
            b(param(entry, "_EnableMask2", 0.0) > 0.5 && has_texture("_Mask2Tex")),
            b(param(entry, "_Mask2RedIsAlpha", 0.0) > 0.5),
            param(entry, "_Mask2Blend", 0.0),
            param(entry, "_Mask2Strength", 1.0),
        ],
        grad: [
            b(param(entry, "_UseColor_Gradient", 0.0) > 0.5 && has_texture("_ColorGradient")),
            param(entry, "_GradientPosition", 0.5),
            param(entry, "_GradientPanningSpeed", 0.0),
            b(param(entry, "_GradientUseAlpha", 0.0) > 0.5),
        ],
        view_align: [
            flag(entry, "_EnableViewAlignDisappear"),
            param(entry, "_ViewAlignFactor", 1.5),
            param(entry, "_ViewAlignOffset", 0.0),
            flag(entry, "_SquareAngleForViewAlignDisappear"),
        ],
        spec: [
            param(entry, "_SpectrogramBaseValue", 0.2),
            param(entry, "_SpectrogramRange", 0.2),
            0.0,
            0.0,
        ],
        disp_st: texture_st(entry, "_DisplacementTex"),
        disp: [
            dpan[0],
            dpan[1],
            param(entry, "_DisplacementPanningSpeed", 1.0),
            param(entry, "_DisplacementStrength", 0.1),
        ],
        disp_axes: param4(entry, "_DisplacementAxes", [1.0, 1.0, 1.0, 0.0]),
        flipbook: [
            param(entry, "_FlipbookColumns", 1.0).max(1.0),
            param(entry, "_FlipbookRows", 1.0).max(1.0),
            param(entry, "_FlipbookNonloopableFrames", 0.0),
            param(entry, "_FlipbookSpeed", 1.0),
        ],
        flipbook2: [param(entry, "_StartTime", 0.0), 0.0, 0.0, 0.0],
        dist_st: texture_st(entry, "_DistortionTex"),
        dist: [
            dist_pan[0],
            dist_pan[1],
            param(entry, "_DistortionStrength", 0.0),
            0.0,
        ],
        dist_axes: [dist_axes[0], dist_axes[1], 0.0, 0.0],
        sec_st: texture_st(entry, "_SecondaryColorTex"),
        sec_color: param4(entry, "_SecondaryColor", [1.0; 4]),
        sec_pan: [sec_pan[0], sec_pan[1], 0.0, 0.0],
        custom: [
            custom_pad[0],
            custom_pad[1],
            if on("MIPMAP_BIAS") && !engine_ab(AB_CP_VISOR) {
                param(entry, "_MipmapBias", 0.0)
            } else {
                0.0
            },
            0.0,
        ],
        dissolve: [
            dissolve_axis[0],
            dissolve_axis[1],
            dissolve_axis[2],
            param(entry, "_DissolveOffset", 0.0),
        ],
        dissolve2: [
            param(entry, "_DissolveGradientWidth", 1.0),
            param(entry, "_InvertDissolve", 0.0),
            dissolve_space(on),
            0.0,
        ],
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
    // compiled in only where used: large smoke quads pay for the mask and gradient reads per pixel, and a tile-based
    // GPU for a discard that never happens
    if p.mask[0] > 0.5 || p.mask2[0] > 0.5 || p.grad[0] > 0.5 {
        defines.insert("CP_LAYERS".to_string());
    }
    if p.f[3] >= 0.0 {
        defines.insert("CP_ALPHA_CLIP".to_string());
    }
    FamilyMaterial {
        defines,
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec![
            "_MainTex",
            "_MaskTex",
            "_Mask2Tex",
            "_ColorGradient",
            "_DisplacementTex",
            "_DistortionTex",
            "_SecondaryColorTex",
        ],
        state: RenderState::from_entry(entry, &CUSTOM_PARTICLES_STATE),
    }
}
