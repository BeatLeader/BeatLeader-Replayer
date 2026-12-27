use super::*;
use bsr_vivify::pack::TextureFormat;
use dxbc::{FoldedTextures, TextureShape, TextureShapes};

const TEXTURES: u32 = 17;

fn many_textures() -> (Vec<u8>, Params) {
    many_textures_with(&[])
}

fn many_textures_with(extra: &[u32]) -> (Vec<u8>, Params) {
    let sampler = vec![(SAMPLER << 12) | (1 << 20), 0];
    let mut ps = Vec::new();
    ps.extend(inst(90, 0, std::slice::from_ref(&sampler)));
    for t in 0..TEXTURES {
        ps.extend(inst(
            88,
            3,
            &[vec![(RESOURCE << 12) | (1 << 20), t], vec![0x5555]],
        ));
    }
    ps.extend(inst(98, 2, &[masked(INPUT, 1, 0x3)]));
    ps.extend(inst(101, 0, &[masked(OUTPUT, 0, 0xf)]));
    ps.extend(inst(104, 0, &[vec![2]]));
    ps.extend(inst(54, 0, &[masked(TEMP, 1, 0xf), imm4([0.0; 4])]));
    for t in 0..TEXTURES {
        ps.extend(inst(
            69,
            0,
            &[
                masked(TEMP, 0, 0xf),
                swizzled(INPUT, 1, 0x04),
                swizzled(RESOURCE, t, XYZW),
                sampler.clone(),
            ],
        ));
        ps.extend(inst(
            0,
            0,
            &[
                masked(TEMP, 1, 0xf),
                swizzled(TEMP, 1, XYZW),
                swizzled(TEMP, 0, XYZW),
            ],
        ));
    }
    ps.extend_from_slice(extra);
    ps.extend(inst(
        54,
        0,
        &[masked(OUTPUT, 0, 0xf), swizzled(TEMP, 1, XYZW)],
    ));
    ps.extend(inst(62, 0, &[]));
    let ps = container(&[
        (
            b"ISGN",
            signature(&[
                ("SV_POSITION", 0, 1, 3, 0, 0xf),
                ("TEXCOORD", 0, 0, 3, 1, 0x3),
            ]),
        ),
        (b"OSGN", signature(&[("SV_Target", 0, 64, 3, 0, 0xf)])),
        (b"SHDR", program(0, &ps)),
    ]);
    let pp = Params {
        textures: (0..TEXTURES)
            .map(|t| TextureParam {
                name: format!("_Tex{t}"),
                slot: t,
                sampler: (t == 0).then_some(0),
                dim: 2,
                multisampled: false,
            })
            .collect(),
        ..Default::default()
    };
    (ps, pp)
}

fn no_shapes() -> TextureShapes {
    TextureShapes::new()
}

fn shape(width: u32, wrap_u: i64) -> TextureShape {
    TextureShape {
        width,
        height: 1024,
        mips: 1,
        format: TextureFormat::Bc3,
        srgb: true,
        filter: 1,
        wrap: [wrap_u, 1],
        aniso: 1,
    }
}

fn shapes(names: &[(u32, TextureShape)]) -> TextureShapes {
    names
        .iter()
        .map(|(t, s)| (format!("_Tex{t}"), s.clone()))
        .collect()
}

fn folds(names: &[(u32, f32)]) -> FoldedTextures {
    names
        .iter()
        .map(|&(t, v)| (format!("_Tex{t}"), [v; 4]))
        .collect()
}

#[test]
fn over_the_texture_limit_without_folds() {
    let (vs, _, vp, _) = pair();
    let (ps, pp) = many_textures();
    let e = dxbc::convert_dxbc(&vs, &ps, &vp, &pp).unwrap_err();
    assert!(dxbc::is_link_error(&e), "{e}");
    assert!(e.message.contains("17 textures"), "{e}");
}

