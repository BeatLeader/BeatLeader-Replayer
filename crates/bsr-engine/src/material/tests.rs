use super::*;

#[test]
fn destination_independent_blends_fold() {
    use wgpu::{BlendFactor as B, BlendOperation as O};
    let st = |src, dst, src_a, dst_a| RenderState {
        blend: Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: src,
                dst_factor: dst,
                operation: O::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: src_a,
                dst_factor: dst_a,
                operation: O::Add,
            },
        }),
        ..RenderState::OPAQUE
    };
    assert_eq!(
        gpu_blend(Family::SimpleLit, &st(B::One, B::Zero, B::Zero, B::Zero)),
        (None, Some("BLEND_FOLD_A0"))
    );
    assert_eq!(
        gpu_blend(
            Family::SimpleLit,
            &st(B::One, B::Zero, B::SrcAlpha, B::Zero)
        ),
        (None, Some("BLEND_FOLD_A2"))
    );
    assert_eq!(
        gpu_blend(Family::Neon, &st(B::One, B::Zero, B::Zero, B::Zero)),
        (None, Some("BLEND_FOLD_A0"))
    );
    // blends that read the destination stay
    for s in [
        st(B::One, B::One, B::Zero, B::One),
        st(B::One, B::Zero, B::Zero, B::SrcAlpha),
        st(B::SrcAlpha, B::OneMinusSrcAlpha, B::Zero, B::Zero),
    ] {
        assert_eq!(gpu_blend(Family::SimpleLit, &s), (s.blend, None));
    }
    let a0 = st(B::One, B::Zero, B::Zero, B::Zero);
    assert_eq!(gpu_blend(Family::CustomParticles, &a0), (a0.blend, None));
    assert_eq!(
        gpu_blend(Family::SimpleLit, &RenderState::OPAQUE),
        (None, None)
    );
}

#[test]
fn families_read_only_their_frame_bindings() {
    let mut union: std::collections::BTreeMap<String, BTreeSet<u32>> = Default::default();
    let mut most_varyings = (0, String::new());
    for (f, defs) in variant_sets() {
        let d: BTreeSet<String> = defs.iter().map(|s| s.to_string()).collect();
        let src = f.wgsl(&d).unwrap();
        for (_, gv) in naga::front::wgsl::parse_str(&src)
            .unwrap()
            .global_variables
            .iter()
        {
            if let Some(b) = gv.binding.as_ref().filter(|b| b.group == 0) {
                assert!(
                    f.frame_bindings() & (1 << b.binding) != 0,
                    "{f:?} {defs:?} declares frame binding {}, not in its layout",
                    b.binding
                );
            }
        }
        for (stage, entry, locs, builtins) in crate::limits::inter_stage(&src) {
            assert!(
                locs + builtins <= wgpu::Limits::default().max_inter_stage_shader_variables,
                "{f:?} {defs:?} {entry} ({stage:?}): {locs} locations + {builtins} built-ins"
            );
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
                    1 => assert!(
                        binding <= 2 * crate::env::TEXTURE_SLOTS,
                        "{f:?} {defs:?} {entry}: material binding {binding}"
                    ),
                    _ => panic!("{f:?} {defs:?} {entry}: group {group}"),
                }
            }
        }
    }
    for (f, b) in &union {
        println!("{f}: frame bindings read {b:?}");
    }
    println!(
        "most inter-stage variables: {} ({})",
        most_varyings.0, most_varyings.1
    );
}

