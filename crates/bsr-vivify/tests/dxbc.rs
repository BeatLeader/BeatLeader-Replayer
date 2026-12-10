//! Corpus test: `--ignored`, BSR_VIVIFY_BUNDLES = Windows bundles separated by ';'.

use bsr_vivify::pack::{Member, TextureDimension};
use bsr_vivify::shader::dxbc::{self, CBufferParam, Params, TextureParam};
use bsr_vivify::shader::literals;

fn signature(elems: &[(&str, u32, u32, u32, u32, u8)]) -> Vec<u8> {
    let mut head = Vec::new();
    let mut names = Vec::new();
    let names_at = 8 + 24 * elems.len();
    head.extend_from_slice(&(elems.len() as u32).to_le_bytes());
    head.extend_from_slice(&8u32.to_le_bytes());
    for (name, index, system, ty, reg, mask) in elems {
        let off = (names_at + names.len()) as u32;
        names.extend_from_slice(name.as_bytes());
        names.push(0);
        for v in [off, *index, *system, *ty, *reg] {
            head.extend_from_slice(&v.to_le_bytes());
        }
        head.extend_from_slice(&[*mask, *mask, 0, 0]);
    }
    head.extend_from_slice(&names);
    while head.len() % 4 != 0 {
        head.push(0);
    }
    head
}

fn container(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let header = 32 + 4 * chunks.len();
    let mut offsets = Vec::new();
    let mut body = Vec::new();
    for (tag, data) in chunks {
        offsets.push((header + body.len()) as u32);
        body.extend_from_slice(*tag);
        body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        body.extend_from_slice(data);
    }
    let mut out = b"DXBC".to_vec();
    out.extend_from_slice(&[0; 16]);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&((header + body.len()) as u32).to_le_bytes());
    out.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    for o in offsets {
        out.extend_from_slice(&o.to_le_bytes());
    }
    out.extend_from_slice(&body);
    out
}