#[test]
fn unset_textures_sample_as_their_defaults() {
    let (vs, _, vp, _) = pair();
    let (ps, pp) = many_textures();
    let (c, applied) = dxbc::convert_dxbc_folding(
        &vs,
        &ps,
        &vp,
        &pp,
        &folds(&[(5, 1.0), (6, 0.25)]),
        &no_shapes(),
    )
    .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    assert_eq!(applied.keys().collect::<Vec<_>>(), ["_Tex5", "_Tex6"]);
    let names: Vec<&str> = c
        .reflection
        .textures
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(names.len(), 15);
    assert!(!names.contains(&"_Tex5") && !names.contains(&"_Tex6"));
    let f = &c.fragment_wgsl;
    assert!(f.contains("vec4<f32>(1.0f, 1.0f, 1.0f, 1.0f).xyzw"), "{f}");
    assert!(
        f.contains("vec4<f32>(0.25f, 0.25f, 0.25f, 0.25f).xyzw"),
        "{f}"
    );
    assert!(!f.contains("var t5:") && !f.contains("var t6:"), "{f}");
}

#[test]
fn a_folded_textures_sampler_state_stays_bound_while_used() {
    let (vs, _, vp, _) = pair();
    let (ps, pp) = many_textures();
    let e = dxbc::convert_dxbc_folding(&vs, &ps, &vp, &pp, &folds(&[(0, 1.0)]), &no_shapes())
        .unwrap_err();
    assert!(e.message.contains("17 textures"), "{e}");
    let (c, applied) = dxbc::convert_dxbc_folding(
        &vs,
        &ps,
        &vp,
        &pp,
        &folds(&[(0, 1.0), (1, 1.0)]),
        &no_shapes(),
    )
    .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    assert_eq!(applied.keys().collect::<Vec<_>>(), ["_Tex1"]);
    assert!(c.reflection.textures.iter().any(|t| t.name == "_Tex0"));
}

#[test]
fn programs_in_the_limits_fold_nothing() {
    let (vs, ps, vp, pp) = pair();
    let mut f = FoldedTextures::new();
    f.insert("_MainTex".into(), [1.0; 4]);
    let (c, applied) = dxbc::convert_dxbc_folding(&vs, &ps, &vp, &pp, &f, &no_shapes()).unwrap();
    assert!(applied.is_empty());
    assert_eq!(c.reflection.textures[0].name, "_MainTex");
}

#[test]
fn same_shape_textures_share_one_array_over_the_limit() {
    let (vs, _, vp, _) = pair();
    let (ps, pp) = many_textures();
    let same: Vec<(u32, TextureShape)> = (1..TEXTURES).map(|t| (t, shape(1024, 1))).collect();
    let (c, applied) = dxbc::convert_dxbc_folding(&vs, &ps, &vp, &pp, &no_folds(), &shapes(&same))
        .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    assert!(applied.is_empty());
    let t = &c.reflection.textures;
    assert_eq!(t.len(), 2);
    assert_eq!((t[0].name.as_str(), t[0].layers.len()), ("_Tex0", 0));
    let layers: Vec<String> = (1..TEXTURES).map(|t| format!("_Tex{t}")).collect();
    assert_eq!(t[1].layers, layers);
    assert_eq!(t[1].name, "_Tex1");
    assert_eq!(t[1].dim, TextureDimension::D2Array);
    let b = t[1].texture_binding;
    let f = &c.fragment_wgsl;
    assert_eq!(f.matches("texture_2d_array<f32>").count(), 1, "{f}");
    assert!(
        f.contains(&format!("var tb{b}: texture_2d_array<f32>;")),
        "{f}"
    );
    assert!(f.contains(&format!("textureSample(tb{b}, s0, ")), "{f}");
    assert!(f.contains(", 0i)") && f.contains(", 15i)"), "{f}");
    assert!(!f.contains("var t5:"), "{f}");
}

