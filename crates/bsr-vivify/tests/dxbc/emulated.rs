use super::*;

fn geometry_program(prim: u32) -> Vec<u8> {
    geometry_program_declaring(prim, &[])
}

fn geometry_program_declaring(prim: u32, decls: &[u32]) -> Vec<u8> {
    let vin = |k: u32, r: u32| vec![2 | (1 << 2) | (XYZW << 4) | (INPUT << 12) | (2 << 20), k, r];
    let vdecl = |r: u32, mask: u32| vec![2 | (mask << 4) | (INPUT << 12) | (2 << 20), prim, r];
    let mut gs = decls.to_vec();
    gs.extend(inst(93, prim, &[]));
    gs.extend(inst(92, 5, &[]));
    gs.extend(inst(97, 0, &[vdecl(0, 0xf), vec![1]]));
    gs.extend(inst(95, 0, &[vdecl(1, 0x3)]));
    gs.extend(inst(103, 0, &[masked(OUTPUT, 0, 0xf), vec![1]]));
    gs.extend(inst(101, 0, &[masked(OUTPUT, 1, 0x3)]));
    gs.extend(inst(94, 0, &[vec![3]]));
    for k in 0..3 {
        let k = if prim == 3 { k } else { 0 };
        gs.extend(inst(54, 0, &[masked(OUTPUT, 0, 0xf), vin(k, 0)]));
        gs.extend(inst(54, 0, &[masked(OUTPUT, 1, 0x3), vin(k, 1)]));
        gs.extend(inst(19, 0, &[]));
    }
    gs.extend(inst(9, 0, &[]));
    gs.extend(inst(62, 0, &[]));
    let sig = signature(&[
        ("SV_POSITION", 0, 1, 3, 0, 0xf),
        ("TEXCOORD", 0, 0, 3, 1, 0x3),
    ]);
    container(&[
        (b"ISGN", sig.clone()),
        (b"OSGN", sig),
        (b"SHDR", program(2, &gs)),
    ])
}

fn hull_program() -> Vec<u8> {
    let mut hs = Vec::new();
    hs.extend(inst(113, 0, &[]));
    hs.extend(inst(147, 3, &[]));
    hs.extend(inst(148, 3, &[]));
    hs.extend(inst(149, 2, &[]));
    hs.extend(inst(150, 1, &[]));
    hs.extend(inst(151, 3, &[]));
    hs.extend(inst(89, 0, &[cb(0, 1)]));
    hs.extend(inst(115, 0, &[]));
    hs.extend(inst(153, 0, &[vec![3]]));
    hs.extend(inst(95, 0, &[vec![1 | (23 << 12)]]));
    for k in 0..3 {
        hs.extend(inst(103, 0, &[masked(OUTPUT, k, 0x1), vec![17 + k]]));
    }
    hs.extend(inst(104, 0, &[vec![1]]));
    hs.extend(inst(91, 0, &[masked(OUTPUT, 0, 0x1), vec![3]]));
    hs.extend(inst(54, 0, &[masked(TEMP, 0, 0x1), vec![1 | (23 << 12)]]));
    let rel_out = vec![
        2 | (1 << 4) | (OUTPUT << 12) | (1 << 20) | (3 << 22),
        0,
        2 | (2 << 2) | (TEMP << 12) | (1 << 20),
        0,
    ];
    hs.extend(inst(54, 0, &[rel_out, cb(0, 0)]));
    hs.extend(inst(62, 0, &[]));
    hs.extend(inst(115, 0, &[]));
    hs.extend(inst(103, 0, &[masked(OUTPUT, 3, 0x1), vec![20]]));
    hs.extend(inst(54, 0, &[masked(OUTPUT, 3, 0x1), cb(0, 0)]));
    hs.extend(inst(62, 0, &[]));
    let sig = signature(&[
        ("SV_POSITION", 0, 1, 3, 0, 0xf),
        ("TEXCOORD", 0, 0, 3, 1, 0x3),
    ]);
    container(&[
        (b"ISGN", sig.clone()),
        (b"OSGN", sig),
        (b"SHDR", program(3, &hs)),
    ])
}

