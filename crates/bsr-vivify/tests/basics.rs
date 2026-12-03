//! Format facts that need no bundle, and the GLES3 -> WGSL path on a program shaped like Unity's HLSLcc output.

use bsr_vivify::assets::{half_to_f32, parse_queue};
use bsr_vivify::glsl;

#[test]
fn half_floats() {
    assert_eq!(half_to_f32(0x3c00), 1.0);
    assert_eq!(half_to_f32(0xc000), -2.0);
    assert_eq!(half_to_f32(0x0000), 0.0);
    assert!((half_to_f32(0x0001) - 5.960_464_5e-8).abs() < 1e-12);
    assert!(half_to_f32(0x7c00).is_infinite());
}

#[test]
fn queues() {
    assert_eq!(parse_queue("Geometry"), 2000);
    assert_eq!(parse_queue("Transparent+1"), 3001);
    assert_eq!(parse_queue("Overlay-10"), 3990);
    assert_eq!(parse_queue("AlphaTest"), 2450);
    assert_eq!(parse_queue("TRANSPARENT"), 3000);
}

#[test]
fn crc32_check_value() {
    // the CRC-32 check value (IEEE 802.3, reflected): "123456789" -> 0xCBF43926
    assert_eq!(bsr_vivify::crc32(b"123456789"), 0xCBF4_3926);
}

const PROGRAM: &str = "#ifdef VERTEX
#version 300 es

uniform \tvec4 hlslcc_mtx4x4unity_ObjectToWorld[4];
uniform \tvec4 hlslcc_mtx4x4unity_MatrixVP[4];
in highp vec4 in_POSITION0;
in highp vec2 in_TEXCOORD0;
out highp vec2 vs_TEXCOORD0;
vec4 u_xlat0;
void main()
{
    vs_TEXCOORD0.xy = in_TEXCOORD0.xy;
    u_xlat0 = in_POSITION0.yyyy * hlslcc_mtx4x4unity_ObjectToWorld[1];
    u_xlat0 = hlslcc_mtx4x4unity_ObjectToWorld[0] * in_POSITION0.xxxx + u_xlat0;
    gl_Position = hlslcc_mtx4x4unity_MatrixVP[3] * u_xlat0.wwww + u_xlat0;
    return;
}

#endif
#ifdef FRAGMENT
#version 300 es

precision highp float;
precision highp int;
uniform \tfloat _Intensity;
uniform \tuint _Steps;
UNITY_LOCATION(0) uniform mediump sampler2D _MainTex;
in highp vec2 vs_TEXCOORD0;
layout(location = 0) out mediump vec4 SV_Target0;
void main()
{
    SV_Target0 = texture(_MainTex, vs_TEXCOORD0.xy) * _Intensity + vec4(float(_Steps)) + gl_FragCoord.yyyy * 0.0;
    return;
}

#endif
";

#[test]
fn gles3_image_effect_to_wgsl() {
    let c = glsl::convert_gles3(PROGRAM).expect("converts");
    let r = &c.reflection;
    // one texture with its sampler, the stage blocks with their std140 offsets
    assert_eq!(r.textures.len(), 1);
    assert_eq!(r.textures[0].name, "_MainTex");
    let frag = r.blocks.iter().find(|b| b.name == "VivifyFragment").expect("fragment block");
    let names: Vec<(&str, u32, char)> = frag.members.iter().map(|m| (m.name.as_str(), m.offset, m.kind)).collect();
    assert_eq!(names, vec![("_Intensity", 0, 'f'), ("_Steps", 4, 'u')]);
    let vert = r.blocks.iter().find(|b| b.name == "VivifyVertex").expect("vertex block");
    assert_eq!(vert.members[0].name, "hlslcc_mtx4x4unity_ObjectToWorld");
    assert_eq!((vert.members[0].count, vert.members[0].stride), (4, 16));
    assert_eq!(vert.members[1].offset, 64);
    // vertex inputs at Unity's channel locations
    let inputs: Vec<(String, u32)> = r.inputs.iter().map(|i| (i.name.clone(), i.location)).collect();
    assert!(inputs.contains(&("in_POSITION0".into(), 0)) && inputs.contains(&("in_TEXCOORD0".into(), 4)));
    // the clip-space fix-up and the uniformity directive
    assert!(c.vertex_wgsl.contains("vivify_frame"));
    assert!(c.fragment_wgsl.starts_with("diagnostic(off, derivative_uniformity);"));
}

