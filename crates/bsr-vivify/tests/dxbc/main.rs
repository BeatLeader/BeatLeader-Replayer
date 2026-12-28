//! Corpus test: `--ignored`, BSR_VIVIFY_BUNDLES = Windows bundles separated by ';'.

use bsr_vivify::pack::{Member, TextureDimension};
use bsr_vivify::shader::dxbc::{self, CBufferParam, Params, TextureParam};
use bsr_vivify::shader::literals;

mod corpus;
mod draw_constants;
mod emulated;
mod folds;
mod varyings;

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
fn rounding_in_a_loop_program_is_hidden_from_fxc() {
    let (vs, _, vp, pp) = pair();
    let pixel = |looped: bool| {
        let mut ps = Vec::new();
        ps.extend(inst(98, 2, &[masked(INPUT, 1, 0x3)]));
        ps.extend(inst(101, 0, &[masked(OUTPUT, 0, 0xf)]));
        ps.extend(inst(104, 0, &[vec![1]]));
        if looped {
            ps.extend(inst(48, 0, &[]));
        }
        ps.extend(inst(
            26,
            0,
            &[masked(TEMP, 0, 0xf), swizzled(INPUT, 1, 0x04)],
        ));
        ps.extend(inst(
            65,
            0,
            &[masked(TEMP, 0, 0xf), swizzled(TEMP, 0, XYZW)],
        ));
        if looped {
            ps.extend(inst(2, 0, &[]));
            ps.extend(inst(22, 0, &[]));
        }
        ps.extend(inst(
            54,
            0,
            &[masked(OUTPUT, 0, 0xf), swizzled(TEMP, 0, XYZW)],
        ));
        ps.extend(inst(62, 0, &[]));
        container(&[
            (
                b"ISGN",
                signature(&[
                    ("SV_POSITION", 0, 1, 3, 0, 0xf),
                    ("TEXCOORD", 0, 0, 3, 1, 0x3),
                ]),
            ),
            (b"OSGN", signature(&[("SV_Target", 0, 64, 3, 0, 0xf)])),
            (b"SHDR", program(0, &ps)),
        ])
    };
    let pp = Params {
        cbuffers: Vec::new(),
        textures: Vec::new(),
        ..pp
    };
    let guard = "bitcast<vec4<u32>>(vivify_frame.z)";
    let wgsl = |looped: bool| {
        dxbc::convert_dxbc(&vs, &pixel(looped), &vp, &pp)
            .unwrap_or_else(|e| panic!("{e}\n{}", e.source))
            .fragment_wgsl
    };
    let f = wgsl(true);
    assert!(f.contains("fract(bitcast<vec4<f32>>(bitcast<vec4<u32>>(bitcast<vec4<f32>>(v1.xyxx)) + vec4<u32>(bitcast<u32>(vivify_frame.z))))"), "{f}");
    assert!(
        f.contains("floor(bitcast<vec4<f32>>(bitcast<vec4<u32>>("),
        "{f}"
    );
    let f = wgsl(false);
    assert!(
        f.contains("fract(bitcast<vec4<f32>>(v1.xyxx))") && !f.contains(guard),
        "{f}"
    );
}

#[test]
fn array_layer_rounding_in_a_loop_program_is_hidden_from_fxc() {
    let (vs, _, vp, pp) = pair();
    let sampler = vec![(SAMPLER << 12) | (1 << 20), 0];
    let pixel = |looped: bool| {
        let mut ps = Vec::new();
        ps.extend(inst(90, 0, std::slice::from_ref(&sampler)));
        ps.extend(inst(
            88,
            8,
            &[vec![(RESOURCE << 12) | (1 << 20), 0], vec![0x5555]],
        ));
        ps.extend(inst(98, 2, &[masked(INPUT, 1, 0x7)]));
        ps.extend(inst(101, 0, &[masked(OUTPUT, 0, 0xf)]));
        ps.extend(inst(104, 0, &[vec![1]]));
        if looped {
            ps.extend(inst(48, 0, &[]));
        }
        ps.extend(inst(
            69,
            0,
            &[
                masked(TEMP, 0, 0xf),
                swizzled(INPUT, 1, 0x24),
                swizzled(RESOURCE, 0, XYZW),
                sampler.clone(),
            ],
        ));
        if looped {
            ps.extend(inst(2, 0, &[]));
            ps.extend(inst(22, 0, &[]));
        }
        ps.extend(inst(
            54,
            0,
            &[masked(OUTPUT, 0, 0xf), swizzled(TEMP, 0, XYZW)],
        ));
        ps.extend(inst(62, 0, &[]));
        container(&[
            (
                b"ISGN",
                signature(&[
                    ("SV_POSITION", 0, 1, 3, 0, 0xf),
                    ("TEXCOORD", 0, 0, 3, 1, 0x7),
                ]),
            ),
            (b"OSGN", signature(&[("SV_Target", 0, 64, 3, 0, 0xf)])),
            (b"SHDR", program(0, &ps)),
        ])
    };
    let pp = Params {
        cbuffers: Vec::new(),
        textures: vec![TextureParam {
            name: "_Layers".into(),
            slot: 0,
            sampler: Some(0),
            dim: 5,
            multisampled: false,
        }],
        ..pp
    };
    let wgsl = |looped: bool| {
        dxbc::convert_dxbc(&vs, &pixel(looped), &vp, &pp)
            .unwrap_or_else(|e| panic!("{e}\n{}", e.source))
            .fragment_wgsl
    };
    let f = wgsl(true);
    assert!(
        f.contains("i32(round(bitcast<vec4<f32>>(bitcast<vec4<u32>>(")
            && f.contains("+ vec4<u32>(bitcast<u32>(vivify_frame.z))).z))"),
        "{f}"
    );
    let f = wgsl(false);
    assert!(
        f.contains("i32(round(") && !f.contains("vivify_frame.z"),
        "{f}"
    );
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
