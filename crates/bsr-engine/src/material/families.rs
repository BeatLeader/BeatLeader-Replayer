use super::*;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct FakeGlowParams {
    pub color: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
}

pub fn fake_glow(entry: &Value, main_texture: bool) -> FamilyMaterial {
    let wb = param(entry, "_EnableMainEffectWhiteBoost", 0.0) > 0.5
        && param(entry, "_WhiteBoostType", 0.0).round() == 2.0;
    let p = FakeGlowParams {
        color: param4(entry, "_Color", [1.0; 4]),
        a: [
            param(entry, "_AngleDisappearParam", 1.0),
            param(entry, "_FogScale", 1.0),
            param(entry, "_FogStartOffset", 0.0),
            b(wb),
        ],
        b: [b(main_texture), 0.0, 0.0, 0.0],
    };
    FamilyMaterial {
        defines: BTreeSet::new(),
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec!["_MainTex"],
        state: RenderState::from_entry(entry, &FAKE_GLOW_STATE),
    }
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
        a: [
            param(entry, "_ReflectionIntensity", 0.5),
            param(entry, "_BumpIntensity", 0.1),
            b(normal),
            b(normal && kw.contains("DETAIL_NORMAL_MAP")),
        ],
        normal_st: texture_st(entry, "_NormalTex"),
        scroll: [scroll[0], scroll[1], dscroll[0], dscroll[1]],
        b: [
            param(entry, "_DetailNormalTextureScale", 1.0),
            param(entry, "_DetailNormalIntensity", 0.0),
            b(kw.contains("ENABLE_DIRT") && has_texture("_DirtTex")),
            param(entry, "_DirtIntensity", 0.0),
        ],
        dirt_st: texture_st(entry, "_DirtTex"),
        fog: [
            param(entry, "_FogScale", 1.0),
            param(entry, "_FogStartOffset", 0.0),
            b(kw.contains("DIFFUSE")),
            param(entry, "_Metallic", 0.0),
        ],
        tint: param4(entry, "_TintColor", [1.0; 4]),
    };
    FamilyMaterial {
        defines,
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec!["_NormalTex", "_DirtTex"],
        state: RenderState::from_entry(entry, &MIRROR_STATE),
    }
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
    let po = param4(
        entry,
        "_ReflectionProbeBoxProjectionPositionOffset",
        [0.0; 4],
    );
    let p = WaterLitParams {
        color: param4(entry, "_Color", [1.0; 4]),
        a: [
            param(entry, "_Metallic", 0.0),
            param(entry, "_Smoothness", 0.5),
            param(entry, "_ReflectionProbeIntensity", 1.0),
            param(entry, "_FallingFogStartOffset", 0.0),
        ],
        normal: [st[0], st[1], scroll[0], scroll[1]],
        b: [
            param(entry, "_NormalScale", 1.0),
            param(entry, "_NormalScaleVertical", 1.0),
            param(entry, "_DetailNormalTextureScale", 1.0),
            param(entry, "_DetailNormalIntensity", 0.0),
        ],
        c: [
            dscroll[0],
            dscroll[1],
            param(entry, "_ZFadePosition", 0.0),
            param(entry, "_ZFadeScale", 1.0),
        ],
        f: [so[0], so[1], so[2], 0.0],
        g: [po[0], po[1], po[2], 0.0],
        fog: [
            param(entry, "_FogScale", 1.0),
            param(entry, "_FogStartOffset", 0.0),
            param(entry, "_FogHeightScale", 1.0),
            param(entry, "_FogHeightOffset", 0.0),
        ],
    };
    FamilyMaterial {
        defines,
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec!["_NormalTexture"],
        state: RenderState::from_entry(entry, &WATER_LIT_STATE),
    }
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

