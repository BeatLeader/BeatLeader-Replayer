use super::*;

const FLAT_REGISTER: u32 = 9;

fn wide_pair(pixel_reads: &[u32]) -> (Vec<u8>, Vec<u8>) {
    let written: Vec<u32> = (1..=17).collect();
    let mut vs = Vec::new();
    vs.extend(inst(95, 0, &[masked(INPUT, 0, 0xf)]));
    vs.extend(inst(95, 0, &[masked(INPUT, 1, 0x3)]));
    vs.extend(inst(103, 0, &[masked(OUTPUT, 0, 0xf), vec![1]]));
    for &r in &written {
        vs.extend(inst(101, 0, &[masked(OUTPUT, r, 0x3)]));
    }
    vs.extend(inst(
        54,
        0,
        &[masked(OUTPUT, 0, 0xf), swizzled(INPUT, 0, XYZW)],
    ));
    for &r in &written {
        vs.extend(inst(
            54,
            0,
            &[masked(OUTPUT, r, 0x3), swizzled(INPUT, 1, 0x04)],
        ));
    }
    vs.extend(inst(62, 0, &[]));
    let mut osgn = vec![("SV_POSITION", 0, 1, 3, 0, 0xf)];
    osgn.extend(written.iter().map(|&r| ("TEXCOORD", r, 0, 3, r, 0x3)));
    let vs = container(&[
        (
            b"ISGN",
            signature(&[("POSITION", 0, 0, 3, 0, 0xf), ("TEXCOORD", 0, 0, 3, 1, 0x3)]),
        ),
        (b"OSGN", signature(&osgn)),
        (b"SHDR", program(1, &vs)),
    ]);
    let mut ps = Vec::new();
    for &r in pixel_reads {
        let (mode, mask) = if r == FLAT_REGISTER {
            (1, 0x1)
        } else {
            (2, 0x3)
        };
        ps.extend(inst(98, mode, &[masked(INPUT, r, mask)]));
    }
    ps.extend(inst(101, 0, &[masked(OUTPUT, 0, 0xf)]));
    ps.extend(inst(104, 0, &[vec![1]]));
    ps.extend(inst(54, 0, &[masked(TEMP, 0, 0xf), imm4([0.0; 4])]));
    for &r in pixel_reads {
        ps.extend(inst(
            0,
            0,
            &[
                masked(TEMP, 0, 0x3),
                swizzled(TEMP, 0, XYZW),
                swizzled(INPUT, r, 0x04),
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
    isgn.extend(pixel_reads.iter().map(|&r| ("TEXCOORD", r, 0, 3, r, 0x3)));
    let ps = container(&[
        (b"ISGN", signature(&isgn)),
        (b"OSGN", signature(&[("SV_Target", 0, 64, 3, 0, 0xf)])),
        (b"SHDR", program(0, &ps)),
    ]);
    (vs, ps)
}

#[test]
fn varyings_past_location_15_are_packed() {
    let reads: Vec<u32> = (1..=17).collect();
    let (vs, ps) = wide_pair(&reads);
    let none = Params::default();
    let c =
        dxbc::convert_dxbc(&vs, &ps, &none, &none).unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    let (v, f) = (&c.vertex_wgsl, &c.fragment_wgsl);
    for shared in [
        "@location(0) @interpolate(flat) l0: vec4<u32>",
        "@location(1) l1: vec4<f32>",
        "@location(8) l8: vec4<f32>",
    ] {
        assert!(v.contains(shared), "{v}");
        assert!(f.contains(shared), "{f}");
    }
    assert!(!v.contains("@location(9)") && !f.contains("@location(9)"));
    assert!(!f.contains("front_facing"), "{f}");
    assert!(v.contains("out.l0 = vec4<u32>(o9.x, 0u, 0u, 0u);"), "{v}");
    assert!(
        v.contains(
            "out.l8 = vec4<f32>(bitcast<f32>(o16.x), bitcast<f32>(o16.y), bitcast<f32>(o17.x), \
             bitcast<f32>(o17.y));"
        ),
        "{v}"
    );
    assert!(
        f.contains("v17 = vec4<u32>(bitcast<u32>(i.l8.z), bitcast<u32>(i.l8.w), 0u, 0u);"),
        "{f}"
    );
    assert!(f.contains("v9 = vec4<u32>(i.l0.x, 0u, 0u, 0u);"), "{f}");
}

#[test]
fn unread_outputs_past_location_15_are_dropped() {
    let (vs, ps) = wide_pair(&[1, 2]);
    let none = Params::default();
    let c =
        dxbc::convert_dxbc(&vs, &ps, &none, &none).unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    let v = &c.vertex_wgsl;
    assert!(v.contains("@location(15) l15: vec4<f32>"), "{v}");
    assert!(!v.contains("l16") && !v.contains("l17"), "{v}");
}