fn domain_program() -> Vec<u8> {
    let icp =
        |k: u32, r: u32, swz: u32| vec![2 | (1 << 2) | (swz << 4) | (25 << 12) | (2 << 20), k, r];
    let dom = |c: u32| vec![2 | (1 << 2) | ((c * 0x55) << 4) | (28 << 12)];
    let mut ds = Vec::new();
    ds.extend(inst(147, 3, &[]));
    ds.extend(inst(149, 2, &[]));
    ds.extend(inst(95, 0, &[vec![2 | (7 << 4) | (28 << 12)]]));
    ds.extend(inst(
        95,
        0,
        &[vec![2 | (0xf << 4) | (25 << 12) | (2 << 20), 3, 0]],
    ));
    ds.extend(inst(
        95,
        0,
        &[vec![2 | (0x3 << 4) | (25 << 12) | (2 << 20), 3, 1]],
    ));
    ds.extend(inst(103, 0, &[masked(OUTPUT, 0, 0xf), vec![1]]));
    ds.extend(inst(101, 0, &[masked(OUTPUT, 1, 0x3)]));
    ds.extend(inst(104, 0, &[vec![1]]));
    ds.extend(inst(
        56,
        0,
        &[masked(TEMP, 0, 0xf), dom(1), icp(1, 0, XYZW)],
    ));
    ds.extend(inst(
        50,
        0,
        &[
            masked(TEMP, 0, 0xf),
            icp(0, 0, XYZW),
            dom(0),
            swizzled(TEMP, 0, XYZW),
        ],
    ));
    ds.extend(inst(
        50,
        0,
        &[
            masked(OUTPUT, 0, 0xf),
            icp(2, 0, XYZW),
            dom(2),
            swizzled(TEMP, 0, XYZW),
        ],
    ));
    ds.extend(inst(54, 0, &[masked(OUTPUT, 1, 0x3), icp(0, 1, 0x04)]));
    ds.extend(inst(62, 0, &[]));
    let sig = signature(&[
        ("SV_POSITION", 0, 1, 3, 0, 0xf),
        ("TEXCOORD", 0, 0, 3, 1, 0x3),
    ]);
    container(&[
        (b"ISGN", sig.clone()),
        (b"OSGN", sig),
        (b"SHDR", program(4, &ds)),
    ])
}

