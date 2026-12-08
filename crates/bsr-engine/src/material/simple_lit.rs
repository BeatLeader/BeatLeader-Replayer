use super::*;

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
    // the emission value is the global SDF point field (+ the _SDFNoiseTex atlas, in slot 6 where
    // no packed map is)
    let sdf_emission = on("_EMISSION_TEXTURE_SOURCE_SDF") && !mpm;
    let emission = on("_EMISSIONTEXTURE_SIMPLE")
        && (has_texture("_EmissionTex") || mpm_emission || sdf_emission);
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
            if on("SECONDARY_UVS_EMISSION_MASK")
                && on("EMISSION_MASK")
                && has_texture("_EmissionMask")
            {
                def("SL_EM_MASK_UV2");
            }
            if on("SECONDARY_UVS_EMISSION_MASK2")
                && on("SECONDARY_EMISSION_MASK")
                && has_texture("_SecondaryEmissionMask")
            {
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
    // the emission tint is the renderer's _ColorsArray[round(uv2.x·10 + uv2.y +
    // _ColorsArrayOffset)]
    if emission && on("COLOR_ARRAY") && !engine_ab(AB_SL_COLOR_ARRAY) {
        def("SL_COLOR_ARRAY");
    }
    // the other distortion targets are not ported
    if emission
        && on("DISTORTION_SIMPLE")
        && on("_DISTORTION_TARGET_EMISSIONTEX")
        && has_texture("_DistortionTex")
    {
        def("SL_DISTORTION");
    }
    // the displacement mask takes slot 7 where no detail map is
    if on("_VERTEXMODE_DISPLACEMENT") {
        def("SL_DISPLACEMENT");
        if on("VERTEXDISPLACEMENT_MASK")
            && !(on("OCCLUSION_DETAIL") && has_texture("_DirtDetailTex"))
        {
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
        for (k, d) in [
            ("_PARALLAX_FLEXIBLE_REFLECTED", "SL_PARALLAX_REFL"),
            ("_PARALLAX_MASKING_VERTEX_COLOR", "SL_PARALLAX_MASK_VCOL"),
            ("PARALLAX_IRIDESCENCE", "SL_PARALLAX_IRID"),
        ] {
            if on(k) {
                defines.insert(d.to_string());
            }
        }
    }
    // the gradient LUT takes slot 8 where no parallax map is
    let gradient = emission
        && !parallax
        && on("_EMISSIONCOLORTYPE_GRADIENT")
        && has_texture("_EmissionGradientTex");
    if gradient {
        defines.insert("SL_EMISSION_GRADIENT".to_string());
    }
    if on("OCCLUSION_BEFORE_EMISSION")
        && (defines.contains("SL_DIRT_OCCLUSION") || defines.contains("SL_OCCL_DETAIL"))
    {
        defines.insert("SL_OCCL_BEFORE_EMISSION".to_string());
    }
    let im = param4(entry, "_InputUvMultiplier", [1.0, 1.0, 0.0, 0.0]);
    let add_uv = if on("_SECONDARY_UVS_ADDITIVE_OFFSET") {
        param4(entry, "_AdditiveUVOffset", [0.0; 4])
    } else {
        [0.0; 4]
    };
    let pp = param4(entry, "_PrivatePointLightPosition", [0.0; 4]);
    let box_size = param4(entry, "_ReflectionProbeBoxProjectionSizeOffset", [0.0; 4]);
    let box_pos = param4(
        entry,
        "_ReflectionProbeBoxProjectionPositionOffset",
        [0.0; 4],
    );
    let speed = param4(entry, "_EmissionTexSpeed", [0.0; 4]);
    let mspeed = param4(entry, "_EmissionMaskSpeed", [0.0; 4]);
    let sspeed = param4(entry, "_SecondaryEmissionMaskSpeed", [0.0; 4]);
    let dist_axes = param4(entry, "_DistortionAxes", [1.0, 1.0, 0.0, 0.0]);
    let dist_pan = param4(entry, "_DistortionPanning", [0.0; 4]);
    let disp_axes = param4(entry, "_DisplacementAxisMultiplier", [1.0; 4]);
    let sph_center = param4(entry, "_SphericalNormalOffsetCenter", [0.0; 4]);
    let fog_sup = entry["params"]["_MainEffectFogSuppression"]
        .as_f64()
        .or_else(|| entry["params"]["_EmissionFogSuppression"].as_f64())
        .unwrap_or(0.0) as f32;
    // the pan clock runs without _CUSTOM_TIME_FREEZE
    let live_clock = b((emission || vertex_emission || parallax) && !on("_CUSTOM_TIME_FREEZE"));
    let par_speed = param4(entry, "_ParallaxTexSpeed", [0.0; 4]);
    let (atl6, atl6b) = atlas3d(entry, "_SDFNoiseTex");
    let (atl7, atl7b) = atlas3d(entry, "_VertexDisplacement3DTexture");
    let sdf_off = param4(entry, "_SDFNoiseOffset", [0.0; 4]);
    let sdf_pan = param4(entry, "_SDFNoisePanning", [0.0; 4]);
    let vd_speed = param4(entry, "_VertexDisplacementMaskSpeed", [0.0; 4]);
    let slot6 = if defines.contains("SL_EMISSION_SDF") {
        "_SDFNoiseTex"
    } else {
        "_MetalSmoothnessTex"
    };
    let slot7 = if defines.contains("SL_VDISP_MASK_3D") {
        "_VertexDisplacement3DTexture"
    } else if defines.contains("SL_VDISP_MASK") {
        "_VertexDisplacementMask"
    } else {
        "_DirtDetailTex"
    };
    let slot8 = if defines.contains("SL_EMISSION_GRADIENT") {
        "_EmissionGradientTex"
    } else {
        "_ParallaxMap"
    };
    let irid_axes = param4(entry, "_IridescenceAxesMultiplier", [1.0, 2.0, 3.0, 0.0]);
    let p = SimpleLitParams {
        color: param4(entry, "_Color", [1.0; 4]),
        nominal_diffuse: param4(entry, "_NominalDiffuseLevel", [0.0; 4]),
        ppl_color: param4(entry, "_PrivatePointLightColor", [0.0; 4]),
        ppl_pos: [pp[0], pp[1], pp[2], flag(entry, "_PointLightPositionLocal")],
        diffuse_st: texture_st(entry, "_DiffuseTexture"),
        a: [
            param(entry, "_Metallic", 0.0),
            param(entry, "_Smoothness", 0.0),
            param(entry, "_SpecularIntensity", 1.0),
            param(entry, "_AmbientMinimalValue", 0.0),
        ],
        b: [
            param(entry, "_AmbientMultiplier", 1.0),
            flag(entry, "_EnableDiffuse"),
            flag(entry, "_EnableSpecular"),
            flag(entry, "_EnableLightFalloff"),
        ],
        c: [
            flag(entry, "_PrivatePointLight"),
            param(entry, "_PrivatePointLightIntensity", 1.0),
            im[0],
            im[1],
        ],
        d: [
            param(entry, "_BothSidesDiffuseMultiplier", 1.0),
            param(entry, "_GroundFadeScale", 1.0),
            param(entry, "_GroundFadeOffset", 1.0),
            param(entry, "_FogSoftenOffset", 0.0),
        ],
        e: [
            param(entry, "_ReflectionProbeIntensity", 1.0),
            param(entry, "_ReflectionProbeGrayscale", 0.0),
            param(entry, "_ColoredMetalMultiplier", 0.0),
            param(entry, "_WhiteOffset", 0.0),
        ],
        f: [
            box_size[0],
            box_size[1],
            box_size[2],
            param(entry, "_AntiflickerStrength", 0.0),
        ],
        g: [
            box_pos[0],
            box_pos[1],
            box_pos[2],
            param(entry, "_AntiflickerDistanceScale", 0.0),
        ],
        h: [
            param(entry, "_AntiflickerDistanceOffset", 0.0),
            param(entry, "_OcclusionIntensity", 1.0),
            param(entry, "_OcclusionDetailIntensity", 0.0),
            param(entry, "_FogSoften", 1.0),
        ],
        fog: [
            param(entry, "_FogScale", 1.0),
            param(entry, "_FogStartOffset", 0.0),
            flag(entry, "_EnableHeightFog"),
            b(on("FOG")),
        ],
        fog2: [
            param(entry, "_FogHeightScale", 1.0),
            param(entry, "_FogHeightOffset", 0.0),
            b(on("NOISE_DITHERING") || param(entry, "_EnableNoiseDithering", 0.0) != 0.0),
            live_clock,
        ],
        em_tex_color: param4(entry, "_EmissionTexColor", [1.0; 4]),
        em_tex_st: texture_st(entry, "_EmissionTex"),
        em_mask_st: texture_st(entry, "_EmissionMask"),
        em_speed: [speed[0], speed[1], mspeed[0], mspeed[1]],
        em_a: [
            param(entry, "_EmissionBrightness", 1.0),
            param(entry, "_EmissionMaskIntensity", 1.0),
            param(entry, "_EmissionTexBloomIntensity", 1.0),
            param(entry, "_EmissionTexWhiteboostMultiplier", 1.0),
        ],
        em_b: [
            fog_sup,
            param(entry, "_TimeOffset", 0.0),
            b(on("EMISSION_MASK") && has_texture("_EmissionMask")),
            param(entry, "_SecondaryEmissionMaskIntensity", 1.0),
        ],
        em_color: param4(entry, "_EmissionColor", [1.0; 4]),
        em_v: [
            param(entry, "_EmissionThreshold", 0.0),
            param(entry, "_EmissionStrength", 1.0),
            param(entry, "_EmissionBloomIntensity", 1.0),
            b(on("_VERTEX_WHITEBOOSTTYPE_ALWAYS")),
        ],
        em_sec_st: texture_st(entry, "_SecondaryEmissionMask"),
        em_sec_speed: [sspeed[0], sspeed[1], 0.0, 0.0],
        color_fog: [
            param(entry, "_ColorFogMultiplier", 1.0),
            if on("FOG_COLOR_HIGHLIGHT") {
                param(entry, "_ColorFogHighlightMultiplier", 0.0)
            } else {
                0.0
            },
            param(entry, "_ColorFogInfluence", 1.0),
            param(entry, "_ColorFogMax", 1.0),
        ],
        dirt_st: texture_st(entry, "_DirtTex"),
        dist_st: texture_st(entry, "_DistortionTex"),
        dist: [dist_axes[0], dist_axes[1], dist_pan[0], dist_pan[1]],
        disp: [
            disp_axes[0],
            disp_axes[1],
            disp_axes[2],
            param(entry, "_DisplacementStrength", 0.0),
        ],
        disp2: [
            param(entry, "_DistortionStrength", 0.0),
            param(entry, "_SpectrogramData", 0.0),
            param(entry, "_SphericalNormalOffsetIntensity", 0.0),
            0.0,
        ],
        sph: [sph_center[0], sph_center[1], sph_center[2], 0.0],
        mpm_st: texture_st(entry, "_MetalSmoothnessTex"),
        dd_st: texture_st(entry, "_DirtDetailTex"),
        sec_uv: [add_uv[0], add_uv[1], 0.0, 0.0],
        par_st: texture_st(entry, "_ParallaxMap"),
        par_a: [
            par_speed[0],
            par_speed[1],
            param(entry, "_Layers", 3.0).min(8.0),
            param(entry, "_StartOffset", 0.0),
        ],
        par_b: [
            param(entry, "_OffsetStep", 0.0),
            param(entry, "_ParallaxIntensity", 1.0),
            param(entry, "_ParallaxIntensity_Step", 0.0),
            param(entry, "_IridescenceTiling", 0.25),
        ],
        par_color: param4(entry, "_ParallaxColor", [1.0; 4]),
        irid: [
            irid_axes[0],
            irid_axes[1],
            irid_axes[2],
            param(entry, "_IridescenceColorInfluence", 0.0),
        ],
        lk_a: [
            param(entry, "_LookupMaxScale", 1.0),
            param(entry, "_LookupRotationMultiplier", 0.0),
            param(entry, "_LookupRadialDisplacementScale", 1.0),
            param(entry, "_LookupXYZDisplacementScale", 0.0),
        ],
        lk_b: [
            param(entry, "_LookupEmissiveModulationStrength", 1.0),
            0.0,
            0.0,
            0.0,
        ],
        lk_scale_map: param4(entry, "_LookupScaleMapping", [0.0; 4]),
        lk_rot_map: param4(entry, "_LookupRotationMapping", [0.0; 4]),
        lk_radial_map: param4(entry, "_LookupRadialDisplacementMapping", [0.0; 4]),
        lk_x_map: param4(entry, "_LookupXDisplacementMapping", [0.0; 4]),
        lk_y_map: param4(entry, "_LookupYDisplacementMapping", [0.0; 4]),
        lk_z_map: param4(entry, "_LookupZDisplacementMapping", [0.0; 4]),
        lk_emis_map: param4(entry, "_LookupEmissiveMapping", [0.0; 4]),
        sdf_a: [
            param(entry, "_SDFPointIntensity", 1.0),
            param(entry, "_SDFNegativeIntensity", 0.5),
            param(entry, "_SDFNoiseIntensity", 0.0),
            param(entry, "_SDFNoiseScale", 0.0),
        ],
        sdf_off: [sdf_off[0], sdf_off[1], sdf_off[2], 0.0],
        sdf_pan: [sdf_pan[0], sdf_pan[1], sdf_pan[2], 0.0],
        atl6,
        atl6b,
        atl7,
        atl7b,
        grad: [
            param(entry, "_EmissionGradientPanningSpeed", 0.0),
            param(entry, "_EmissionGradientPosition", 0.0),
            param(entry, "_EmissionGradientIntensity", 1.0),
            0.0,
        ],
        grad_st: texture_st(entry, "_EmissionGradientTex"),
        vd: [
            param(entry, "_VertexDisplacementMaskMultiplier", 1.0),
            param(entry, "_VertexDisplacementMaskOffset", 0.0),
            param(entry, "_VertexDisplacement3DTexScale", 1.0),
            0.0,
        ],
        vd_st: texture_st(entry, "_VertexDisplacementMask"),
        vd_speed: [vd_speed[0], vd_speed[1], 0.0, 0.0],
        vd3_off: param4(entry, "_VertexDisplacement3DTexOffset", [0.0; 4]),
        vd3_pan: param4(entry, "_VertexDisplacement3DTexPanning", [0.0; 4]),
        rim: [
            param(entry, "_RimOffset", 0.0),
            param(entry, "_RimScale", 1.0),
            param(entry, "_RimCameraDistanceOffset", 0.0),
            param(entry, "_RimCameraDistanceScale", 0.0),
        ],
        rim2: [
            param(entry, "_RimDarkening", 0.0),
            param(entry, "_RimSmoothness", 0.0),
            0.0,
            0.0,
        ],
        rim_light: param4(entry, "_RimLightColor", [1.0; 4]),
        rim_light2: [
            param(entry, "_RimLightIntensity", 1.0),
            param(entry, "_RimLightEdgeStart", 0.0),
            param(entry, "_RimLightBloomIntensity", 0.0),
            0.0,
        ],
        dissolve: {
            let a = param4(entry, "_DissolveAxisVector", [0.0, 1.0, 0.0, 0.0]);
            [a[0], a[1], a[2], param(entry, "_DissolveOffset", 0.0)]
        },
        dissolve2: [
            param(entry, "_DissolveStartValue", 0.0),
            param(entry, "_DissolveEndValue", 0.0),
            param(entry, "_DissolveProgress", 0.0),
            param(entry, "_InvertDissolve", 0.0),
        ],
        dissolve_color: {
            let c = param4(entry, "_DissolveColor", [1.0; 4]);
            [
                c[0],
                c[1],
                c[2],
                if on("DISSOLVE_COLOR") { c[3] } else { 0.0 },
            ]
        },
        dissolve3: [
            param(entry, "_DissolveColorIntensity", 1.0),
            param(entry, "_CutColorFalloff", 1.0),
            param(entry, "_CutColorBacksideFalloff", 1.0),
            dissolve_space(on),
        ],
        em_angle: [param(entry, "_ThresholdAngle", 1.0), 0.0, 0.0, 0.0],
        flipbook: [
            param(entry, "_FlipbookColumns", 1.0).max(1.0),
            param(entry, "_FlipbookRows", 1.0).max(1.0),
            param(entry, "_FlipbookNonloopableFrames", 0.0),
            param(entry, "_FlipbookSpeed", 1.0),
        ],
        flipbook2: [param(entry, "_StartTime", 0.0), 0.0, 0.0, 0.0],
    };
    // a tile sheet of four sub-frames per tile on the song clock (FLIPBOOK_BLENDING_OFF: one
    // channel)
    if on("_EMISSIONTEXTURE_FLIPBOOK") && has_texture("_EmissionTex") && !engine_ab(AB_SL_FLIPBOOK)
    {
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
        slots: vec![
            "_DiffuseTexture",
            "_EmissionTex",
            "_EmissionMask",
            "_SecondaryEmissionMask",
            "_DirtTex",
            "_DistortionTex",
            slot6,
            slot7,
            slot8,
        ],
        state: RenderState::from_entry(entry, &SIMPLE_LIT_STATE),
    }
}