#[test]
fn lzma_blocks_whole_and_prefix() {
    // a Unity LZMA block = the .lzma header's 5 property bytes + the stream, without the 8-byte size
    let mut data = Vec::new();
    for i in 0..50_000u32 {
        data.extend_from_slice(format!("vivify {} {} ", i % 97, i * 7919 % 1000).as_bytes());
    }
    let mut packed = Vec::new();
    lzma_rs::lzma_compress(&mut std::io::Cursor::new(&data), &mut packed).unwrap();
    let block: Vec<u8> = packed[..5].iter().chain(&packed[13..]).copied().collect();
    let whole = bsr_vivify::lzma::decode(&block, data.len(), usize::MAX).unwrap();
    assert!(whole == data);
    let prefix = bsr_vivify::lzma::decode(&block, data.len(), 1000).unwrap();
    assert!(prefix.len() >= 1000 && prefix.len() < data.len() && prefix[..] == data[..prefix.len()]);
    // a decoder that stops and goes on: the same bytes as one run
    let mut out = vec![0u8; data.len()];
    let mut d = bsr_vivify::lzma::Decoder::new(&block).unwrap();
    for need in [1000, 1000, 70_000, 300_000, usize::MAX] {
        d.run(&block, &mut out, need).unwrap();
        assert!(d.pos() >= need.min(data.len()));
    }
    assert!(out == data);
}

#[test]
fn lzma_end_marker_before_the_output_ends() {
    // an .lzma stream of unknown size, so ending in the end marker (Python's lzma, FORMAT_ALONE), as a Unity block
    const BLOCK: [u8; 47] = [
        0x5d, 0x00, 0x00, 0x01, 0x00, 0x00, 0x3b, 0x1a, 0x5c, 0x04, 0xcc, 0x18, 0xbc, 0x1b, 0x28, 0x31, 0x7c, 0x47, 0xce, 0x5e, 0x93, 0x36, 0xab, 0xb0, 0xdd, 0x91, 0x2f, 0xb0, 0xec, 0x9e, 0x10, 0xd9, 0x26, 0x18,
        0x8d, 0x67, 0xb4, 0x67, 0xe5, 0x61, 0x5b, 0xff, 0xff, 0xcd, 0x00, 0xd0, 0x00,
    ];
    let data = b"vivify lzma end marker test, ".repeat(3);
    assert!(bsr_vivify::lzma::decode(&BLOCK, data.len(), usize::MAX).unwrap() == data);
    // said to unpack to more: the end marker comes first, and the decoder stays failed
    let mut out = vec![0u8; data.len() + 13];
    let mut d = bsr_vivify::lzma::Decoder::new(&BLOCK).unwrap();
    d.run(&BLOCK, &mut out, 40).unwrap();
    let first = d.run(&BLOCK, &mut out, usize::MAX).unwrap_err().to_string();
    assert_eq!(first, format!("lzma: ended at {} of {} bytes", data.len(), out.len()));
    assert_eq!(d.pos(), data.len());
    for need in [data.len() + 1, usize::MAX] {
        assert_eq!(d.run(&BLOCK, &mut out, need).unwrap_err().to_string(), first);
    }
    // the output before the failure stays available
    d.run(&BLOCK, &mut out, data.len()).unwrap();
    assert!(out[..data.len()] == data[..]);
    assert!(bsr_vivify::lzma::decode(&BLOCK, out.len(), usize::MAX).is_err());
}

#[test]
fn material_property_binding_hashes() {
    // AnimationClip material bindings (customType 22): the low 28 bits of the name's CRC-32, the kind in the top four
    // (0-3 vector x..w, 4-7 color r..a, 8 float); attributes from real clips
    let attr = |name: &str, top: u32| (bsr_vivify::crc32(name.as_bytes()) & 0x0fff_ffff) | (top << 28);
    assert_eq!(attr("_Color", 4), 1_303_350_129);
    assert_eq!(attr("_Color", 7), 2_108_656_497);
    assert_eq!(attr("_ColorR", 8), 2_152_214_900);
    assert_eq!(attr("_CubeMapRotationPan", 0), 98_544_284);
    assert_eq!(attr("_CubeMapRotationPan", 3), 903_850_652);
    // and a GameObject's activity: the CRC-32 of "m_IsActive"
    assert_eq!(bsr_vivify::crc32(b"m_IsActive"), 2_086_281_974);
}

#[test]
fn geometry_stage_is_refused() {
    let p = format!("{PROGRAM}#ifdef GEOMETRY\n#version 310 es\n#endif\n");
    let e = glsl::convert_gles3(&p).err().expect("refused");
    assert!(e.message.contains("geometry"));
}