fn program(ptype: u32, tokens: &[u32]) -> Vec<u8> {
    let mut words = vec![(ptype << 16) | 0x40, (tokens.len() + 2) as u32];
    words.extend_from_slice(tokens);
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

const TEMP: u32 = 0;
const INPUT: u32 = 1;
const OUTPUT: u32 = 2;
const IMM32: u32 = 4;
const SAMPLER: u32 = 6;
const RESOURCE: u32 = 7;
const CB: u32 = 8;
const XYZW: u32 = 0xe4;

fn inst(op: u32, ctrl: u32, operands: &[Vec<u32>]) -> Vec<u32> {
    let len = 1 + operands.iter().map(|o| o.len()).sum::<usize>();
    let mut v = vec![op | (ctrl << 11) | ((len as u32) << 24)];
    for o in operands {
        v.extend_from_slice(o);
    }
    v
}

fn masked(ty: u32, reg: u32, mask: u32) -> Vec<u32> {
    vec![2 | (mask << 4) | (ty << 12) | (1 << 20), reg]
}

fn swizzled(ty: u32, reg: u32, swz: u32) -> Vec<u32> {
    vec![2 | (1 << 2) | (swz << 4) | (ty << 12) | (1 << 20), reg]
}

fn cb(slot: u32, reg: u32) -> Vec<u32> {
    vec![
        2 | (1 << 2) | (XYZW << 4) | (CB << 12) | (2 << 20),
        slot,
        reg,
    ]
}

fn imm4(v: [f32; 4]) -> Vec<u32> {
    let mut o = vec![2 | (IMM32 << 12)];
    o.extend(v.iter().map(|f| f.to_bits()));
    o
}

fn pair() -> (Vec<u8>, Vec<u8>, Params, Params) {
    let mut vs = Vec::new();
    vs.extend(inst(89, 0, &[cb(0, 4)]));
    vs.extend(inst(95, 0, &[masked(INPUT, 0, 0xf)]));
    vs.extend(inst(95, 0, &[masked(INPUT, 1, 0x3)]));
    vs.extend(inst(103, 0, &[masked(OUTPUT, 0, 0xf), vec![1]]));
    vs.extend(inst(101, 0, &[masked(OUTPUT, 1, 0x3)]));
    for c in 0..4 {
        vs.extend(inst(
            17,
            0,
            &[
                masked(OUTPUT, 0, 1 << c),
                swizzled(INPUT, 0, XYZW),
                cb(0, c),
            ],
        ));
    }
    vs.extend(inst(
        54,
        0,
        &[masked(OUTPUT, 1, 0x3), swizzled(INPUT, 1, 0x04)],
    ));
    vs.extend(inst(62, 0, &[]));
    let vs = container(&[
        (
            b"ISGN",
            signature(&[("POSITION", 0, 0, 3, 0, 0xf), ("TEXCOORD", 0, 0, 3, 1, 0x3)]),
        ),
        (
            b"OSGN",
            signature(&[
                ("SV_POSITION", 0, 1, 3, 0, 0xf),
                ("TEXCOORD", 0, 0, 3, 1, 0x3),
            ]),
        ),
        (b"SHDR", program(1, &vs)),
    ]);
    let mut ps = Vec::new();
    ps.extend(inst(89, 0, &[cb(0, 2)]));
    ps.extend(inst(90, 0, &[vec![(SAMPLER << 12) | (1 << 20), 0]]));
    ps.extend(inst(
        88,
        3,
        &[vec![(RESOURCE << 12) | (1 << 20), 0], vec![0x5555]],
    ));
    ps.extend(inst(98, 2, &[masked(INPUT, 1, 0x3)]));
    ps.extend(inst(101, 0, &[masked(OUTPUT, 0, 0xf)]));
    ps.extend(inst(104, 0, &[vec![1]]));
    ps.extend(inst(
        69,
        0,
        &[
            masked(TEMP, 0, 0xf),
            swizzled(INPUT, 1, 0x04),
            swizzled(RESOURCE, 0, XYZW),
            vec![(SAMPLER << 12) | (1 << 20), 0],
        ],
    ));
    ps.extend(inst(
        56,
        0,
        &[masked(TEMP, 0, 0xf), swizzled(TEMP, 0, XYZW), cb(0, 1)],
    ));
    ps.extend(inst(
        0,
        1 << 2,
        &[
            masked(OUTPUT, 0, 0xf),
            swizzled(TEMP, 0, XYZW),
            imm4([0.0, 0.0, 0.0, 0.5]),
        ],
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
    let m = |name: &str, offset, components| Member {
        name: name.into(),
        offset,
        kind: 'f',
        components,
        count: 1,
        stride: 0,
    };
    let vp = Params {
        cbuffers: vec![CBufferParam {
            name: "UnityPerDraw".into(),
            slot: 0,
            size: 64,
            members: vec![m("unity_MatrixMVP", 0, 16)],
        }],
        ..Default::default()
    };
    let pp = Params {
        cbuffers: vec![CBufferParam {
            name: "$Globals".into(),
            slot: 0,
            size: 32,
            members: vec![m("_Color", 16, 4)],
        }],
        textures: vec![TextureParam {
            name: "_MainTex".into(),
            slot: 0,
            sampler: Some(0),
            dim: 2,
            multisampled: false,
        }],
        ..Default::default()
    };
    (vs, ps, vp, pp)
}

#[test]
fn signatures_and_tokens() {
    let (vs, _, _, _) = pair();
    let chunks = dxbc::chunks(&vs).unwrap();
    let tags: Vec<&[u8; 4]> = chunks.iter().map(|(t, _)| t).collect();
    assert_eq!(tags, vec![b"ISGN", b"OSGN", b"SHDR"]);
    let isgn = dxbc::signature(b"ISGN", chunks[0].1).unwrap();
    assert_eq!(
        (
            isgn[1].name.as_str(),
            isgn[1].index,
            isgn[1].register,
            isgn[1].mask
        ),
        ("TEXCOORD", 0, 1, 0x3)
    );
    assert_eq!(dxbc::opcode_name(69), "sample");
}

#[test]
fn pair_translates_with_unity_names() {
    let (vs, ps, vp, pp) = pair();
    let c = dxbc::convert_dxbc(&vs, &ps, &vp, &pp).unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    let r = &c.reflection;
    assert!(r.d3d);
    let blocks: Vec<(&str, u32, bool, bool)> = r
        .blocks
        .iter()
        .map(|b| (b.name.as_str(), b.binding, b.vertex, b.fragment))
        .collect();
    assert_eq!(
        blocks,
        vec![
            ("UnityPerDraw", 3, true, false),
            ("$Globals", 4, false, true)
        ]
    );
    assert_eq!(r.blocks[1].members[0].name, "_Color");
    assert_eq!(r.blocks[1].members[0].offset, 16);
    assert_eq!(
        (
            r.textures[0].name.as_str(),
            r.textures[0].dim.clone(),
            r.textures[0].texture_binding,
            r.textures[0].sampler_binding
        ),
        ("_MainTex", TextureDimension::D2, 16, 17)
    );
    let inputs: Vec<(&str, u32)> = r
        .inputs
        .iter()
        .map(|i| (i.name.as_str(), i.location))
        .collect();
    assert_eq!(inputs, vec![("in_POSITION0", 0), ("in_TEXCOORD0", 4)]);
    assert_eq!(r.outputs, vec![(0, 4)]);
    assert_eq!(r.sampled, vec![(16, 17)]);
    assert!(
        c.vertex_wgsl.contains("@location(1) l1: vec4<f32>"),
        "{}",
        c.vertex_wgsl
    );
    assert!(c.vertex_wgsl.contains("p.y = -p.y * vivify_frame.y"));
    assert!(
        c.fragment_wgsl.contains("textureSample(t0, s0, "),
        "{}",
        c.fragment_wgsl
    );
    assert!(c.fragment_wgsl.contains("saturate("));
    assert!(c
        .fragment_wgsl
        .contains("@group(0) @binding(4) var<uniform> cb0: Cb0;"));
}

#[test]
fn bfi_translates() {
    let (vs, _, vp, pp) = pair();
    let immu4 = |v: [u32; 4]| {
        let mut o = vec![2 | (IMM32 << 12)];
        o.extend(v);
        o
    };
    let mut ps = Vec::new();
    ps.extend(inst(101, 0, &[masked(OUTPUT, 0, 0xf)]));
    ps.extend(inst(104, 0, &[vec![1]]));
    ps.extend(inst(
        140,
        0,
        &[
            masked(TEMP, 0, 0xf),
            immu4([4, 8, 31, 32]),
            immu4([8, 4, 1, 33]),
            immu4([0xff, 3, 0xffff_ffff, 5]),
            immu4([0x1234_5678, 0, 0, 7]),
        ],
    ));
    ps.extend(inst(
        54,
        0,
        &[masked(OUTPUT, 0, 0xf), swizzled(TEMP, 0, XYZW)],
    ));
    ps.extend(inst(62, 0, &[]));
    let ps = container(&[
        (b"ISGN", signature(&[("SV_POSITION", 0, 1, 3, 0, 0xf)])),
        (b"OSGN", signature(&[("SV_Target", 0, 64, 3, 0, 0xf)])),
        (b"SHDR", program(0, &ps)),
    ]);
    let pp = Params {
        cbuffers: Vec::new(),
        textures: Vec::new(),
        ..pp
    };
    let c = dxbc::convert_dxbc(&vs, &ps, &vp, &pp).unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    let f = &c.fragment_wgsl;
    assert!(f.contains("& vec4<u32>(31u);"), "{f}");
    assert!(f.contains("((vec4<u32>(1u) << "), "{f}");
    assert!(f.contains(") - vec4<u32>(1u)) << "), "{f}");
}

#[test]
fn out_of_range_immediates_are_written_for_safari26() {
    let (vs, _, vp, pp) = pair();
    let mut ps = Vec::new();
    ps.extend(inst(101, 0, &[masked(OUTPUT, 0, 0xf)]));
    // add: the immediates are floats (a mov copies their bits)
    ps.extend(inst(
        0,
        0,
        &[
            masked(OUTPUT, 0, 0xf),
            imm4([f32::MAX, -f32::MAX, 1e20, 0.5]),
            imm4([0.0; 4]),
        ],
    ));
    ps.extend(inst(62, 0, &[]));
    let ps = container(&[
        (b"ISGN", signature(&[("SV_POSITION", 0, 1, 3, 0, 0xf)])),
        (b"OSGN", signature(&[("SV_Target", 0, 64, 3, 0, 0xf)])),
        (b"SHDR", program(0, &ps)),
    ]);
    let pp = Params {
        cbuffers: Vec::new(),
        textures: Vec::new(),
        ..pp
    };
    let c = dxbc::convert_dxbc(&vs, &ps, &vp, &pp).unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    let f = &c.fragment_wgsl;
    assert!(literals::rejected(f).is_empty(), "{f}");
    assert!(
        f.contains("3.4028234663852886e38f, -3.4028234663852886e38f, 1e20f, 0.5f"),
        "{f}"
    );
}

#[test]
fn bfi_formula() {
    let bfi = |w: u32, o: u32, a: u32, b: u32| {
        let (w, o) = (w & 31, o & 31);
        let mask = ((1u64 << w) - 1) << o & 0xffff_ffff;
        let mask = mask as u32;
        ((((a as u64) << o) as u32) & mask) | (b & !mask)
    };
    assert_eq!(bfi(4, 8, 0xff, 0x1234_5678), 0x1234_5f78);
    assert_eq!(bfi(8, 4, 3, 0), 0x30);
    assert_eq!(bfi(31, 1, 0xffff_ffff, 0), 0xffff_fffe);
    assert_eq!(bfi(32, 33, 5, 7), 7);
}

#[test]
fn geometry_programs_are_refused() {
    let (vs, ps, vp, pp) = pair();
    let mut gs = vs.clone();
    let shdr = gs.windows(4).position(|w| w == b"SHDR").unwrap();
    gs[shdr + 8 + 2] = 2;
    let e = dxbc::convert_dxbc(&gs, &ps, &vp, &pp).unwrap_err();
    assert!(e.message.contains("geometry"), "{e}");
}

#[test]
fn switch_and_indexable_temps() {
    let (vs, _, vp, pp) = pair();
    const INDEXABLE: u32 = 3;
    let x = |reg: u32, i: u32, sel: u32| vec![2 | sel | (INDEXABLE << 12) | (2 << 20), reg, i];
    let imm1 = |v: u32| vec![1 | (IMM32 << 12), v];
    let mut ps = Vec::new();
    ps.extend(inst(98, 2, &[masked(INPUT, 1, 0x3)]));
    ps.extend(inst(101, 0, &[masked(OUTPUT, 0, 0xf)]));
    ps.extend(inst(104, 0, &[vec![1]]));
    ps.extend(inst(105, 0, &[vec![0, 4, 4]]));
    ps.extend(inst(
        54,
        0,
        &[x(0, 1, 0xf << 4), imm4([0.25, 0.5, 0.75, 1.0])],
    ));
    ps.extend(inst(
        27,
        0,
        &[masked(TEMP, 0, 0x1), swizzled(INPUT, 1, 0x00)],
    ));
    ps.extend(inst(76, 0, &[swizzled(TEMP, 0, 0x00)]));
    ps.extend(inst(6, 0, &[imm1(0)]));
    ps.extend(inst(
        54,
        0,
        &[masked(OUTPUT, 0, 0xf), x(0, 1, (1 << 2) | (XYZW << 4))],
    ));
    ps.extend(inst(2, 0, &[]));
    ps.extend(inst(6, 0, &[imm1(1)]));
    ps.extend(inst(6, 0, &[imm1(2)]));
    ps.extend(inst(54, 0, &[masked(OUTPUT, 0, 0xf), imm4([1.0; 4])]));
    ps.extend(inst(2, 0, &[]));
    ps.extend(inst(10, 0, &[]));
    ps.extend(inst(54, 0, &[masked(OUTPUT, 0, 0xf), imm4([0.0; 4])]));
    ps.extend(inst(2, 0, &[]));
    ps.extend(inst(23, 0, &[]));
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
        cbuffers: Vec::new(),
        textures: Vec::new(),
        ..pp
    };
    let c = dxbc::convert_dxbc(&vs, &ps, &vp, &pp).unwrap_or_else(|e| panic!("{e}\n{}", e.source));
    let f = &c.fragment_wgsl;
    assert!(f.contains("var x0: array<vec4<u32>, 4>;"), "{f}");
    assert!(f.contains("x0[1u]"), "{f}");
    assert!(
        f.contains("case 0i: {") && f.contains("case 1i, 2i: {") && f.contains("case default: {"),
        "{f}"
    );
}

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
}

#[test]
#[ignore]
fn corpus_translates() {
    use bsr_vivify::shader::{self, ShaderDesc};
    let paths = std::env::var("BSR_VIVIFY_BUNDLES").expect("BSR_VIVIFY_BUNDLES");
    let (mut ok, mut failed, mut safari26_rejects) = (0, Vec::new(), Vec::new());
    for path in paths.split(';').filter(|p| !p.is_empty()) {
        let bytes = std::fs::read(path).expect("bundle");
        let ab = bsr_vivify::AssetBundle::parse(&bytes).expect("parse");
        for (fi, o) in ab.objects() {
            if o.class_id != bsr_vivify::class::SHADER {
                continue;
            }
            let v = ab.read((fi, o.path_id)).unwrap();
            let desc = ShaderDesc::from_value(&v);
            let blobs = shader::platform_blobs(&v).unwrap();
            let Some(d3d) = blobs.iter().find(|b| b.platform == shader::PLATFORM_D3D11) else {
                continue;
            };
            for (_, passes) in &desc.subshaders {
                for p in passes {
                    for var in p
                        .variants
                        .iter()
                        .filter(|v| !v.keywords.iter().any(|k| shader::is_stereo_keyword(k)))
                    {
                        let stage = match var.stage {
                            "vertex" => dxbc::Stage::Vertex,
                            "fragment" => dxbc::Stage::Fragment,
                            _ => continue,
                        };
                        let sp =
                            shader::parse_subprogram(d3d.entry(var.blob_index).unwrap()).unwrap();
                        let code = shader::dxbc_container(&sp.code).unwrap();
                        let prm = match (&var.params, var.param_blob) {
                            (Some(inline), _) => dxbc::params_2019(inline, &|i| p.name_of(i)),
                            (None, Some(pb)) => d3d
                                .entry(pb)
                                .ok_or_else(|| "parameter entry missing".to_string())
                                .and_then(|e| {
                                    dxbc::params_2021(e, var.common.as_deref(), &|i| p.name_of(i))
                                }),
                            (None, None) => Err("no parameters".to_string()),
                        };
                        let prm = match prm {
                            Ok(prm) => prm,
                            Err(e) => {
                                failed.push(format!(
                                    "{} blob {}: parameters: {e}",
                                    desc.name, var.blob_index
                                ));
                                continue;
                            }
                        };
                        match dxbc::translate_alone(code, &prm, stage) {
                            Ok(wgsl) => {
                                ok += 1;
                                let rejected = literals::rejected(&wgsl);
                                if !rejected.is_empty() {
                                    safari26_rejects.push(format!(
                                        "{} blob {}: {rejected:?}",
                                        desc.name, var.blob_index
                                    ));
                                }
                            }
                            Err(e) if e.contains("system value 4") => {}
                            Err(e) => {
                                failed.push(format!("{} blob {}: {e}", desc.name, var.blob_index))
                            }
                        }
                    }
                }
            }
        }
    }
    println!("{ok} programs translated");
    assert!(
        safari26_rejects.is_empty(),
        "Safari 26 rejects literals of {} programs:\n{}",
        safari26_rejects.len(),
        safari26_rejects.join("\n")
    );
    assert!(
        failed.is_empty(),
        "{} failed, first: {}",
        failed.len(),
        failed[0]
    );
    assert!(ok > 0);
}