#[test]
fn tessellation_program_is_emulated() {
    let (vs, ps, vp, pp) = pair();
    let hp = Params {
        cbuffers: vec![CBufferParam {
            name: "$Globals".into(),
            slot: 0,
            size: 16,
            members: vec![Member {
                name: "_TessellationUniform".into(),
                offset: 0,
                kind: 'f',
                components: 1,
                count: 1,
                stride: 0,
            }],
        }],
        ..Default::default()
    };
    let c = dxbc::convert_dxbc_tess(
        &vs,
        &hull_program(),
        &domain_program(),
        None,
        &ps,
        &vp,
        &hp,
        &Params::default(),
        None,
        &pp,
    )
    .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    let g = c.reflection.geometry.expect("geometry");
    let t = g.tess.expect("tess");
    assert_eq!(
        (
            g.primitive_vertices,
            g.vertices_per_triangle,
            g.record_words
        ),
        (3, 3, 1 + 3 + 3 * 8)
    );
    assert_eq!(
        (t.patch_words, t.header_words),
        (3 * 2 * 4 + 4 * 4, dxbc::TESS_HEADER_WORDS)
    );
    let k = &c.compute_wgsl;
    for part in ["fn count(", "fn scan(", "fn emit(", "fn ts_run()", "hs_pc[(hs_r0.xxxx).x].x", "hs_phase0();", "hs_phase1();", "hs_iid = c;", "ts_setup(vec3<f32>(bitcast<f32>(hs_pc[0].x), bitcast<f32>(hs_pc[1].x), bitcast<f32>(hs_pc[2].x)), bitcast<f32>(hs_pc[3].x), 1u, 64.0f)", "hs_ocp[c][1] = hs_icp[c][1];", "ds_dom = bitcast<vec4<u32>>(vec4<f32>(c, 0.0f));", "gout[gs_rec + 1u + 2u] = 2u;"] {
        assert!(k.contains(part), "{part}\n{k}");
    }
    for part in [
        "fn ts_visible() -> bool",
        "return gs_en >= 3u;",
        "n = ts_count();",
        "if (!ts_visible()) {",
        "gout[8] = min(acc, gout[3]) * 3u;",
        "gout[9] = 1u;",
        "gout[ts_base + s * 28u] = 0u;",
    ] {
        assert!(k.contains(part), "{part}\n{k}");
    }
    assert!(!k.contains("ts_counting = true;"), "{k}");
    assert_eq!(dxbc::TESS_HEADER_WORDS, 12);
    let v = &c.vertex_wgsl;
    assert!(
        v.contains("if (tri >= gout[4])")
            && v.contains("let rec = 12u + 2u * p + p * 40u + tri * 28u;")
            && !v.contains("gvb"),
        "{v}"
    );
    let c3 = dxbc::convert_dxbc_tess(
        &vs,
        &hull_program(),
        &domain_program(),
        Some(&geometry_program(3)),
        &ps,
        &vp,
        &hp,
        &Params::default(),
        Some(&Params::default()),
        &pp,
    )
    .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    assert!(
        c3.compute_wgsl.contains("gs_vin[2][1] = ds_o1;")
            && c3.compute_wgsl.contains("gs_vmain();"),
        "{}",
        c3.compute_wgsl
    );
    assert!(
        c3.compute_wgsl.contains("n = ts_count();")
            && !c3.compute_wgsl.contains("ts_counting = true;"),
        "{}",
        c3.compute_wgsl
    );
    let c1 = dxbc::convert_dxbc_tess(
        &vs,
        &hull_program(),
        &domain_program(),
        Some(&geometry_program(1)),
        &ps,
        &vp,
        &hp,
        &Params::default(),
        Some(&Params::default()),
        &pp,
    )
    .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    assert!(
        c1.compute_wgsl
            .contains("var<private> gs_vin: array<array<vec4<u32>, 2>, 1>;")
            && !c1.compute_wgsl.contains("gs_vin[1]"),
        "{}",
        c1.compute_wgsl
    );
}

#[test]
fn geometry_program_is_emulated() {
    let (vs, ps, vp, pp) = pair();
    let c =
        dxbc::convert_dxbc_geometry(&vs, &geometry_program(3), &ps, &vp, &Params::default(), &pp)
            .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    let g = c.reflection.geometry.expect("geometry");
    assert_eq!(
        (g.vertices_per_triangle, g.vertex_binding, g.index_binding),
        (
            3,
            dxbc::GEOMETRY_VERTEX_BINDING,
            dxbc::GEOMETRY_INDEX_BINDING
        )
    );
    assert_eq!(
        (g.out_binding, g.draw_binding, g.primitive_vertices),
        (dxbc::GEOMETRY_OUT_BINDING, dxbc::GEOMETRY_DRAW_BINDING, 3)
    );
    assert_eq!(g.record_words, 1 + 3 + 3 * 8);
    assert!(c.reflection.inputs.is_empty());
    let k = &c.compute_wgsl;
    assert!(
        k.contains("@compute @workgroup_size(64)")
            && k.contains("var<storage, read> gvb: array<f32>;")
            && k.contains("var<storage, read_write> gout: array<u32>;"),
        "{k}"
    );
    assert!(
        k.contains("gs_emit();") && k.contains("gs_cut();") && k.contains("gs_vin[i][1] = vs_o1;"),
        "{k}"
    );
    assert!(
        k.contains("gib[first + t * 3u + i]") && k.contains("gs_rec = 4u + t * 28u;"),
        "{k}"
    );
    let v = &c.vertex_wgsl;
    assert!(
        v.contains("var<storage, read> gout: array<u32>;")
            && !v.contains("gvb")
            && !v.contains("vs_vmain"),
        "{v}"
    );
    assert!(
        v.contains("@location(1) l1: vec4<f32>")
            && v.contains("out.l1 = bitcast<vec4<f32>>(gs_rv(vo + 4u));"),
        "{v}"
    );
}