fn variant_sets() -> Vec<(Family, Vec<&'static str>)> {
    vec![
        (Family::Debug, vec![]),
        (Family::SimpleLit, vec![]),
        (
            Family::SimpleLit,
            vec![
                "SL_EMISSION",
                "SL_EMISSION_WB",
                "SL_SEC_EMISSION_MASK",
                "SL_VERTEX_EMISSION",
                "SL_VE_MULT_ADD",
                "SL_COLOR_BY_FOG",
                "SL_MESH_PACKING",
                "SL_REFLECTION_PROBE",
                "SL_PROBE_BOX",
                "SL_ANTIFLICKER",
                "SL_DIFFUSE_TEX",
                "SL_GROUND_FADE",
            ],
        ),
        (Family::CustomParticles, vec![]),
        (Family::CustomParticles, vec!["CP_PARTICLE"]),
        (Family::CustomParticles, vec!["CP_PARTICLE", "CP_SOFT"]),
        (
            Family::CustomParticles,
            vec!["CP_PARTICLE", "CP_SOFT", "CP_LAYERS", "CP_ALPHA_CLIP"],
        ),
        (Family::CustomParticles, vec!["CP_LAYERS"]),
        (Family::CustomParticles, vec!["CP_ALPHA_CLIP"]),
        (Family::FakeGlow, vec![]),
        (Family::Mirror, vec![]),
        (Family::DepthOnly, vec![]),
        (Family::Neon, vec![]),
        (Family::Neon, vec!["NEON_OPAQUE"]),
        (Family::Sprite3, vec![]),
        (
            Family::Sprite3,
            vec![
                "SPR_ALPHA_WIDTH_SCALE",
                "SPR_SQUARE_BRIGHTNESS",
                "SPR_WHITE_BOOST",
                "SPR_ANGLE_DISAPPEAR",
                "SPR_NOISE_DITHERING",
                "SPR_WORLD_SPACE_FADE",
            ],
        ),
        (Family::Sky, vec![]),
        (Family::PrepassLine, vec![]),
        (Family::Spectrogram, vec![]),
        (
            Family::SimpleLit,
            vec![
                "SL_LIGHTMAP",
                "SL_DIRT_OCCLUSION",
                "SL_DIRT_OCC_SPEC",
                "SL_DIRT_OCC_SEC_UV",
            ],
        ),
        (
            Family::SimpleLit,
            vec![
                "SL_DIRT_OCCLUSION",
                "SL_OCCL_BEFORE_EMISSION",
                "SL_ACES_BEFORE_EMISSIVE",
            ],
        ),
        (
            Family::SimpleLit,
            vec![
                "SL_EMISSION",
                "SL_DISTORTION",
                "SL_DISPLACEMENT",
                "SL_SPECTRO_FLAT",
                "SL_SPH_NORMAL",
            ],
        ),
        (
            Family::SimpleLit,
            vec![
                "SL_DISPLACEMENT",
                "SL_DISPLACEMENT_SPATIAL",
                "SL_DISPLACEMENT_BIDIR",
            ],
        ),
        (
            Family::SimpleLit,
            vec!["SL_DISPLACEMENT", "SL_DISPLACEMENT_SPATIAL"],
        ),
        (Family::Mirror, vec!["MIRROR_LIGHTMAP"]),
        (Family::WaterLit, vec![]),
        (
            Family::WaterLit,
            vec![
                "WL_NORMAL_MAP",
                "WL_DETAIL_NORMAL_MAP",
                "WL_PROBE",
                "WL_PROBE_BOX",
                "WL_PROBE_BOX_OFFSET",
                "WL_FOG",
                "WL_HEIGHT_FOG",
                "WL_DITHER",
                "WL_Z_FADE",
                "WL_LIGHTMAP",
            ],
        ),
        (Family::Clouds, vec![]),
        (Family::Rain, vec![]),
        (Family::UnlitSpectrogram, vec![]),
        (
            Family::CustomParticles,
            vec![
                "CP_DISTORTION",
                "CP_SECONDARY_COLOR",
                "CP_MASK_UV2",
                "CP_MASK2_UV2",
                "CP_CUSTOM_WRAP",
            ],
        ),
        (
            Family::SimpleLit,
            vec![
                "SL_EMISSION",
                "SL_COLOR_ARRAY",
                "SL_REFLECTION_PROBE",
                "SL_RIM_DIM",
                "SL_RIM_DIM_INVERT",
                "SL_RIMLIGHT_LERP",
            ],
        ),
        (
            Family::SimpleLit,
            vec!["SL_REFLECTION_PROBE", "SL_RIM_DIM", "SL_RIMLIGHT_ADDITIVE"],
        ),
        (Family::Glowing, vec![]),
        (Family::Lightning, vec![]),
        (
            Family::CustomParticles,
            vec!["CP_COLOR_ARRAY", "CP_SPECTROGRAM"],
        ),
        (
            Family::CustomParticles,
            vec!["CP_DISPLACEMENT", "CP_SPECTROGRAM_FULL", "CP_CURVE_Z"],
        ),
        (Family::CustomParticles, vec!["CP_DISPLACEMENT"]),
        (
            Family::CustomParticles,
            vec!["CP_FLIPBOOK", "CP_FLIPBOOK_BLEND"],
        ),
        (Family::CustomParticles, vec!["CP_FLIPBOOK"]),
        (
            Family::CustomParticles,
            vec!["CP_FLIPBOOK", "CP_DISSOLVE", "CP_PIXELATE"],
        ),
        (
            Family::SimpleLit,
            vec![
                "SL_MPM",
                "SL_MPM_SMOOTH_A",
                "SL_EMISSION",
                "SL_MPM_EMISSION",
                "SL_EMISSION_WB",
                "SL_EMISSION_ANGLE",
                "SL_DISSOLVE",
                "SL_DISSOLVE_PROGRESS",
                "SL_REFLECTION_PROBE",
                "SL_RIM_DIM",
            ],
        ),
        (Family::SimpleLit, vec!["SL_DISSOLVE"]),
        (
            Family::SimpleLit,
            vec![
                "SL_EMISSION_FLIPBOOK",
                "SL_VERTEX_EMISSION",
                "SL_MESH_PACKING",
                "SL_REFLECTION_PROBE",
            ],
        ),
        (
            Family::SimpleLit,
            vec!["SL_EMISSION_FLIPBOOK", "SL_EMISSION_FLIPBOOK_BLEND"],
        ),
        (
            Family::CustomParticles,
            vec!["CP_DISSOLVE", "CP_MESH_PACKING", "CP_DISPLACEMENT"],
        ),
        (
            Family::CustomParticles,
            vec!["CP_PARTICLE", "CP_DISSOLVE", "CP_SOFT"],
        ),
        (Family::Neon, vec!["NEON_GEOMETRY"]),
        (Family::Neon, vec!["NEON_GEOMETRY", "NEON_OPAQUE"]),
        (Family::Neon, vec!["NEON_MESH", "NEON_OPAQUE"]),
        (Family::CloudsOpaque, vec![]),
        (
            Family::CloudsOpaque,
            vec!["CO_DIFFUSE", "CO_FOG", "CO_DITHER", "CO_WORLD_NOISE"],
        ),
        (
            Family::SimpleLit,
            vec![
                "SL_MPM",
                "SL_MPM_OCCLUSION",
                "SL_MPM_SMOOTH_G",
                "SL_OCCL_DETAIL",
                "SL_OCCL_DETAIL_SEC_UV",
                "SL_OCCL_BEFORE_EMISSION",
                "SL_EMISSION",
                "SL_EM_MASK_UV2",
                "SL_SEC_EMISSION_MASK",
                "SL_SEC_EM_MASK_UV2",
                "SL_REFLECTION_PROBE",
            ],
        ),
        (
            Family::SimpleLit,
            vec![
                "SL_MPM",
                "SL_MPM_SMOOTH_A",
                "SL_EMISSION",
                "SL_MPM_EMISSION",
                "SL_OCCL_DETAIL",
                "SL_DIRT_OCCLUSION",
                "SL_DIRT_OCC_SEC_UV",
            ],
        ),
        (
            Family::SimpleLit,
            vec!["SL_EMISSION", "SL_EMISSION_SEC_UV", "SL_OCCL_DETAIL"],
        ),
        (
            Family::SimpleLit,
            vec![
                "SL_EMISSION",
                "SL_TEX3D_LOOKUP",
                "SL_TEX3D_EMISSION",
                "SL_SPH_NORMAL",
                "SL_DISPLACEMENT",
            ],
        ),
        (
            Family::SimpleLit,
            vec![
                "SL_EMISSION",
                "SL_EMISSION_SDF",
                "SL_EMISSION_GRADIENT",
                "SL_EMISSION_MASK_ADD",
                "SL_SEC_EMISSION_MASK",
                "SL_DISPLACEMENT",
                "SL_DISPLACEMENT_SPATIAL",
                "SL_DISPLACEMENT_BIDIR",
                "SL_VDISP_MASK",
            ],
        ),
        (
            Family::SimpleLit,
            vec![
                "SL_EMISSION",
                "SL_EMISSION_SDF",
                "SL_EMISSION_GRADIENT",
                "SL_DISPLACEMENT",
                "SL_VDISP_MASK_3D",
            ],
        ),
        (
            Family::SimpleLit,
            vec!["SL_EMISSION", "SL_EMISSION_GRADIENT", "SL_DISTORTION"],
        ),
        (
            Family::SimpleLit,
            vec!["SL_FOG_SOFTEN", "SL_DIRT_OCCLUSION"],
        ),
        (
            Family::SimpleLit,
            vec![
                "SL_PARALLAX",
                "SL_PARALLAX_REFL",
                "SL_PARALLAX_IRID",
                "SL_REFLECTION_PROBE",
            ],
        ),
        (
            Family::SimpleLit,
            vec![
                "SL_PARALLAX",
                "SL_PARALLAX_MASK_VCOL",
                "SL_DIRT_OCCLUSION",
                "SL_OCCL_DETAIL",
            ],
        ),
        (Family::Neon, vec!["NEON_WORLD_NOISE"]),
        (
            Family::Neon,
            vec!["NEON_WORLD_NOISE", "NEON_WORLD_NOISE_WARP"],
        ),
        (
            Family::Sprite3,
            vec![
                "SPR_WORLD_NOISE",
                "SPR_WORLD_NOISE_WARP",
                "SPR_WORLD_SPACE_FADE",
            ],
        ),
        (Family::Classic, vec![]),
        // gpu_blend's folded variants
        (Family::SimpleLit, vec!["BLEND_FOLD_A0"]),
        (
            Family::SimpleLit,
            vec!["SL_DISSOLVE", "SL_DISSOLVE_PROGRESS", "BLEND_FOLD_A2"],
        ),
        (Family::WaterLit, vec!["BLEND_FOLD_A0"]),
        (Family::Spectrogram, vec!["BLEND_FOLD_A0"]),
        (Family::Neon, vec!["NEON_OPAQUE", "BLEND_FOLD_A0"]),
        (
            Family::Neon,
            vec!["NEON_MESH", "NEON_OPAQUE", "BLEND_FOLD_A2"],
        ),
    ]
}