#[test]
fn a_grouped_textures_sampler_is_the_arrays() {
    let (vs, _, vp, _) = pair();
    let (ps, pp) = many_textures();
    let all: Vec<(u32, TextureShape)> = (0..TEXTURES).map(|t| (t, shape(1024, 1))).collect();
    let (c, _) = dxbc::convert_dxbc_folding(&vs, &ps, &vp, &pp, &no_folds(), &shapes(&all))
        .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    let t = &c.reflection.textures;
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].layers.len(), TEXTURES as usize);
    assert!(c.reflection.samplers.is_empty());
    let f = &c.fragment_wgsl;
    let (tb, sb) = (t[0].texture_binding, t[0].sampler_binding);
    assert!(
        f.contains(&format!("@binding({sb}) var s0: sampler;")),
        "{f}"
    );
    assert!(f.contains(&format!("textureSample(tb{tb}, s0, ")), "{f}");
}

#[test]
fn shapes_must_match_exactly() {
    let (vs, _, vp, _) = pair();
    let (ps, pp) = many_textures();
    let mut mixed: Vec<(u32, TextureShape)> = Vec::new();
    for t in 0..TEXTURES {
        mixed.push((t, shape(1024 + 4 * t, 1)));
    }
    let e =
        dxbc::convert_dxbc_folding(&vs, &ps, &vp, &pp, &no_folds(), &shapes(&mixed)).unwrap_err();
    assert!(e.message.contains("17 textures"), "{e}");
    let wraps: Vec<(u32, TextureShape)> = (0..TEXTURES)
        .map(|t| (t, shape(1024, (t % 2) as i64)))
        .collect();
    let (c, _) = dxbc::convert_dxbc_folding(&vs, &ps, &vp, &pp, &no_folds(), &shapes(&wraps))
        .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    let sizes: Vec<usize> = c
        .reflection
        .textures
        .iter()
        .map(|t| t.layers.len())
        .collect();
    assert_eq!(sizes, [9, 8]);
}

#[test]
fn programs_in_the_limits_take_no_arrays() {
    let (vs, ps, vp, pp) = pair();
    let mut s = TextureShapes::new();
    s.insert("_MainTex".into(), shape(1024, 1));
    let (c, _) = dxbc::convert_dxbc_folding(&vs, &ps, &vp, &pp, &no_folds(), &s).unwrap();
    assert!(c.reflection.textures.iter().all(|t| t.layers.is_empty()));
    let plain = dxbc::convert_dxbc(&vs, &ps, &vp, &pp).unwrap();
    assert_eq!(c.fragment_wgsl, plain.fragment_wgsl);
    assert_eq!(c.vertex_wgsl, plain.vertex_wgsl);
}

#[test]
fn array_layers_load_and_query_sizes() {
    let (vs, _, vp, _) = pair();
    let mut extra = Vec::new();
    extra.extend(inst(54, 0, &[masked(TEMP, 0, 0xf), imm4([0.0; 4])]));
    extra.extend(inst(
        45,
        0,
        &[
            masked(TEMP, 0, 0xf),
            swizzled(TEMP, 0, XYZW),
            swizzled(RESOURCE, 3, XYZW),
        ],
    ));
    extra.extend(inst(
        61,
        0,
        &[
            masked(TEMP, 0, 0xf),
            vec![1 | (IMM32 << 12), 0],
            swizzled(RESOURCE, 4, XYZW),
        ],
    ));
    let (ps, pp) = many_textures_with(&extra);
    let same: Vec<(u32, TextureShape)> = (1..TEXTURES).map(|t| (t, shape(1024, 1))).collect();
    let (c, _) = dxbc::convert_dxbc_folding(&vs, &ps, &vp, &pp, &no_folds(), &shapes(&same))
        .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    let b = c.reflection.textures[1].texture_binding;
    let f = &c.fragment_wgsl;
    assert!(f.contains(&format!("textureLoad(tb{b}, ")), "{f}");
    assert!(f.contains(", 2i, "), "{f}");
    assert!(f.contains(&format!("textureDimensions(tb{b}, ")), "{f}");
}

fn no_folds() -> FoldedTextures {
    FoldedTextures::new()
}