/// The game's only variant (BillieClouds).
pub fn clouds(entry: &Value) -> FamilyMaterial {
    let speeds = param4(entry, "_RotateLayerSpeeds", [0.0; 4]);
    let dspeed = param4(entry, "_DistortTexSpeed", [0.0; 4]);
    let p = CloudsParams {
        color: param4(entry, "_Color", [1.0; 4]),
        a: [
            speeds[0],
            speeds[1],
            speeds[2],
            param(entry, "_BackLightingBoost", 1.0),
        ],
        b: [
            param(entry, "_VertexWaveFrequency", 4.0),
            param(entry, "_VertexWaveAmplitude", 0.03),
            param(entry, "_FadeBottomMin", 0.0),
            param(entry, "_FadeBottomMax", 1.0),
        ],
        c: [
            param(entry, "_RunwayFadeOffset", 0.0),
            param(entry, "_RunwayFadeScale", 1.0),
            param(entry, "_DistortAmount", 0.0),
            0.0,
        ],
        d: [dspeed[0], dspeed[1], 0.0, 0.0],
        diffuse_st: texture_st(entry, "_DiffuseTexture"),
        distort_st: texture_st(entry, "_DistortTex"),
    };
    FamilyMaterial {
        defines: BTreeSet::new(),
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec!["_DiffuseTexture", "_DistortTex"],
        state: RenderState::from_entry(entry, &CLOUDS_STATE),
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CloudsOpaqueParams {
    pub main_st: [f32; 4],
    pub noise_st: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
}

/// INVERT_DIFFUSE_NORMAL is on in both of the game's materials: the shader assumes it. An
/// unassigned _NoiseTex is white.
pub fn clouds_opaque(entry: &Value) -> FamilyMaterial {
    let kw = keywords(entry);
    let mut defines = BTreeSet::new();
    for (k, d) in [
        ("DIFFUSE", "CO_DIFFUSE"),
        ("ENABLE_FOG", "CO_FOG"),
        ("ENABLE_NOISE_DITHERING", "CO_DITHER"),
        ("ENABLE_WORLD_NOISE", "CO_WORLD_NOISE"),
    ] {
        if kw.contains(k) {
            defines.insert(d.to_string());
        }
    }
    let scroll = param4(entry, "_WorldNoiseScrolling", [0.0; 4]);
    let p = CloudsOpaqueParams {
        main_st: texture_st(entry, "_MainTex"),
        noise_st: texture_st(entry, "_NoiseTex"),
        a: [
            scroll[0],
            scroll[1],
            param(entry, "_Speed", 1.0),
            param(entry, "_HeightFogOffset", 0.0),
        ],
        b: [
            param(entry, "_WorldNoiseIntensityOffset", 0.0),
            param(entry, "_WorldNoiseIntensityScale", 1.0),
            param(entry, "_FogScale", 1.0),
            param(entry, "_FogStartOffset", 0.0),
        ],
    };
    FamilyMaterial {
        defines,
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec!["_MainTex", "_NoiseTex"],
        state: RenderState::from_entry(entry, &CLOUDS_OPAQUE_STATE),
    }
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
        a: [
            param(entry, "_Intensity", 1.0),
            param(entry, "_AlphaMultiplier", 1.0),
            param(entry, "_AlphaFromFog", 0.5),
            param(entry, "_Speed", 1.0),
        ],
        b: [
            param(entry, "_Height", 10.0),
            param(entry, "_TopEnd", 1.0),
            param(entry, "_TopFadeScale", 1.0),
            param(entry, "_BottomEnd", 1.0),
        ],
        c: [param(entry, "_BottomFadeScale", 1.0), pan[0], pan[1], 0.0],
        main_st: texture_st(entry, "_MainTex"),
    };
    FamilyMaterial {
        defines: BTreeSet::new(),
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec!["_MainTex"],
        state: RenderState::from_entry(entry, &RAIN_STATE),
    }
}

pub fn depth_only(entry: &Value) -> FamilyMaterial {
    let stencil_shader = entry["shader"].as_str() == Some("Custom/SimpleStencil");
    let state = RenderState::from_entry(
        entry,
        if stencil_shader {
            &SIMPLE_STENCIL_STATE
        } else {
            &SET_DEPTH_ONLY_STATE
        },
    );
    FamilyMaterial {
        defines: BTreeSet::new(),
        params: vec![0; 16],
        slots: vec![],
        state,
    }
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

pub(super) fn world_noise_terms(
    entry: &Value,
    prefix: &str,
    defines: &mut BTreeSet<String>,
) -> ([f32; 4], [f32; 4]) {
    let kw = keywords(entry);
    if kw.contains("ENABLE_WORLD_NOISE") {
        defines.insert(format!("{prefix}_WORLD_NOISE"));
        if kw.contains("WORLD_NOISE_WARP") {
            defines.insert(format!("{prefix}_WORLD_NOISE_WARP"));
        }
    }
    let s = param4(entry, "_WorldNoiseScrolling", [0.0; 4]);
    (
        [
            param(entry, "_WorldNoiseScale", 1.0),
            param(entry, "_WorldNoiseIntensityScale", 1.0),
            param(entry, "_WorldNoiseIntensityOffset", 0.0),
            param(entry, "_NoiseWarpSkewStrength", 0.0),
        ],
        [
            s[0],
            s[1],
            s[2],
            param(entry, "_NoiseWarpZoomStrength", 0.0),
        ],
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
    let (wn, wn2) = if opaque {
        ([0.0; 4], [0.0; 4])
    } else {
        world_noise_terms(entry, "NEON", &mut defines)
    };
    let p = NeonParams {
        fog: [
            param(entry, "_FogScale", 1.0),
            param(entry, "_FogStartOffset", 0.0),
            flag(entry, "_EnableHeightFog"),
            b(fade),
        ],
        fog2: [
            param(entry, "_FogHeightScale", 1.0),
            param(entry, "_FogHeightOffset", 0.0),
            param(entry, "_WorldSpaceFadePos", 0.0),
            param(entry, "_WorldSpaceFadeSlope", 1.0),
        ],
        color: param4(entry, "_Color", [1.0; 4]),
        wn,
        wn2,
    };
    let state = RenderState::from_entry(
        entry,
        if opaque {
            &OPAQUE_NEON_STATE
        } else {
            &TRANSPARENT_NEON_STATE
        },
    );
    FamilyMaterial {
        defines,
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec![],
        state,
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LightningParams {
    pub color: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub d: [f32; 4],
}

/// _Color is not a declared property of the shader: used as serialized.
pub fn lightning(entry: &Value) -> FamilyMaterial {
    let kw = keywords(entry);
    let p = LightningParams {
        color: {
            let a = entry["params"]["_Color"].as_array();
            [0, 1, 2, 3].map(|i| {
                a.and_then(|a| a.get(i))
                    .and_then(Value::as_f64)
                    .unwrap_or(1.0) as f32
            })
        },
        a: [
            param(entry, "_NoiseSmallScale", 1.0),
            param(entry, "_SmallScaleNoiseStrength", 2.0),
            param(entry, "_SmallScaleNoiseScrollingSpeed", 5.0),
            param(entry, "_NoiseBigScale", 0.1),
        ],
        b: [
            param(entry, "_BigScaleNoiseStrength", 5.0),
            param(entry, "_BigScaleNoiseScrollingSpeed", 1.0),
            param(entry, "_Extrude", 1.0),
            param(entry, "_EdgeFadeStrength", 5.0),
        ],
        c: [
            param(entry, "_XNoiseOffsetStrength", 0.5),
            param(entry, "_ColorBoost", 1.0),
            param(entry, "_WhiteBoost", 0.2),
            b(kw.contains("ENABLE_TIME_OFFSET")),
        ],
        d: [param(entry, "_TimeOffset", 0.1), 0.0, 0.0, 0.0],
    };
    FamilyMaterial {
        defines: BTreeSet::new(),
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec!["_MainTex", "_NoiseTex", "_TimingTex"],
        state: RenderState::from_entry(entry, &LIGHTNING_STATE),
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UnlitSpectrogramParams {
    pub color: [f32; 4],
    pub a: [f32; 4],
}

pub fn unlit_spectrogram(entry: &Value) -> FamilyMaterial {
    let p = UnlitSpectrogramParams {
        color: param4(entry, "_Color", [1.0; 4]),
        a: [
            param(entry, "_SpectrogramScale", 0.5),
            param(entry, "_FogStartOffset", 0.0),
            param(entry, "_FogScale", 1.0),
            0.0,
        ],
    };
    FamilyMaterial {
        defines: BTreeSet::new(),
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec![],
        state: RenderState::from_entry(entry, &UNLIT_SPECTROGRAM_STATE),
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GlowingParams {
    pub color: [f32; 4],
    pub a: [f32; 4],
}

pub fn glowing(entry: &Value) -> FamilyMaterial {
    let fso = &entry["params"]["_FogStartOffset"];
    // JSON has no infinity: the entry spells it as a string
    let inf =
        fso.as_str().is_some_and(|s| s == "Infinity") || fso.as_f64().is_some_and(f64::is_infinite);
    let p = GlowingParams {
        color: param4(entry, "_Color", [1.0, 0.0, 0.0, 0.0]),
        a: [
            if inf {
                0.0
            } else {
                param(entry, "_FogStartOffset", 0.0)
            },
            b(inf),
            param(entry, "_FogScale", 1.0),
            0.0,
        ],
    };
    FamilyMaterial {
        defines: BTreeSet::new(),
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec![],
        state: RenderState::from_entry(entry, &GLOWING_STATE),
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ClassicParams {
    pub color: [f32; 4],
    pub a: [f32; 4],
}

/// `_Color`: gamma rgb, a = brightness (the light's property-block _Color replaces it); `_Mode`: 0
/// stage, 1 back glow, 2 neon, 3 laser core, 4 floor, 5 audio columns, 6 twister. The bloom mask
/// alpha stays 0.
pub fn classic(entry: &Value) -> FamilyMaterial {
    let mode = param(entry, "_Mode", 0.0);
    let p = ClassicParams {
        color: param4(entry, "_Color", [1.0; 4]),
        a: [mode, 0.0, 0.0, 0.0],
    };
    let keep = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    let blended = |dst: wgpu::BlendFactor| RenderState {
        blend: Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: dst,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: keep,
        }),
        depth_write: false,
        cull: None,
        ..RenderState::OPAQUE
    };
    let state = match mode as u32 {
        1 => blended(wgpu::BlendFactor::OneMinusSrcAlpha),
        2 | 3 => blended(wgpu::BlendFactor::One),
        _ => RenderState::OPAQUE,
    };
    FamilyMaterial {
        defines: BTreeSet::new(),
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec!["_MainTex"],
        state,
    }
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
    // the in-shader white boost only for _WHITEBOOSTTYPE_ALWAYS (MAINEFFECT compiles out with the
    // main effect on)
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
        fog: [
            param(entry, "_FogScale", 1.0),
            param(entry, "_FogStartOffset", 0.0),
            flag(entry, "_EnableHeightFog"),
            b(billboard),
        ],
        fog2: [
            param(entry, "_FogHeightScale", 1.0),
            param(entry, "_FogHeightOffset", 0.0),
            param(entry, "_WorldSpaceFadePos", 0.0),
            param(entry, "_WorldSpaceFadeSlope", 1.0),
        ],
        color: [1.0; 4],
        wn,
        wn2,
    };
    let mut state = RenderState::from_entry(entry, &SPRITE3_STATE);
    // the Y-axis billboard always faces the camera
    if billboard {
        state.cull = None;
    }
    FamilyMaterial {
        defines,
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec!["_MainTex"],
        state,
    }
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
        a: [
            param(entry, "_Metallic", 0.0),
            param(entry, "_Smoothness", 0.0),
            param(entry, "_SpecularIntensity", 1.0),
            param(entry, "_FogScale", 1.0),
        ],
        b: [
            param(entry, "_FogStartOffset", 0.0),
            b(kw.contains("DIFFUSE")),
            b(kw.contains("SPECULAR")),
            b(kw.contains("LIGHT_FALLOFF")),
        ],
    };
    FamilyMaterial {
        defines: BTreeSet::new(),
        params: bytemuck::bytes_of(&p).to_vec(),
        slots: vec![],
        state: RenderState::from_entry(entry, &SPECTROGRAM_STATE),
    }
}