#[test]
fn custom_particles_compile_only_what_they_use() {
    let defines = |entry: Value, texture: &str| {
        let defines = custom_particles(&entry, |slot| slot == texture, true).defines;
        ["CP_LAYERS", "CP_ALPHA_CLIP"].map(|d| defines.contains(d))
    };
    let on = |name: &str| serde_json::json!({"params": {name: 1.0}});
    assert_eq!(defines(serde_json::json!({}), ""), [false, false]);
    assert_eq!(defines(on("_EnableMask"), "_MaskTex"), [true, false]);
    assert_eq!(defines(on("_EnableMask2"), "_Mask2Tex"), [true, false]);
    assert_eq!(
        defines(on("_UseColor_Gradient"), "_ColorGradient"),
        [true, false]
    );
    // on without its texture: the parameters turn the layer off
    assert_eq!(defines(on("_EnableMask"), ""), [false, false]);
    let clip = |threshold: f32| serde_json::json!({"keywords": ["_CUTOUTTYPE_ALPHA_CLIP"], "params": {"_CutoutThreshold": threshold}});
    assert_eq!(defines(clip(0.5), ""), [false, true]);
    assert_eq!(defines(clip(0.0), ""), [false, true]);
}

#[test]
fn every_family_compiles() {
    for (f, defs) in variant_sets() {
        let d: BTreeSet<String> = defs.iter().map(|s| s.to_string()).collect();
        let src = f.wgsl(&d).unwrap();
        let module = naga::front::wgsl::parse_str(&src)
            .unwrap_or_else(|e| panic!("{f:?} {defs:?}: {}", e.emit_to_string(&src)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{f:?} {defs:?}: {}", e.emit_to_string(&src)));
    }
    let post = include_str!("../shaders/post.wgsl");
    let module = naga::front::wgsl::parse_str(post)
        .unwrap_or_else(|e| panic!("post: {}", e.emit_to_string(post)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("post: {}", e.emit_to_string(post)));
    // the classic object style's shaders (compiled only when a classic pack loads)
    let common = include_str!("../shaders/objects/common.wgsl");
    let classic: [(&str, &str, &[&str]); 3] = [
        (
            "classic_note",
            include_str!("../shaders/objects/classic_note.wgsl"),
            &[],
        ),
        (
            "classic_note",
            include_str!("../shaders/objects/classic_note.wgsl"),
            &["NOTE_DEBRIS"],
        ),
        (
            "classic_wall",
            include_str!("../shaders/objects/classic_wall.wgsl"),
            &[],
        ),
    ];
    for (name, own, defs) in classic {
        let d: BTreeSet<String> = defs.iter().map(|s| s.to_string()).collect();
        let src = crate::preprocess::preprocess(&format!("{common}\n{own}"), &d).unwrap();
        let module = naga::front::wgsl::parse_str(&src)
            .unwrap_or_else(|e| panic!("{name} {defs:?}: {}", e.emit_to_string(&src)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name} {defs:?}: {}", e.emit_to_string(&src)));
    }
}