#[test]
fn point_geometry_program_is_emulated() {
    let (vs, ps, vp, pp) = pair();
    let c =
        dxbc::convert_dxbc_geometry(&vs, &geometry_program(1), &ps, &vp, &Params::default(), &pp)
            .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    let g = c.reflection.geometry.expect("geometry");
    assert_eq!(
        (g.primitive_vertices, g.vertices_per_triangle, g.inline),
        (1, 3, true)
    );
    assert!(c.compute_wgsl.is_empty());
    let v = &c.vertex_wgsl;
    assert!(
        v.contains("var<private> gs_vin: array<array<vec4<u32>, 2>, 1>;")
            && v.contains("gib[first + t * 1u + i]"),
        "{v}"
    );
    assert!(
        v.contains("var<storage, read> gvb: array<f32>;")
            && v.contains("@binding(93) var<storage, read> gout: array<u32>;")
            && !v.contains("read_write"),
        "{v}"
    );
    assert!(
        v.contains("gs_ring[r][1] = gs_o1;")
            && v.contains("out.l1 = bitcast<vec4<f32>>(gs_pick[1u]);")
            && v.contains("let t = vid / 3u;"),
        "{v}"
    );
}

#[test]
fn geometry_program_textures() {
    let (vs, ps, vp, pp) = pair();
    let decl = |dim: u32| {
        inst(
            88,
            dim,
            &[vec![(RESOURCE << 12) | (1 << 20), 0], vec![0x5555]],
        )
    };
    let gp = Params {
        textures: vec![TextureParam {
            name: "_Volume".into(),
            slot: 0,
            sampler: None,
            dim: 2,
            multisampled: false,
        }],
        ..Default::default()
    };
    let e = dxbc::convert_dxbc_geometry(
        &vs,
        &geometry_program_declaring(3, &decl(5)),
        &ps,
        &vp,
        &gp,
        &pp,
    )
    .unwrap_err();
    assert!(
        e.message
            .contains("t0 (_Volume): declared D3, Unity's parameter D2"),
        "{e}"
    );
    let c = dxbc::convert_dxbc_geometry(
        &vs,
        &geometry_program_declaring(3, &decl(4)),
        &ps,
        &vp,
        &gp,
        &pp,
    )
    .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    assert!(
        c.compute_wgsl.contains("texture_multisampled_2d<f32>"),
        "{}",
        c.compute_wgsl
    );
}

#[test]
fn triangle_geometry_program_keeps_the_prepass() {
    let (vs, ps, vp, pp) = pair();
    let c =
        dxbc::convert_dxbc_geometry(&vs, &geometry_program(3), &ps, &vp, &Params::default(), &pp)
            .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    assert!(!c.reflection.geometry.expect("geometry").inline && !c.compute_wgsl.is_empty());
    assert!(
        !c.compute_wgsl.contains("vivify_frame"),
        "{}",
        c.compute_wgsl
    );
}

#[test]
fn prepass_with_a_rounding_loop_declares_the_frame() {
    let (vs, ps, vp, pp) = pair();
    let vin = vec![2 | (1 << 2) | (XYZW << 4) | (INPUT << 12) | (2 << 20), 0, 1];
    let mut body = inst(104, 0, &[vec![1]]);
    body.extend(inst(48, 0, &[]));
    body.extend(inst(26, 0, &[masked(TEMP, 0, 0xf), vin]));
    body.extend(inst(2, 0, &[]));
    body.extend(inst(22, 0, &[]));
    let gs = geometry_program_declaring(3, &body);
    let c = dxbc::convert_dxbc_geometry(&vs, &gs, &ps, &vp, &Params::default(), &pp)
        .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    let w = &c.compute_wgsl;
    assert!(
        w.contains("@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;")
            && w.contains("+ vec4<u32>(bitcast<u32>(vivify_frame.z))"),
        "{w}"
    );
}
