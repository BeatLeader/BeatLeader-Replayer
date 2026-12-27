use super::*;

const LAST: u32 = 21;
const FLAT_REGISTER: u32 = 5;
const NONZERO: u32 = 1 << 7;

fn component(ty: u32, reg: u32, c: u32) -> Vec<u32> {
    vec![2 | (2 << 2) | (c << 4) | (ty << 12) | (1 << 20), reg]
}

fn cb_component(slot: u32, reg: u32, c: u32) -> Vec<u32> {
    vec![2 | (2 << 2) | (c << 4) | (CB << 12) | (2 << 20), slot, reg]
}

fn globals(size: u32) -> Params {
    Params {
        cbuffers: vec![CBufferParam {
            name: "$Globals".into(),
            slot: 0,
            size,
            members: vec![Member {
                name: "_Values".into(),
                offset: 0,
                kind: 'f',
                components: 4,
                count: 4,
                stride: 16,
            }],
        }],
        ..Default::default()
    }
}

/// o1 / o2 vary with the vertex, o3..o20 come from cb0 (o20 through a cb0 branch), o21 is
/// written under a branch on a vertex input.
fn constant_heavy_pair() -> (Vec<u8>, Vec<u8>) {
    let mut vs = Vec::new();
    vs.extend(inst(89, 0, &[cb(0, 4)]));
    vs.extend(inst(95, 0, &[masked(INPUT, 0, 0xf)]));
    vs.extend(inst(95, 0, &[masked(INPUT, 1, 0x3)]));
    vs.extend(inst(103, 0, &[masked(OUTPUT, 0, 0xf), vec![1]]));
    for r in 1..=LAST {
        vs.extend(inst(101, 0, &[masked(OUTPUT, r, 0xf)]));
    }
    vs.extend(inst(104, 0, &[vec![1]]));
    vs.extend(inst(
        54,
        0,
        &[masked(OUTPUT, 0, 0xf), swizzled(INPUT, 0, XYZW)],
    ));
    vs.extend(inst(
        54,
        0,
        &[masked(OUTPUT, 1, 0xf), swizzled(INPUT, 1, 0x44)],
    ));
    vs.extend(inst(
        56,
        0,
        &[masked(OUTPUT, 2, 0xf), swizzled(INPUT, 0, XYZW), cb(0, 1)],
    ));
    for r in 3..LAST - 1 {
        vs.extend(inst(54, 0, &[masked(OUTPUT, r, 0xf), cb(0, r % 4)]));
    }
    vs.extend(inst(31, NONZERO, &[cb_component(0, 0, 0)]));
    vs.extend(inst(54, 0, &[masked(OUTPUT, LAST - 1, 0xf), cb(0, 1)]));
    vs.extend(inst(18, 0, &[]));
    vs.extend(inst(54, 0, &[masked(OUTPUT, LAST - 1, 0xf), cb(0, 2)]));
    vs.extend(inst(21, 0, &[]));
    vs.extend(inst(54, 0, &[masked(TEMP, 0, 0x1), swizzled(INPUT, 1, 0)]));
    vs.extend(inst(31, NONZERO, &[component(TEMP, 0, 0)]));
    vs.extend(inst(54, 0, &[masked(OUTPUT, LAST, 0xf), cb(0, 3)]));
    vs.extend(inst(21, 0, &[]));
    vs.extend(inst(62, 0, &[]));
    let mut osgn = vec![("SV_POSITION", 0, 1, 3, 0, 0xf)];
    osgn.extend((1..=LAST).map(|r| ("TEXCOORD", r, 0, 3, r, 0xf)));
    let vs = container(&[
        (
            b"ISGN",
            signature(&[("POSITION", 0, 0, 3, 0, 0xf), ("TEXCOORD", 0, 0, 3, 1, 0x3)]),
        ),
        (b"OSGN", signature(&osgn)),
        (b"SHDR", program(1, &vs)),
    ]);
    let mut ps = Vec::new();
    ps.extend(inst(89, 0, &[cb(0, 1)]));
    for r in 1..=LAST {
        let mode = if r == FLAT_REGISTER { 1 } else { 2 };
        ps.extend(inst(98, mode, &[masked(INPUT, r, 0xf)]));
    }
    ps.extend(inst(101, 0, &[masked(OUTPUT, 0, 0xf)]));
    ps.extend(inst(104, 0, &[vec![1]]));
    ps.extend(inst(54, 0, &[masked(TEMP, 0, 0xf), cb(0, 0)]));
    for r in 1..=LAST {
        ps.extend(inst(
            0,
            0,
            &[
                masked(TEMP, 0, 0xf),
                swizzled(TEMP, 0, XYZW),
                swizzled(INPUT, r, XYZW),
            ],
        ));
    }
    ps.extend(inst(
        54,
        0,
        &[masked(OUTPUT, 0, 0xf), swizzled(TEMP, 0, XYZW)],
    ));
    ps.extend(inst(62, 0, &[]));
    let mut isgn = vec![("SV_POSITION", 0, 1, 3, 0, 0xf)];
    isgn.extend((1..=LAST).map(|r| ("TEXCOORD", r, 0, 3, r, 0xf)));
    let ps = container(&[
        (b"ISGN", signature(&isgn)),
        (b"OSGN", signature(&[("SV_Target", 0, 64, 3, 0, 0xf)])),
        (b"SHDR", program(0, &ps)),
    ]);
    (vs, ps)
}

#[test]
fn constant_vertex_outputs_are_computed_in_the_pixel_stage() {
    let (vs, ps) = constant_heavy_pair();
    let c = dxbc::convert_dxbc(&vs, &ps, &globals(64), &globals(16))
        .unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    let (v, f) = (&c.vertex_wgsl, &c.fragment_wgsl);
    assert!(f.contains("    vs_vmain();\n"), "{f}");
    for r in 3..LAST {
        for ch in ["x", "y", "z", "w"] {
            assert!(f.contains(&format!("v{r}.{ch} = vs_o{r}.{ch};")), "{f}");
        }
    }
    for r in [1, 2, LAST] {
        assert!(!f.contains(&format!("= vs_o{r}.")), "{f}");
    }
    assert!(f.contains("if ((ub"), "{f}");
    assert_eq!(f.matches("var<uniform> ub").count(), 2, "{f}");
    for shared in ["@location(0) l0", "@location(2) l2"] {
        assert!(v.contains(shared), "{v}");
        assert!(f.contains(shared), "{f}");
    }
    assert!(
        !v.contains("@location(3)") && !f.contains("@location(3)"),
        "{v}\n{f}"
    );
}
