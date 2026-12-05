//! What the played difficulty's events use, as pack tables: prefabs, meshes, textures and materials from the Windows
//! bundle (its D3D11 programs translated; a program whose translation fails from the Android bundle's GLSL, which has
//! the same path ids), animator controllers and clips (anim.rs).
//!
//! Pass selection is the built-in forward renderer's: passes without a LightMode or with Always / ForwardBase /
//! SRPDefaultUnlit draw, with the material's keywords plus DIRECTIONAL and LIGHTPROBE_SH; a GrabPass grabs before the
//! next drawn pass. ShadowCaster (an opaque material's depth-texture caster), ForwardAdd and Vertex passes are kept
//! apart; the rest are skipped.

use std::collections::HashMap;
use std::rc::Rc;

use crate::assets::{MaterialData, MeshData, Prefab, RendererKind, TextureData};
use crate::pack::{
    self, AnimatorT, LevelT, MaterialEntry, MeshRef, MeshT, NodeT, PackTables, PackWriter, PassEntry, Program, RenderStateDesc, RendererT, ShaderT,
    TexEnv, TexFormat, TextureT,
};
use crate::shader::{self, ShaderDesc};
use crate::text::Font;
use crate::value::Value;
use crate::{class, glsl, AssetBundle, ObjRef};

/// A render state value: the material property it names, else its own value.
fn state_value(state: &Value, field: &str, floats: &[(String, f32)]) -> f64 {
    let Some(v) = state.get(field) else { return 0.0 };
    let name = v.s("name");
    if !name.is_empty() && name != "<noninit>" {
        if let Some((_, f)) = floats.iter().find(|(n, _)| n == name) {
            return *f as f64;
        }
    }
    v.get("val").map(|x| x.as_f64()).unwrap_or(0.0)
}

fn push_unique(list: &mut Vec<String>, line: String) {
    if !list.contains(&line) {
        list.push(line);
    }
}

fn load_font(win: &AssetBundle, cache: &mut HashMap<ObjRef, Result<Font, String>>, r: ObjRef) -> Result<Font, String> {
    cache.entry(r).or_insert_with(|| Font::load(win, r)).clone()
}

fn render_state(state: &Value, floats: &[(String, f32)]) -> RenderStateDesc {
    let rt = state.get("rtBlend0").cloned().unwrap_or(Value::Obj(vec![]));
    let b = |f: &str| state_value(&rt, f, floats) as i64;
    let (src, dst, srca, dsta, op, opa) = (b("srcBlend"), b("destBlend"), b("srcBlendAlpha"), b("destBlendAlpha"), b("blendOp"), b("blendOpAlpha"));
    let blend = if src == 1 && dst == 0 && srca == 1 && dsta == 0 && op == 0 && opa == 0 { None } else { Some([src, dst, srca, dsta, op, opa]) };
    RenderStateDesc {
        blend,
        color_mask: b("colMask"),
        zwrite: state_value(state, "zWrite", floats) != 0.0,
        ztest: state_value(state, "zTest", floats) as i64,
        cull: state_value(state, "culling", floats) as i64,
        offset: (state_value(state, "offsetFactor", floats) as f32, state_value(state, "offsetUnits", floats) as f32),
        stencil: stencil_state(state, floats),
    }
}

/// The pass's stencil state: `stencilOp` (both faces), `stencilOpFront` / `stencilOpBack` serialized as Always / Keep
/// when not written (the face then takes `stencilOp`). None when nothing tests or writes.
fn stencil_state(state: &Value, floats: &[(String, f32)]) -> Option<crate::pack::StencilDesc> {
    const UNSET: [i64; 4] = [8, 0, 0, 0];
    let op = |name: &str| -> [i64; 4] {
        let Some(o) = state.get(name) else { return UNSET };
        let mut v = [state_value(o, "comp", floats) as i64, state_value(o, "pass", floats) as i64, state_value(o, "fail", floats) as i64, state_value(o, "zFail", floats) as i64];
        // CompareFunction.Disabled: no test
        if v[0] == 0 {
            v[0] = 8;
        }
        v
    };
    let generic = op("stencilOp");
    let face = |f: [i64; 4]| if f == UNSET { generic } else { f };
    let (front, back) = (face(op("stencilOpFront")), face(op("stencilOpBack")));
    if front == UNSET && back == UNSET {
        return None;
    }
    Some(crate::pack::StencilDesc {
        reference: state_value(state, "stencilRef", floats) as i64,
        read_mask: state.get("stencilReadMask").map_or(255, |_| state_value(state, "stencilReadMask", floats) as i64),
        write_mask: state.get("stencilWriteMask").map_or(255, |_| state_value(state, "stencilWriteMask", floats) as i64),
        front,
        back,
    })
}

fn light(v: &Value) -> crate::pack::LightT {
    let c = v.get("m_Color");
    let f = |k: &str| c.and_then(|c| c.get(k)).map_or(1.0, |x| x.as_f64() as f32);
    let shadow_f = |k: &str, def: f32| v.get("m_Shadows").and_then(|s| s.get(k)).map_or(def, |x| x.as_f64() as f32);
    crate::pack::LightT {
        kind: v.i("m_Type"),
        enabled: v.get("m_Enabled").is_none_or(|x| x.as_i64() != 0),
        color: [f("r"), f("g"), f("b"), f("a")],
        intensity: v.get("m_Intensity").map_or(1.0, |x| x.as_f64() as f32),
        range: v.get("m_Range").map_or(10.0, |x| x.as_f64() as f32),
        spot_angle: v.get("m_SpotAngle").map_or(30.0, |x| x.as_f64() as f32),
        render_mode: v.i("m_RenderMode"),
        shadows: v.get("m_Shadows").map_or(0, |s| s.i("m_Type")),
        culling_mask: v.get("m_CullingMask").map_or(u32::MAX, |m| m.i("m_Bits") as u32),
        // Unity's defaults when absent
        shadow_strength: shadow_f("m_Strength", 1.0),
        shadow_bias: shadow_f("m_Bias", 0.05),
        shadow_normal_bias: shadow_f("m_NormalBias", 0.4),
        shadow_near_plane: shadow_f("m_NearPlane", 0.2),
        shadow_custom_resolution: v.get("m_Shadows").map_or(-1, |s| s.get("m_CustomResolution").map_or(-1, |x| x.as_i64())),
    }
}

/// `target`: its RenderTexture, converted.
fn camera(v: &Value, target: Option<usize>) -> crate::pack::CameraT {
    let f = |k: &str, d: f32| v.get(k).map_or(d, |x| x.as_f64() as f32);
    let c = v.get("m_BackGroundColor");
    let cf = |k: &str| c.and_then(|c| c.get(k)).map_or(0.0, |x| x.as_f64() as f32);
    let r = v.get("m_NormalizedViewPortRect");
    let rf = |k: &str, d: f32| r.and_then(|r| r.get(k)).map_or(d, |x| x.as_f64() as f32);
    crate::pack::CameraT {
        enabled: v.get("m_Enabled").is_none_or(|x| x.as_i64() != 0),
        target,
        clear: v.get("m_ClearFlags").map_or(1, |x| x.as_i64()),
        background: [cf("r"), cf("g"), cf("b"), cf("a")],
        culling_mask: v.get("m_CullingMask").map_or(u32::MAX, |m| m.i("m_Bits") as u32),
        orthographic: v.get("orthographic").is_some_and(|x| x.as_i64() != 0),
        ortho_size: f("orthographic size", 5.0),
        fov: f("field of view", 60.0),
        near: f("near clip plane", 0.3),
        far: f("far clip plane", 1000.0),
        depth: f("m_Depth", 0.0),
        rect: [rf("x", 0.0), rf("y", 0.0), rf("width", 1.0), rf("height", 1.0)],
        rendering_path: v.get("m_RenderingPath").map_or(-1, |x| x.as_i64()),
    }
}

/// `custom`: its custom cubemap, converted.
fn probe(v: &Value, custom: Option<usize>) -> crate::pack::ProbeT {
    let f = |k: &str, d: f32| v.get(k).map_or(d, |x| x.as_f64() as f32);
    let v3 = |k: &str, d: [f32; 3]| v.get(k).map_or(d, |x| x.vec3());
    let c = v.get("m_BackGroundColor");
    let cf = |k: &str| c.and_then(|c| c.get(k)).map_or(0.0, |x| x.as_f64() as f32);
    let b = |k: &str, d: bool| v.get(k).map_or(d, |x| x.as_i64() != 0);
    crate::pack::ProbeT {
        enabled: b("m_Enabled", true),
        mode: v.get("m_Mode").map_or(0, |x| x.as_i64()),
        refresh: v.get("m_RefreshMode").map_or(0, |x| x.as_i64()),
        time_slicing: v.get("m_TimeSlicingMode").map_or(0, |x| x.as_i64()),
        resolution: v.get("m_Resolution").map_or(128, |x| x.as_i64().clamp(16, 2048) as u32),
        box_size: v3("m_BoxSize", [10.0; 3]),
        box_offset: v3("m_BoxOffset", [0.0; 3]),
        near: f("m_NearClip", 0.3),
        far: f("m_FarClip", 1000.0),
        clear: v.get("m_ClearFlags").map_or(1, |x| x.as_i64()),
        background: [cf("r"), cf("g"), cf("b"), cf("a")],
        culling_mask: v.get("m_CullingMask").map_or(u32::MAX, |m| m.i("m_Bits") as u32),
        intensity: f("m_IntensityMultiplier", 1.0),
        blend_distance: f("m_BlendDistance", 1.0),
        hdr: b("m_HDR", true),
        box_projection: b("m_BoxProjection", false),
        importance: v.get("m_Importance").map_or(1, |x| x.as_i64()),
        custom,
    }
}

const SKIPPED_LIGHT_MODES: &[&str] = &[
    "ShadowCaster", "ForwardAdd", "Meta", "Deferred", "PrePassBase", "PrePassFinal", "Vertex", "VertexLM", "VertexLMRGBM",
    "MotionVectors", "DepthOnly", "DepthNormals", "ShadowCollector",
];

/// The built-in shadow caster pass shaders `UsePass` (not in the bundle: the converter writes its own,
/// [`BUILTIN_CASTER_WGSL`]).
pub const BUILTIN_CASTER_PASS: &str = "Legacy Shaders/VertexLit/SHADOWCASTER";
pub const BUILTIN_CASTER_NAME: &str = "Legacy Shaders/VertexLit (ShadowCaster)";

/// Whether a `Fallback` shader is a built-in one with a ShadowCaster pass (the legacy lit shaders, all ending in
/// VertexLit's, and Standard; not the transparent and particle ones).
fn builtin_fallback_casts(fallback: &str) -> bool {
    let f = fallback.trim().to_ascii_lowercase();
    let f = f.strip_prefix("legacy shaders/").unwrap_or(&f);
    if f.starts_with("transparent/") || f.starts_with("particles/") {
        return false;
    }
    matches!(f, "vertexlit" | "diffuse" | "specular" | "bumped diffuse" | "bumped specular" | "parallax diffuse" | "parallax specular" | "self-illumin/diffuse" | "self-illumin/vertexlit" | "standard" | "standard (specular setup)" | "mobile/diffuse" | "mobile/vertexlit" | "mobile/bumped diffuse")
}

/// Unity's built-in VertexLit ShadowCaster as the camera depth texture draws it (no shadow bias: plain
/// `UNITY_MATRIX_VP · unity_ObjectToWorld · position`), in the DXBC path's conventions; the vertex module, then after
/// `// fragment` the (depth-only) pixel module.
pub const BUILTIN_CASTER_WGSL: &str = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;
struct PerDraw { o2w: mat4x4<f32> }
@group(0) @binding(3) var<uniform> per_draw: PerDraw;
struct PerFrame { vp: mat4x4<f32> }
@group(0) @binding(4) var<uniform> per_frame: PerFrame;
@vertex
fn main(@location(0) pos: vec3<f32>) -> @builtin(position) vec4<f32> {
    var p = per_frame.vp * (per_draw.o2w * vec4<f32>(pos, 1.0));
    p.y = -p.y * vivify_frame.y;
    return p;
}
// fragment
@fragment
fn main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}
";

/// The vertex bytes of a mesh in the engine's layout ([`pack::VERTEX_STRIDE`]).
pub fn mesh_vertices(m: &MeshData) -> Vec<u8> {
    let mut out = Vec::with_capacity(m.vertex_count * pack::VERTEX_STRIDE as usize);
    for i in 0..m.vertex_count {
        let mut f = [0f32; 46];
        f[0..3].copy_from_slice(&m.positions.get(i).copied().unwrap_or_default());
        f[3..6].copy_from_slice(&m.normals.get(i).copied().unwrap_or([0.0, 0.0, 1.0]));
        f[6..10].copy_from_slice(&m.tangents.get(i).copied().unwrap_or([1.0, 0.0, 0.0, 1.0]));
        // a mesh without colors reads white
        f[10..14].copy_from_slice(&m.colors.get(i).copied().unwrap_or([1.0; 4]));
        for k in 0..8 {
            let uv = m.uvs.get(k).and_then(|u| u.get(i)).copied().unwrap_or([0.0, 0.0, 0.0, 1.0]);
            f[14 + 4 * k..18 + 4 * k].copy_from_slice(&uv);
        }
        for x in f {
            out.extend_from_slice(&x.to_le_bytes());
        }
    }
    out
}

/// Values a mod writes into a material before it draws: floats its shader has (Material.HasFloat) and the render queue.
pub struct MaterialPatch {
    pub label: &'static str,
    pub floats: &'static [(&'static str, f32)],
    pub queue: i64,
}

type Decoder = fn(&[u8], usize, usize, &mut [u32]) -> Result<(), &'static str>;

/// Android's ETC / EAC / ASTC formats, which desktop WebGPU lacks: decoded to BGRA8.
fn mobile_decoder(format: i64) -> Option<Decoder> {
    use texture2ddecoder as d;
    Some(match format {
        34 => d::decode_etc1 as Decoder,
        45 => d::decode_etc2_rgb,
        46 => d::decode_etc2_rgba1,
        47 => d::decode_etc2_rgba8,
        41 => d::decode_eacr,
        43 => d::decode_eacrg,
        48 | 54 => |data, w, h, out| d::decode_astc(data, w, h, 4, 4, out),
        49 | 55 => |data, w, h, out| d::decode_astc(data, w, h, 5, 5, out),
        50 | 56 => |data, w, h, out| d::decode_astc(data, w, h, 6, 6, out),
        51 | 57 => |data, w, h, out| d::decode_astc(data, w, h, 8, 8, out),
        52 | 58 => |data, w, h, out| d::decode_astc(data, w, h, 10, 10, out),
        53 | 59 => |data, w, h, out| d::decode_astc(data, w, h, 12, 12, out),
        _ => return None,
    })
}

/// A BGRA8 level at half the size, each texel the mean of up to four.
fn half_level(px: &[u32], w: u32, h: u32) -> (Vec<u32>, u32, u32) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Vec::with_capacity((nw * nh) as usize);
    for y in 0..nh {
        for x in 0..nw {
            let mut sum = [0u32; 4];
            let mut n = 0;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (sx, sy) = (x * 2 + dx, y * 2 + dy);
                if sx < w && sy < h {
                    for (s, c) in sum.iter_mut().zip(px[(sy * w + sx) as usize].to_le_bytes()) {
                        *s += c as u32;
                    }
                    n += 1;
                }
            }
            out.push(u32::from_le_bytes(sum.map(|s| (s / n) as u8)));
        }
    }
    (out, nw, nh)
}

fn bgra_bytes(px: &[u32]) -> Vec<u8> {
    px.iter().flat_map(|p| p.to_le_bytes()).collect()
}

/// A texture's levels as the GPU takes them: Unity's layout kept (face after face, each with its mip chain, row 0 =
/// the bottom), the pixel formats WebGPU lacks converted to RGBA8, crunched DXT decoded to DXT blocks, the mobile
/// formats decoded to BGRA8. An error for the formats without a path (BC sizes not a multiple of 4, ASTC HDR).
pub fn texture_levels(t: &TextureData, w: &mut PackWriter) -> Result<TextureT, String> {
    let (width, height) = (t.width.max(1), t.height.max(1));
    let block4 = width % 4 == 0 && height % 4 == 0;
    let texture = |faces, layers, mips, format, srgb, levels| TextureT { name: t.name.clone(), width, height, faces, layers, mips, format, srgb, filter: t.filter, wrap_u: t.wrap_u, wrap_v: t.wrap_v, aniso: t.aniso, levels, render_target: None };
    let name = crate::assets::texture_format_name(t.format);
    if let Some(decode) = mobile_decoder(t.format) {
        let (faces, mips) = (t.faces.max(1), t.mip_count.max(1));
        let face_bytes: usize = (0..mips).map(|l| t.level_size(l).unwrap_or(0)).sum();
        let mut levels = Vec::new();
        for face in 0..faces {
            let mut off = face as usize * face_bytes;
            for level in 0..mips {
                let size = t.level_size(level).ok_or("no level size")?;
                let (lw, lh) = ((width >> level).max(1), (height >> level).max(1));
                let data = t.data.get(off..off + size).ok_or("texture data short")?;
                off += size;
                let mut px = vec![0u32; (lw * lh) as usize];
                decode(data, lw as usize, lh as usize, &mut px).map_err(|e| format!("{name}: {e}"))?;
                levels.push(LevelT { face, level, width: lw, height: lh, bytes_per_row: lw * 4, rows: lh, data: w.blob(&bgra_bytes(&px)) });
            }
        }
        let (faces, layers) = if t.array { (1, faces) } else { (faces, 0) };
        return Ok(texture(faces, layers, mips, TexFormat::Bgra8, t.srgb, levels));
    }
    // ETC_RGB4Crunched / ETC2_RGBA8Crunched: the decoder reads the first level; the smaller ones are box-filtered from it
    if matches!(t.format, 64 | 65) {
        if t.faces.max(1) != 1 || t.array {
            return Err(format!("{name} with {} faces", t.faces));
        }
        let mut px = vec![0u32; (width * height) as usize];
        texture2ddecoder::decode_unity_crunch(&t.data, width as usize, height as usize, &mut px).map_err(|e| format!("{name}: {e}"))?;
        let mips = t.mip_count.max(1);
        let (mut lw, mut lh) = (width, height);
        let mut levels = Vec::new();
        for level in 0..mips {
            levels.push(LevelT { face: 0, level, width: lw, height: lh, bytes_per_row: lw * 4, rows: lh, data: w.blob(&bgra_bytes(&px)) });
            (px, lw, lh) = half_level(&px, lw, lh);
        }
        return Ok(texture(1, 0, mips, TexFormat::Bgra8, t.srgb, levels));
    }
    // DXT1Crunched / DXT5Crunched: the image data is a .crn file
    if matches!(t.format, 28 | 29) {
        if !block4 {
            return Err(format!("crunched {width} x {height}: not a multiple of 4 (BC upload)"));
        }
        let d = crate::crunch::decode(&t.data)?;
        let h = &d.header;
        if (h.width, h.height) != (width, height) || h.faces != t.faces.max(1) {
            return Err(format!("crunched {}x{}x{} vs the texture's {width}x{height}x{}", h.width, h.height, h.faces, t.faces));
        }
        let format = if d.block_bytes == 8 { TexFormat::Bc1 } else { TexFormat::Bc3 };
        let mut levels = Vec::new();
        for face in 0..h.faces {
            for level in 0..h.levels {
                let (lw, lh) = ((width >> level).max(1), (height >> level).max(1));
                let (bx, by) = (lw.div_ceil(4), lh.div_ceil(4));
                let data = w.blob(&d.levels[level as usize][face as usize]);
                levels.push(LevelT { face, level, width: bx * 4, height: by * 4, bytes_per_row: bx * d.block_bytes, rows: by, data });
            }
        }
        return Ok(texture(h.faces, 0, h.levels, format, t.srgb, levels));
    }
    type Conv = Option<fn(&[u8]) -> Vec<u8>>;
    let (format, convert): (TexFormat, Conv) = match t.format {
        10 if block4 => (TexFormat::Bc1, None),
        12 if block4 => (TexFormat::Bc3, None),
        25 if block4 => (TexFormat::Bc7, None),
        26 if block4 => (TexFormat::Bc4, None),
        27 if block4 => (TexFormat::Bc5, None),
        24 if block4 => (TexFormat::Bc6h, None),
        4 => (TexFormat::Rgba8, None),
        3 => (TexFormat::Rgba8, Some(|d: &[u8]| d.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect())),
        5 => (TexFormat::Rgba8, Some(|d: &[u8]| d.chunks_exact(4).flat_map(|c| [c[1], c[2], c[3], c[0]]).collect())),
        14 => (TexFormat::Bgra8, None),
        // A8_UNORM samples (0, 0, 0, a)
        1 => (TexFormat::Rgba8, Some(|d: &[u8]| d.iter().flat_map(|&a| [0, 0, 0, a]).collect())),
        63 => (TexFormat::R8, None),
        62 => (TexFormat::Rg8, None),
        17 => (TexFormat::Rgba16f, None),
        f => return Err(format!("format {} not uploaded", crate::assets::texture_format_name(f))),
    };
    let faces = t.faces.max(1);
    let mips = t.mip_count.max(1);
    let face_bytes: usize = (0..mips).map(|l| t.level_size(l).unwrap_or(0)).sum();
    let mut levels = Vec::new();
    for face in 0..faces {
        let mut off = face as usize * face_bytes;
        for level in 0..mips {
            let size = t.level_size(level).ok_or("no level size")?;
            let (lw, lh) = ((width >> level).max(1), (height >> level).max(1));
            let data = t.data.get(off..off + size).ok_or("texture data short")?;
            off += size;
            let converted = convert.map(|c| c(data));
            let bytes = converted.as_deref().unwrap_or(data);
            let (bpr, rows, ew, eh) = if format.block_compressed() {
                let bs = if matches!(format, TexFormat::Bc1 | TexFormat::Bc4) { 8 } else { 16 };
                (lw.div_ceil(4) * bs, lh.div_ceil(4), lw.div_ceil(4) * 4, lh.div_ceil(4) * 4)
            } else {
                let bpp = match format {
                    TexFormat::R8 => 1,
                    TexFormat::Rg8 => 2,
                    TexFormat::Rgba16f => 8,
                    _ => 4,
                };
                (lw * bpp, lh, lw, lh)
            };
            levels.push(LevelT { face, level, width: ew, height: eh, bytes_per_row: bpr, rows, data: w.blob(bytes) });
        }
    }
    // a Texture2DArray's slices are laid out as a cubemap's faces
    let (faces, layers) = if t.array { (1, faces) } else { (faces, 0) };
    let srgb = t.srgb && matches!(format, TexFormat::Bc1 | TexFormat::Bc3 | TexFormat::Bc7 | TexFormat::Rgba8 | TexFormat::Bgra8);
    Ok(texture(faces, layers, mips, format, srgb, levels))
}

/// A RenderTexture asset as a pack texture without levels ([`crate::pack::RenderTargetT`]); a colour format other than
/// R8G8B8A8 (UNorm / sRGB) or R16G16B16A16_SFloat comes with a note of how it is drawn.
pub fn render_texture(rt: &Value) -> (TextureT, Option<String>) {
    let cf = rt.i("m_ColorFormat");
    let (format, srgb, note) = match cf {
        8 => (TexFormat::Rgba8, rt.i("m_SRGB") != 0, None),
        4 => (TexFormat::Rgba8, true, None),
        48 => (TexFormat::Rgba16f, false, None),
        // R32G32B32A32_SFloat: WebGPU's core filters no 32-bit float
        52 => (TexFormat::Rgba16f, false, Some(format!("GraphicsFormat {cf} drawn as R16G16B16A16_SFloat"))),
        // R16G16B16A16_SNorm: WebGPU has no 16-bit normalized formats (the camera's copy is clamped)
        28 => (TexFormat::Rgba16f, false, Some(format!("GraphicsFormat {cf} (R16G16B16A16_SNorm) drawn as R16G16B16A16_SFloat, clamped to [-1, 1]"))),
        f => (TexFormat::Rgba8, rt.i("m_SRGB") != 0, Some(format!("GraphicsFormat {f} drawn as R8G8B8A8"))),
    };
    let ts = rt.get("m_TextureSettings");
    let setting = |k: &str, d: i64| ts.and_then(|s| s.get(k)).map_or(d, |v| v.as_i64());
    let tex = TextureT {
        name: rt.get("m_Name").and_then(|n| n.as_str()).unwrap_or("").to_string(),
        width: rt.i("m_Width").max(1) as u32,
        height: rt.i("m_Height").max(1) as u32,
        faces: 1,
        layers: 0,
        mips: 1,
        format,
        srgb,
        filter: setting("m_FilterMode", 1),
        wrap_u: setting("m_WrapU", 1),
        wrap_v: setting("m_WrapV", 1),
        aniso: setting("m_Aniso", 0),
        levels: Vec::new(),
        render_target: Some(crate::pack::RenderTargetT {
            color_format: cf,
            depth_bits: match (rt.get("m_DepthFormat"), rt.i("m_DepthStencilFormat")) {
                (Some(_), _) => match rt.i("m_DepthFormat") {
                    0 => 0,
                    1 => 16,
                    _ => 24,
                },
                // Unity 2021.2+: a GraphicsFormat (90 D16_UNorm, 91 D24_UNorm, 92 D24_UNorm_S8_UInt, 93 D32_SFloat,
                // 94 D32_SFloat_S8_UInt)
                (None, 90) => 16,
                (None, 91 | 92) => 24,
                (None, 93 | 94) => 32,
                (None, _) => 0,
            },
            samples: rt.i("m_AntiAliasing").max(1) as u32,
            video: None,
        }),
    };
    (tex, note)
}

/// A shader object's parsed form and one platform's programs (decompressed once per shader).
pub(crate) struct ShaderPrograms {
    pub desc: ShaderDesc,
    pub blob: Option<shader::PlatformBlob>,
}

/// A pass waiting for the Android bundle's GLSL (its Windows program failed).
#[derive(Debug, Clone)]
pub struct Pending {
    pub material: usize,
    /// the pass's place among the material's drawn passes, and how many grabs came before it
    pub at: usize,
    pub grabs_at: usize,
    pub shader_ref: ObjRef,
    pub shader: String,
    pub pass: usize,
    pub enabled: Vec<String>,
    pub state: RenderStateDesc,
    pub light_mode: String,
    pub why: String,
}

pub(crate) struct Builder<'a> {
    pub win: &'a AssetBundle,
    /// the Android bundle, parsed on the first GLSL program needed
    android_src: Option<&'a [u8]>,
    android: Option<Result<AssetBundle, String>>,
    /// the Android parse's (LZMA, tables) ms
    pub android_ms: Option<(f64, f64)>,
    pub out: PackTables,
    pub writer: PackWriter,
    mesh_index: HashMap<ObjRef, usize>,
    collider_meshes: HashMap<ObjRef, Option<pack::ColliderMeshT>>,
    texture_index: HashMap<ObjRef, Option<usize>>,
    pub material_index: HashMap<ObjRef, usize>,
    /// [`Builder::material_patched`]'s, by (material, patch label)
    patched_index: HashMap<(ObjRef, &'static str), usize>,
    shader_index: HashMap<ObjRef, usize>,
    /// GLSL programs by (shader path id, subprogram)
    program_index: HashMap<(i64, usize), Result<usize, String>>,
    /// DXBC programs by (shader path id, vertex, pixel, geometry, (hull, domain) subprogram)
    dxbc_index: HashMap<(i64, usize, usize, Option<usize>, Option<(usize, usize)>), Result<usize, String>>,
    /// programs by (vertex, fragment, compute WGSL, reflection JSON): identical conversions share one
    program_texts: HashMap<(String, String, String, String), usize>,
    windows_cache: HashMap<i64, Option<Rc<ShaderPrograms>>>,
    android_cache: HashMap<i64, Option<Rc<ShaderPrograms>>>,
    /// Request::shaders
    pub shaders: Option<String>,
    pub dxbc_ms: f64,
    /// (shader, pass) failed on every path, logged once
    failures: std::collections::HashSet<(String, usize)>,
    pub controller_index: HashMap<ObjRef, Option<usize>>,
    pub clip_index: HashMap<ObjRef, Option<usize>>,
    android_shaders: Option<HashMap<i64, ObjRef>>,
    pub convert_ms: f64,
    pub anim_ms: f64,
    pub crunch_ms: f64,
    pub text_ms: f64,
    scripts: HashMap<ObjRef, String>,
    fonts: HashMap<ObjRef, Result<Font, String>>,
    pub game_version: Option<String>,
    /// a pass whose Windows program fails waits for [`crate::convert::Conversion::finish`]
    pub defer_glsl: bool,
    pub pending: Vec<Pending>,
    /// material property names by the low 28 bits of their CRC-32 (anim.rs)
    pub property_names: Option<HashMap<u32, String>>,
    video_index: HashMap<ObjRef, Option<usize>>,
    /// (video, `.resource` path, offset, size), read once the bundle is decoded to its end
    pub video_streams: Vec<(usize, String, u64, u64)>,
    pub now: &'a dyn Fn() -> f64,
    builtin_caster: Option<usize>,
    /// SetMaterialProperty's run-time keywords per material
    pub switch_keywords: HashMap<ObjRef, Vec<String>>,
    /// the engine's run-time keywords, for every material ([`engine_switches`])
    pub engine_switches: Vec<String>,
    pub pixel_lights: bool,
    /// ShadowCaster passes waiting for [`Builder::resolve_casters`]: (material, shader, pass, the material's keywords
    /// and floats, light mode)
    caster_pending: Vec<(usize, ObjRef, usize, Vec<String>, Vec<(String, f32)>, String)>,
    /// VideoPlayer MaterialOverride copies: (copy, source material)
    override_copies: Vec<(usize, usize)>,
}

/// The engine's per-object keywords the requested prefabs need variants of ([`crate::pack::ENGINE_KEYWORDS`]).
pub fn engine_switches(win: &AssetBundle, prefabs: &[String]) -> Vec<String> {
    let lights: Vec<Value> = prefabs
        .iter()
        .filter_map(|name| win.find(name))
        .filter_map(|r| Prefab::load(win, r).ok())
        .flat_map(|pf| pf.nodes.into_iter().flat_map(|n| n.components.into_iter()))
        .filter(|(c, _)| *c == class::LIGHT)
        .filter_map(|(_, r)| win.read(r).ok())
        .collect();
    let mut out = Vec::new();
    // a point or spot light
    if lights.iter().any(|v| matches!(v.i("m_Type"), 0 | 2)) {
        out.push("VERTEXLIGHT_ON".to_string());
    }
    // a directional light casting shadows
    if lights.iter().any(|v| v.i("m_Type") == 1 && v.get("m_Shadows").is_some_and(|s| s.i("m_Type") != 0)) {
        out.push("SHADOWS_SCREEN".to_string());
    }
    out
}

/// Request::keywords by material.
pub fn switch_keywords(win: &AssetBundle, keywords: &[(String, String)]) -> HashMap<ObjRef, Vec<String>> {
    let mut out: HashMap<ObjRef, Vec<String>> = HashMap::new();
    for (asset, kw) in keywords {
        if let Some(r) = win.find(asset) {
            push_unique(out.entry(r).or_default(), kw.clone());
        }
    }
    out
}

impl<'a> Builder<'a> {
    pub fn new(win: &'a AssetBundle, android: Option<&'a [u8]>, now: &'a dyn Fn() -> f64) -> Builder<'a> {
        Builder {
            win,
            android_src: android,
            android: None,
            android_ms: None,
            out: PackTables { version: pack::VERSION, android: android.is_some(), ..Default::default() },
            writer: PackWriter::default(),
            mesh_index: HashMap::new(),
            collider_meshes: HashMap::new(),
            texture_index: HashMap::new(),
            material_index: HashMap::new(),
            patched_index: HashMap::new(),
            shader_index: HashMap::new(),
            program_index: HashMap::new(),
            dxbc_index: HashMap::new(),
            program_texts: HashMap::new(),
            windows_cache: HashMap::new(),
            android_cache: HashMap::new(),
            shaders: None,
            dxbc_ms: 0.0,
            failures: Default::default(),
            controller_index: HashMap::new(),
            clip_index: HashMap::new(),
            android_shaders: None,
            convert_ms: 0.0,
            anim_ms: 0.0,
            crunch_ms: 0.0,
            text_ms: 0.0,
            scripts: HashMap::new(),
            fonts: HashMap::new(),
            game_version: None,
            defer_glsl: false,
            pending: Vec::new(),
            property_names: None,
            video_index: HashMap::new(),
            video_streams: Vec::new(),
            now,
            builtin_caster: None,
            switch_keywords: HashMap::new(),
            engine_switches: Vec::new(),
            pixel_lights: false,
            caster_pending: Vec::new(),
            override_copies: Vec::new(),
        }
    }

    /// The waiting ShadowCaster passes, converted only when the engine draws casters: a program samples the camera's
    /// depth texture, or a directional light casts shadows.
    pub fn resolve_casters(&mut self) {
        let pending = std::mem::take(&mut self.caster_pending);
        let depth = self.out.programs.iter().any(|p| p.reflection.textures.iter().any(|t| t.name == "_CameraDepthTexture" || t.name == "_LastCameraDepthTexture"));
        let shadows = self.engine_switches.iter().any(|k| k == "SHADOWS_SCREEN");
        if !depth && !shadows {
            return;
        }
        for (mi, sref, pi, keywords, floats, light_mode) in pending {
            let Some(win) = self.windows_shader(sref) else { continue };
            let Some(p) = win.desc.subshaders.first().and_then(|(_, ps)| ps.get(pi)).cloned() else { continue };
            let caster = self.caster_pass(sref, &win, &p, pi, &keywords, &floats, &light_mode);
            if let Some(m) = self.out.materials.get_mut(mi) {
                m.caster = caster;
            }
        }
    }

    /// A drawn pass's programs per combination of the switchable keywords its variants use (at most 4; the material's
    /// other keywords as saved); empty when it varies on none, every combination is `base`, or `base` is not a Windows
    /// program. The keywords used join `switches`.
    #[allow(clippy::too_many_arguments)]
    fn pass_variants(&mut self, sref: ObjRef, win: &ShaderPrograms, p: &shader::PassDesc, base: usize, saved: &[String], switchable: &[String], switches: &mut Vec<String>) -> Vec<crate::pack::VariantT> {
        if switchable.is_empty() || !self.out.programs.get(base).is_some_and(|x| x.reflection.d3d) {
            return Vec::new();
        }
        let used: std::collections::BTreeSet<&str> = p.variants.iter().flat_map(|v| v.keywords.iter().map(String::as_str)).collect();
        let keys: Vec<String> = switchable.iter().filter(|k| used.contains(k.as_str())).cloned().collect();
        if keys.is_empty() || keys.len() > 4 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for mask in 0u32..(1 << keys.len()) {
            let on: Vec<String> = keys.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, k)| k.clone()).collect();
            let mut kw: Vec<String> = saved.iter().filter(|k| !switchable.contains(k)).cloned().collect();
            kw.extend(on.iter().cloned());
            kw.push("DIRECTIONAL".into());
            kw.push("LIGHTPROBE_SH".into());
            match self.dxbc_pass(sref, win, p, &kw) {
                Ok((program, _)) => out.push(crate::pack::VariantT { on, program }),
                Err(why) => {
                    push_unique(&mut self.out.log, format!("{} keywords {on:?}: {why}; that combination draws the saved keywords' program", win.desc.name));
                    out.push(crate::pack::VariantT { on, program: base });
                }
            }
        }
        if out.iter().all(|v| v.program == base) {
            return Vec::new();
        }
        for k in keys {
            push_unique(switches, k);
        }
        switches.sort();
        out
    }

    /// A material's ShadowCaster pass as its depth-texture caster: its keywords plus SHADOWS_DEPTH, the Windows program
    /// unless the GLSL path is asked for; on failure the material casts nothing.
    #[allow(clippy::too_many_arguments)]
    fn caster_pass(&mut self, sref: ObjRef, win: &ShaderPrograms, p: &shader::PassDesc, pi: usize, keywords: &[String], floats: &[(String, f32)], light_mode: &str) -> Option<PassEntry> {
        let mut enabled: Vec<String> = keywords.to_vec();
        enabled.push("SHADOWS_DEPTH".into());
        let r = if self.shaders.as_deref() == Some("glsl") { self.glsl_pass(sref, pi, &enabled) } else { self.dxbc_pass(sref, win, p, &enabled) };
        match r {
            Ok((program, keywords)) => Some(PassEntry { program, state: render_state(&p.state, floats), light_mode: light_mode.to_string(), keywords, variants: Vec::new() }),
            Err(why) => {
                push_unique(&mut self.out.log, format!("{} pass {pi} (ShadowCaster): {why}; casts nothing into the depth texture", win.desc.name));
                None
            }
        }
    }

    /// The built-in VertexLit ShadowCaster ([`BUILTIN_CASTER_WGSL`]) with Unity's default state (Cull Back, ZWrite On,
    /// ZTest LEqual).
    fn builtin_caster(&mut self) -> PassEntry {
        let program = match self.builtin_caster {
            Some(p) => p,
            None => {
                let (vs, fs) = BUILTIN_CASTER_WGSL.split_once("// fragment\n").expect("two modules");
                let vertex = self.writer.blob(vs.as_bytes());
                let fragment = self.writer.blob(fs.as_bytes());
                let mat = |name: &str| crate::pack::Member { name: name.into(), offset: 0, kind: 'f', components: 16, count: 1, stride: 0 };
                let reflection = crate::pack::Reflection {
                    blocks: vec![
                        crate::pack::Block { name: "UnityPerDraw".into(), binding: crate::glsl::FIRST_UNITY_BLOCK_BINDING, size: 64, members: vec![mat("unity_ObjectToWorld")], vertex: true, fragment: false },
                        crate::pack::Block { name: "UnityPerFrame".into(), binding: crate::glsl::FIRST_UNITY_BLOCK_BINDING + 1, size: 64, members: vec![mat("unity_MatrixVP")], vertex: true, fragment: false },
                    ],
                    inputs: vec![crate::pack::VertexInput { name: "in_POSITION0".into(), location: 0, components: 3, kind: 'f' }],
                    outputs: vec![(0, 4)],
                    d3d: true,
                    ..Default::default()
                };
                self.out.programs.push(Program { shader: BUILTIN_CASTER_NAME.into(), vertex, fragment, compute: None, reflection });
                let p = self.out.programs.len() - 1;
                self.builtin_caster = Some(p);
                p
            }
        };
        let state = RenderStateDesc { blend: None, color_mask: 15, zwrite: true, ztest: 4, cull: 2, offset: (0.0, 0.0), stencil: None };
        PassEntry { program, state, light_mode: "ShadowCaster".into(), keywords: vec!["SHADOWS_DEPTH".into()], variants: Vec::new() }
    }

    /// A VideoClip: its metadata now, its bytes once the `.resource` stream is decoded ([`Builder::video_streams`]).
    fn video(&mut self, r: ObjRef) -> Option<usize> {
        if let Some(i) = self.video_index.get(&r) {
            return *i;
        }
        let result = match self.win.read(r) {
            Ok(c) => {
                let res = c.get("m_ExternalResources");
                let source = res.map_or("", |s| s.s("m_Source")).to_string();
                let (offset, size) = res.map_or((0, 0), |s| (s.i("m_Offset").max(0) as u64, s.i("m_Size").max(0) as u64));
                let path = c.s("m_OriginalPath");
                let container = path.rsplit_once('.').map_or("", |(_, e)| e).to_ascii_lowercase();
                if size == 0 || source.is_empty() {
                    self.out.log.push(format!("video {:?}: no data", c.s("m_Name")));
                    None
                } else {
                    self.out.videos.push(crate::pack::VideoT {
                        name: c.s("m_Name").to_string(),
                        data: Default::default(),
                        container,
                        width: c.i("Width").max(0) as u32,
                        height: c.i("Height").max(0) as u32,
                        frame_rate: c.get("m_FrameRate").map_or(0.0, |v| v.as_f64()),
                        frame_count: c.i("m_FrameCount").max(0) as u64,
                        srgb: c.i("m_sRGB") != 0,
                    });
                    let i = self.out.videos.len() - 1;
                    self.video_streams.push((i, source, offset, size));
                    Some(i)
                }
            }
            Err(e) => {
                self.out.log.push(format!("video {r:?}: {e}"));
                None
            }
        };
        self.video_index.insert(r, result);
        result
    }

    fn mesh(&mut self, r: ObjRef) -> Option<usize> {
        if let Some(i) = self.mesh_index.get(&r) {
            return Some(*i);
        }
        match MeshData::load(self.win, r) {
            Ok(m) => {
                if m.skin_note {
                    self.out.log.push(format!("mesh {:?}: compressed skin weights not decoded (drawn unskinned)", m.name));
                }
                let i = self.push_mesh(&m);
                self.mesh_index.insert(r, i);
                Some(i)
            }
            Err(e) => {
                self.out.log.push(format!("mesh {r:?}: {e}"));
                None
            }
        }
    }

    /// A MeshCollider's mesh (`p` its m_Mesh in file `file`) as collision data: the positions and the triangle-list
    /// submeshes' triangles (what the cooked PhysX mesh holds), once per mesh.
    fn collider_mesh(&mut self, file: usize, p: &Value) -> Option<pack::ColliderMeshT> {
        let Some(r) = self.win.resolve(file, p) else { return self.win.builtin(file, p).map(pack::ColliderMeshT::Builtin) };
        if let Some(m) = self.collider_meshes.get(&r) {
            return m.clone();
        }
        let m = match MeshData::load(self.win, r) {
            Ok(m) => {
                let mut tris: Vec<u8> = Vec::new();
                for s in m.submeshes.iter().filter(|s| s.topology == 0) {
                    let (a, n) = (s.first_index as usize, s.index_count as usize - s.index_count as usize % 3);
                    for &i in m.indices.get(a..a + n).unwrap_or(&[]) {
                        tris.extend_from_slice(&((i as i64 + s.base_vertex as i64).max(0) as u32).to_le_bytes());
                    }
                }
                let pos: Vec<f32> = m.positions.iter().flatten().copied().collect();
                Some(pack::ColliderMeshT::Data { positions: self.writer.floats(&pos), triangles: self.writer.blob(&tris) })
            }
            Err(e) => {
                self.out.log.push(format!("collider mesh {r:?}: {e}"));
                None
            }
        };
        self.collider_meshes.insert(r, m.clone());
        m
    }

    fn push_mesh(&mut self, m: &MeshData) -> usize {
        let vertices = self.writer.blob(&mesh_vertices(m));
        let mut idx = Vec::with_capacity(m.indices.len() * 4);
        for i in &m.indices {
            idx.extend_from_slice(&i.to_le_bytes());
        }
        let indices = self.writer.blob(&idx);
        let skin = (!m.skin_indices.is_empty()).then(|| {
            let mut sv = Vec::with_capacity(m.vertex_count * 32);
            for (ix, wt) in m.skin_indices.iter().zip(&m.skin_weights) {
                for i in ix {
                    sv.extend_from_slice(&i.to_le_bytes());
                }
                for w in wt {
                    sv.extend_from_slice(&w.to_le_bytes());
                }
            }
            let bind: Vec<f32> = m.bind_poses.iter().flatten().copied().collect();
            crate::pack::SkinT { vertices: self.writer.blob(&sv), bind_poses: self.writer.floats(&bind), bones: m.bind_poses.len() as u32, influences: m.skin_influences }
        });
        // triangles and points (MeshTopology 5, drawn only by point-input geometry programs); lines and quads are not drawn
        let drawn: Vec<&crate::assets::SubMesh> = m.submeshes.iter().filter(|s| s.topology == 0 || s.topology == 5).collect();
        self.out.meshes.push(MeshT {
            name: m.name.clone(),
            vertex_count: m.vertex_count as u32,
            vertices,
            indices,
            submeshes: drawn.iter().map(|s| (s.first_index, s.index_count, s.base_vertex)).collect(),
            points: drawn.iter().map(|s| s.topology == 5).collect(),
            skin,
        });
        self.out.meshes.len() - 1
    }

    fn script_class(&mut self, mb: &Value, file: usize) -> String {
        let Some(r) = mb.get("m_Script").and_then(|p| self.win.resolve(file, p)) else { return String::new() };
        if let Some(s) = self.scripts.get(&r) {
            return s.clone();
        }
        let s = self.win.read(r).map(|v| v.s("m_ClassName").to_string()).unwrap_or_default();
        self.scripts.insert(r, s.clone());
        s
    }

    /// A TextMeshPro component baked into a mesh (text.rs) and its materials: the component's, then each extra font's.
    fn text_mesh(&mut self, tmp: &Value, file: usize, rect: [f32; 4], node: &str) -> Result<(usize, Vec<Option<usize>>), String> {
        let t0 = (self.now)();
        let win = self.win;
        let font_ref = tmp.get("m_fontAsset").and_then(|p| win.resolve(file, p)).ok_or("no font asset")?;
        let mut fonts = vec![load_font(win, &mut self.fonts, font_ref)?];
        let params = crate::text::TextParams::from_value(tmp);
        let mut missing = Vec::new();
        let quads = crate::text::layout(&params, rect, &mut fonts, &mut |r| load_font(win, &mut self.fonts, r).ok(), &mut missing);
        if !missing.is_empty() {
            self.out.log.push(format!("text {node:?}: no glyph for {:?} in {}", missing.iter().collect::<String>(), fonts[0].name));
        }
        let mesh = crate::text::mesh(&quads, fonts.len(), &format!("text {node}"));
        let mi = self.push_mesh(&mesh);
        let mut materials = vec![tmp.get("m_sharedMaterial").and_then(|p| self.win.resolve(file, p)).and_then(|m| self.material(m))];
        for f in &fonts[1..] {
            materials.push(f.material.and_then(|m| self.material(m)));
        }
        self.out.stats.texts += 1;
        self.text_ms += (self.now)() - t0;
        Ok((mi, materials))
    }

    fn texture(&mut self, r: ObjRef) -> Option<usize> {
        if let Some(i) = self.texture_index.get(&r) {
            return *i;
        }
        let c = self.win.class_of(r);
        // a CustomRenderTexture without an update material is a plain RenderTexture (one its shader updates is not drawn)
        let plain_crt = c == class::CUSTOM_RENDER_TEXTURE && self.win.read(r).is_ok_and(|v| v.get("m_Material").and_then(|p| self.win.resolve(r.0, p)).is_none());
        let result = if c == class::RENDER_TEXTURE || plain_crt {
            match self.win.read(r) {
                Ok(v) => {
                    let (t, note) = render_texture(&v);
                    if let Some(n) = note {
                        self.out.log.push(format!("render texture {:?}: {n}", t.name));
                    }
                    self.out.stats.render_textures += 1;
                    self.out.textures.push(t);
                    Some(self.out.textures.len() - 1)
                }
                Err(e) => {
                    self.out.log.push(format!("texture {r:?}: {e}"));
                    None
                }
            }
        } else if c != class::TEXTURE_2D && c != class::CUBEMAP && c != class::TEXTURE_2D_ARRAY {
            self.out.log.push(format!("texture {r:?}: class {} not drawn yet", class::name(c)));
            None
        } else {
            let t0 = (self.now)();
            let loaded = TextureData::load(self.win, r).map_err(|e| e.to_string());
            let crunched = loaded.as_ref().is_ok_and(|t| matches!(t.format, 28 | 29));
            let levels = loaded.and_then(|t| texture_levels(&t, &mut self.writer).map_err(|e| format!("{}: {e}", t.name)));
            if crunched {
                self.crunch_ms += (self.now)() - t0;
                self.out.stats.crunched += 1;
            }
            match levels {
                Ok(t) => {
                    self.out.stats.texture_bytes += t.levels.iter().map(|l| l.data.len as usize).sum::<usize>();
                    self.out.textures.push(t);
                    Some(self.out.textures.len() - 1)
                }
                Err(e) => {
                    self.out.log.push(format!("texture {r:?}: {e}"));
                    None
                }
            }
        };
        self.texture_index.insert(r, result);
        result
    }

    /// The Android bundle's shader with the Windows one's path id: its parsed form and GLES3 programs.
    fn android_shader(&mut self, shader_ref: ObjRef) -> Option<Rc<ShaderPrograms>> {
        if let Some(s) = self.android_cache.get(&shader_ref.1) {
            return s.clone();
        }
        if self.android.is_none() {
            let bytes = self.android_src?;
            let t0 = (self.now)();
            let b = crate::bundle::Bundle::parse_nodes(bytes, &crate::keep_serialized);
            let t1 = (self.now)();
            let ab = b.and_then(|b| AssetBundle::from_bundle(b, &crate::keep_serialized)).map_err(|e| e.to_string());
            if let Err(e) = &ab {
                self.out.log.push(format!("Android bundle: {e}"));
            }
            self.android_ms = Some((t1 - t0, (self.now)() - t1));
            self.android = Some(ab);
        }
        let a = self.android.as_ref()?.as_ref().ok()?;
        let map = self.android_shaders.get_or_insert_with(|| a.objects().filter(|(_, o)| o.class_id == class::SHADER).map(|(fi, o)| (o.path_id, (fi, o.path_id))).collect());
        let s = map.get(&shader_ref.1).copied().and_then(|r| a.read(r).ok()).map(|v| {
            let blob = shader::platform_blobs(&v).unwrap_or_default().into_iter().find(|b| b.platform == shader::PLATFORM_GLES3);
            Rc::new(ShaderPrograms { desc: ShaderDesc::from_value(&v), blob })
        });
        self.android_cache.insert(shader_ref.1, s.clone());
        s
    }

    /// A Windows bundle's shader: its parsed form and D3D11 programs.
    fn windows_shader(&mut self, shader_ref: ObjRef) -> Option<Rc<ShaderPrograms>> {
        if let Some(s) = self.windows_cache.get(&shader_ref.1) {
            return s.clone();
        }
        let s = self.win.read(shader_ref).ok().map(|v| {
            let blob = shader::platform_blobs(&v).unwrap_or_default().into_iter().find(|b| b.platform == shader::PLATFORM_D3D11);
            Rc::new(ShaderPrograms { desc: ShaderDesc::from_value(&v), blob })
        });
        self.windows_cache.insert(shader_ref.1, s.clone());
        s
    }

    /// A converted program's index: an earlier identical program's (another keyword variant compiling to the same code,
    /// or a shader copy: the first one's name labels both), else the new one's.
    fn push_program(&mut self, shader: &str, converted: crate::pack::Converted) -> usize {
        let reflection = serde_json::to_string(&converted.reflection).unwrap_or_default();
        let key = (converted.vertex_wgsl, converted.fragment_wgsl, converted.compute_wgsl, reflection);
        if let Some(&i) = self.program_texts.get(&key) {
            return i;
        }
        let vertex = self.writer.blob(key.0.as_bytes());
        let fragment = self.writer.blob(key.1.as_bytes());
        let compute = (!key.2.is_empty()).then(|| self.writer.blob(key.2.as_bytes()));
        self.out.programs.push(Program { shader: shader.to_string(), vertex, fragment, compute, reflection: converted.reflection });
        let i = self.out.programs.len() - 1;
        self.program_texts.insert(key, i);
        i
    }

    /// A pass of the Windows shader as a DXBC -> WGSL program (cached by its stages' subprograms): the program and the
    /// variants' keywords.
    fn dxbc_pass(&mut self, sref: ObjRef, win: &ShaderPrograms, pass: &shader::PassDesc, enabled: &[String]) -> Result<(usize, Vec<String>), String> {
        let blob = win.blob.as_ref().ok_or("no D3D11 programs")?;
        let mono: Vec<shader::Variant> = pass.variants.iter().filter(|v| !v.keywords.iter().any(|k| shader::is_stereo_keyword(k))).cloned().collect();
        let tess = if mono.iter().any(|v| v.stage == "hull" || v.stage == "domain") {
            let hs = shader::pick_variant(&mono, "hull", &[shader::gpu::DX11_HULL_SM50], enabled).ok_or("no D3D11 hull variant")?;
            let ds = shader::pick_variant(&mono, "domain", &[shader::gpu::DX11_DOMAIN_SM50], enabled).ok_or("no D3D11 domain variant")?;
            Some((hs, ds))
        } else {
            None
        };
        let vs = shader::pick_variant(&mono, "vertex", &[shader::gpu::DX11_VERTEX_SM40, shader::gpu::DX11_VERTEX_SM50], enabled).ok_or("no D3D11 vertex variant")?;
        let ps = shader::pick_variant(&mono, "fragment", &[shader::gpu::DX11_PIXEL_SM40, shader::gpu::DX11_PIXEL_SM50], enabled).ok_or("no D3D11 pixel variant")?;
        let gs = if mono.iter().any(|v| v.stage == "geometry") {
            Some(shader::pick_variant(&mono, "geometry", &[shader::gpu::DX11_GEOMETRY_SM40, shader::gpu::DX11_GEOMETRY_SM50], enabled).ok_or("no D3D11 geometry variant")?)
        } else {
            None
        };
        let key = (sref.1, vs.blob_index, ps.blob_index, gs.map(|g| g.blob_index), tess.map(|(hs, ds)| (hs.blob_index, ds.blob_index)));
        let mut keywords = vs.keywords.clone();
        keywords.extend(ps.keywords.iter().filter(|k| !vs.keywords.contains(k)).cloned());
        if let Some(r) = self.dxbc_index.get(&key) {
            return r.clone().map(|i| (i, keywords));
        }
        let t0 = (self.now)();
        let res = (|| -> Result<crate::pack::Converted, String> {
            let code = |v: &shader::Variant| -> Result<Vec<u8>, String> {
                let raw = blob.entry(v.blob_index).ok_or("subprogram missing")?;
                let sp = shader::parse_subprogram(raw).map_err(|e| e.to_string())?;
                shader::dxbc_container(&sp.code).map(|c| c.to_vec()).ok_or_else(|| "no DXBC container".to_string())
            };
            let params = |v: &shader::Variant| -> Result<crate::dxbc::Params, String> {
                match (&v.params, v.param_blob) {
                    // Unity 2019: inline; 2021.2+: a platform blob entry + the stage's common parameters
                    (Some(p), _) => crate::dxbc::params_2019(p, &|i| pass.name_of(i)),
                    (None, Some(pb)) => shader::params_2021(blob.entry(pb).ok_or("parameter entry missing")?, v.common.as_deref(), &|i| pass.name_of(i)),
                    (None, None) => Err("no parameters".to_string()),
                }
            };
            match (tess, gs) {
                (Some((hs, ds)), gs) => {
                    let (gc, gp) = match gs {
                        Some(gs) => (Some(code(gs)?), Some(params(gs)?)),
                        None => (None, None),
                    };
                    crate::dxbc::convert_dxbc_tess(&code(vs)?, &code(hs)?, &code(ds)?, gc.as_deref(), &code(ps)?, &params(vs)?, &params(hs)?, &params(ds)?, gp.as_ref(), &params(ps)?).map_err(|e| format!("tessellation (WebGPU has none), not emulated: {e}"))
                }
                // ("(WebGPU has none)": the GLSL path refuses these stages too, the caller does not wait for it)
                (None, Some(gs)) => crate::dxbc::convert_dxbc_geometry(&code(vs)?, &code(gs)?, &code(ps)?, &params(vs)?, &params(gs)?, &params(ps)?).map_err(|e| format!("geometry stage (WebGPU has none), not emulated: {e}")),
                (None, None) => crate::dxbc::convert_dxbc(&code(vs)?, &code(ps)?, &params(vs)?, &params(ps)?).map_err(|e| e.to_string()),
            }
        })();
        self.dxbc_ms += (self.now)() - t0;
        let r = res.map(|converted| {
            self.out.stats.programs_ok += 1;
            self.out.stats.programs_dxbc += 1;
            self.push_program(&win.desc.name, converted)
        });
        // (the caller counts a failure: the GLSL path may still draw the pass)
        self.dxbc_index.insert(key, r.clone());
        r.map(|i| (i, keywords))
    }

    /// Pass `pi` of the Android bundle's shader as a GLES3 -> WGSL program (cached by subprogram).
    fn glsl_pass(&mut self, sref: ObjRef, pi: usize, enabled: &[String]) -> Result<(usize, Vec<String>), String> {
        let a = self.android_shader(sref).ok_or(if self.android_src.is_none() { "no Android bundle (GLSL)" } else { "shader not in the Android bundle" })?;
        let p = a.desc.subshaders.first().and_then(|(_, ps)| ps.get(pi)).ok_or("the Android shader lacks the pass")?;
        let mono: Vec<shader::Variant> = p.variants.iter().filter(|v| !v.keywords.iter().any(|k| shader::is_stereo_keyword(k))).cloned().collect();
        let pool = if mono.iter().any(|v| shader::gpu::is_gles(v.gpu_type)) { &mono } else { &p.variants };
        let var = shader::pick_variant(pool, "vertex", &[2, 3, 4], enabled).ok_or("no GLES variant")?;
        let key = (sref.1, var.blob_index);
        if let Some(r) = self.program_index.get(&key) {
            return r.clone().map(|i| (i, var.keywords.clone()));
        }
        let t0 = (self.now)();
        let code = a.blob.as_ref().and_then(|g| g.entry(var.blob_index)).and_then(|raw| shader::parse_subprogram(raw).ok());
        let res = match code {
            Some(c) => glsl::convert_gles3(&String::from_utf8_lossy(&c.code)).map_err(|e| e.to_string()),
            None => Err("no GLES program".to_string()),
        };
        self.convert_ms += (self.now)() - t0;
        let r = res.map(|converted| {
            self.out.stats.programs_ok += 1;
            self.out.stats.programs_glsl += 1;
            self.push_program(&a.desc.name, converted)
        });
        self.program_index.insert(key, r.clone());
        r.map(|i| (i, var.keywords.clone()))
    }

    /// The waiting passes from the Android bundle's GLSL, each inserted at its place among its material's passes (the
    /// grabs after it move one on).
    pub fn resolve_pending(&mut self, pending: Vec<Pending>) {
        let mut inserted: HashMap<usize, usize> = HashMap::new();
        let glsl_only = self.shaders.as_deref() == Some("glsl");
        for p in pending {
            match self.glsl_pass(p.shader_ref, p.pass, &p.enabled) {
                Ok((program, keywords)) => {
                    if !glsl_only {
                        push_unique(&mut self.out.stats.glsl_fallbacks, format!("{} pass {}: {}", p.shader, p.pass, p.why));
                    }
                    let shift = inserted.entry(p.material).or_insert(0);
                    let m = &mut self.out.materials[p.material];
                    let at = (p.at + *shift).min(m.passes.len());
                    m.passes.insert(at, PassEntry { program, state: p.state, light_mode: p.light_mode, keywords, variants: Vec::new() });
                    for g in m.grabs.iter_mut().skip(p.grabs_at) {
                        g.before += 1;
                    }
                    *shift += 1;
                }
                Err(glsl_why) => {
                    let both = if glsl_only { glsl_why } else { format!("DXBC: {}; GLSL: {glsl_why}", p.why) };
                    self.note_failure(&p.shader, p.pass, &both);
                    self.out.materials[p.material].problem = Some(format!("pass {}: {both}", p.pass));
                }
            }
        }
    }

    /// A shader pass no path draws: logged and counted once per (shader, pass).
    fn note_failure(&mut self, shader: &str, pass: usize, why: &str) {
        if self.failures.insert((shader.to_string(), pass)) {
            self.out.stats.programs_failed += 1;
            self.out.log.push(format!("{shader} pass {pass}: {why}"));
        }
    }

    pub fn material(&mut self, r: ObjRef) -> Option<usize> {
        self.material_patched(r, None)
    }

    /// The material as a mod leaves it before drawing: `patch` (when given) applied before its passes' state and queue
    /// are resolved, converted once per label.
    pub fn material_patched(&mut self, r: ObjRef, patch: Option<&MaterialPatch>) -> Option<usize> {
        let cached = match patch {
            None => self.material_index.get(&r),
            Some(p) => self.patched_index.get(&(r, p.label)),
        };
        if let Some(i) = cached {
            return Some(*i);
        }
        let mut data = match MaterialData::load(self.win, r) {
            Ok(d) => d,
            Err(e) => {
                self.out.log.push(format!("material {r:?}: {e}"));
                return None;
            }
        };
        self.out.stats.materials += 1;
        let win_shader = data.shader.and_then(|s| self.windows_shader(s));
        if let Some(p) = patch {
            for &(name, value) in p.floats {
                if !win_shader.as_ref().is_some_and(|s| s.desc.props.iter().any(|q| q.name == name && matches!(q.kind, 2 | 3))) {
                    continue;
                }
                match data.floats.iter_mut().find(|(n, _)| n == name) {
                    Some(e) => e.1 = value,
                    None => data.floats.push((name.to_owned(), value)),
                }
            }
            data.render_queue = p.queue;
        }
        let shader = data.shader.zip(win_shader.as_ref()).map(|(sref, s)| match self.shader_index.get(&sref) {
            Some(i) => *i,
            None => {
                self.out.shaders.push(ShaderT { name: s.desc.name.clone(), props: s.desc.props.clone() });
                let i = self.out.shaders.len() - 1;
                self.shader_index.insert(sref, i);
                i
            }
        });
        let mut entry = MaterialEntry {
            name: data.name.clone(),
            shader,
            queue: win_shader.as_ref().map(|s| data.queue(&s.desc)).unwrap_or(2000),
            passes: Vec::new(),
            textures: Vec::new(),
            floats: data.floats.clone(),
            colors: data.colors.clone(),
            keywords: data.keywords.clone(),
            problem: None,
            grabs: Vec::new(),
            caster: None,
            switches: Vec::new(),
            add: None,
            vertex_lit: Vec::new(),
        };
        // the camera depth texture draws the opaque queues' ShadowCaster passes
        let opaque = entry.queue <= 2500;
        for (name, env) in data.textures.clone() {
            let t = env.texture.and_then(|t| self.texture(t));
            entry.textures.push(TexEnv { name, texture: t, scale: env.scale, offset: env.offset });
        }
        match data.shader.zip(win_shader) {
            None => entry.problem = Some("no shader".into()),
            Some((sref, win)) => {
                let mut enabled: Vec<String> = data.keywords.clone();
                enabled.push("DIRECTIONAL".into());
                enabled.push("LIGHTPROBE_SH".into());
                let glsl_only = self.shaders.as_deref() == Some("glsl");
                let dxbc_only = self.shaders.as_deref() == Some("dxbc");
                let casts = !data.disabled_passes.iter().any(|d| d.eq_ignore_ascii_case("ShadowCaster"));
                let mut switchable: Vec<String> = self.switch_keywords.get(&r).cloned().unwrap_or_default();
                switchable.extend(self.engine_switches.iter().cloned());
                switchable.sort();
                switchable.dedup();
                let mut caster_found = false;
                if let Some((_, passes)) = win.desc.subshaders.first() {
                    for (pi, p) in passes.iter().enumerate() {
                        // (tags are serialized upper-case)
                        let light_mode = p.tags.iter().find(|(k, _)| k.eq_ignore_ascii_case("LightMode")).map(|(_, v)| v.clone()).unwrap_or_default();
                        if p.kind == 2 {
                            entry.grabs.push(pack::GrabT { before: entry.passes.len(), name: p.texture_name.clone() });
                            continue;
                        }
                        let disabled = data.disabled_passes.iter().any(|d| d.eq_ignore_ascii_case(&light_mode));
                        // the subshader's first ShadowCaster pass, converted at the build's end (resolve_casters)
                        if p.kind == 0 && light_mode.eq_ignore_ascii_case("ShadowCaster") {
                            if opaque && !disabled && !caster_found {
                                caster_found = true;
                                self.caster_pending.push((self.out.materials.len(), sref, pi, data.keywords.clone(), data.floats.clone(), light_mode.clone()));
                            }
                            continue;
                        }
                        if p.kind == 1 && p.use_name.eq_ignore_ascii_case(BUILTIN_CASTER_PASS) {
                            if opaque && !caster_found && casts {
                                caster_found = true;
                                entry.caster = Some(self.builtin_caster());
                            }
                            continue;
                        }
                        // the first ForwardAdd pass as its POINT variant, for per-pixel point lights
                        if p.kind == 0 && light_mode.eq_ignore_ascii_case("ForwardAdd") {
                            if self.pixel_lights && !disabled && entry.add.is_none() && !glsl_only {
                                let mut kw = data.keywords.clone();
                                kw.push("POINT".into());
                                match self.dxbc_pass(sref, &win, p, &kw) {
                                    Ok((program, keywords)) => entry.add = Some(PassEntry { program, state: render_state(&p.state, &data.floats), light_mode: light_mode.clone(), keywords, variants: Vec::new() }),
                                    Err(why) => push_unique(&mut self.out.log, format!("{} pass {pi} (ForwardAdd POINT): {why}; no per-pixel point lights on it", win.desc.name)),
                                }
                            }
                            continue;
                        }
                        // a "Vertex" pass: drawn only by cameras rendering with the legacy VertexLit path
                        if p.kind == 0 && light_mode.eq_ignore_ascii_case("Vertex") && !glsl_only && !disabled {
                            match self.dxbc_pass(sref, &win, p, &data.keywords) {
                                Ok((program, keywords)) => entry.vertex_lit.push(PassEntry { program, state: render_state(&p.state, &data.floats), light_mode: light_mode.clone(), keywords, variants: Vec::new() }),
                                Err(why) => push_unique(&mut self.out.log, format!("{} pass {pi} (Vertex, for VertexLit cameras): {why}", win.desc.name)),
                            }
                            continue;
                        }
                        if disabled || SKIPPED_LIGHT_MODES.iter().any(|m| m.eq_ignore_ascii_case(&light_mode)) {
                            continue;
                        }
                        // another UsePass ("Shader/PASSNAME"): not followed
                        if p.kind == 1 {
                            let pass_name = p.use_name.rsplit('/').next().unwrap_or("");
                            if !SKIPPED_LIGHT_MODES.iter().any(|m| m.eq_ignore_ascii_case(pass_name)) {
                                push_unique(&mut self.out.log, format!("{}: UsePass {:?} not followed", win.desc.name, p.use_name));
                            }
                            continue;
                        }
                        let dxbc = if glsl_only { Err("GLSL path requested".to_string()) } else { self.dxbc_pass(sref, &win, p, &enabled) };
                        let program = match dxbc {
                            Ok(x) => Some(x),
                            Err(why) if dxbc_only || why.contains("(WebGPU has none)") => {
                                entry.problem = Some(format!("pass {pi}: {why}"));
                                self.note_failure(&win.desc.name, pi, &why);
                                None
                            }
                            Err(why) if self.defer_glsl => {
                                self.pending.push(Pending {
                                    material: self.out.materials.len(),
                                    at: entry.passes.len(),
                                    grabs_at: entry.grabs.len(),
                                    shader_ref: sref,
                                    shader: win.desc.name.clone(),
                                    pass: pi,
                                    enabled: enabled.clone(),
                                    state: render_state(&p.state, &data.floats),
                                    light_mode: light_mode.clone(),
                                    why,
                                });
                                None
                            }
                            Err(why) => match self.glsl_pass(sref, pi, &enabled) {
                                Ok(x) => {
                                    if !glsl_only {
                                        push_unique(&mut self.out.stats.glsl_fallbacks, format!("{} pass {pi}: {why}", win.desc.name));
                                    }
                                    Some(x)
                                }
                                Err(glsl_why) => {
                                    let both = if glsl_only { glsl_why } else { format!("DXBC: {why}; GLSL: {glsl_why}") };
                                    self.note_failure(&win.desc.name, pi, &both);
                                    entry.problem = Some(format!("pass {pi}: {both}"));
                                    None
                                }
                            },
                        };
                        let Some((program, keywords)) = program else { continue };
                        let variants = self.pass_variants(sref, &win, p, program, &data.keywords, &switchable, &mut entry.switches);
                        entry.passes.push(PassEntry { program, state: render_state(&p.state, &data.floats), light_mode, keywords, variants });
                    }
                    // no ShadowCaster pass of its own: Unity takes the Fallback shader's (the built-in ones: VertexLit's)
                    let has_caster_pass = passes.iter().any(|p| (p.kind == 0 && p.tags.iter().any(|(k, v)| k.eq_ignore_ascii_case("LightMode") && v.eq_ignore_ascii_case("ShadowCaster"))) || (p.kind == 1 && p.use_name.eq_ignore_ascii_case(BUILTIN_CASTER_PASS)));
                    if opaque && !has_caster_pass && builtin_fallback_casts(&win.desc.fallback) && casts {
                        entry.caster = Some(self.builtin_caster());
                    }
                }
            }
        }
        self.out.materials.push(entry);
        let i = self.out.materials.len() - 1;
        match patch {
            None => self.material_index.insert(r, i),
            Some(p) => self.patched_index.insert((r, p.label), i),
        };
        Some(i)
    }

    pub fn prefab(&mut self, root: ObjRef) -> Vec<NodeT> {
        let pf = match Prefab::load(self.win, root) {
            Ok(p) => p,
            Err(e) => {
                self.out.log.push(format!("prefab {root:?}: {e}"));
                return Vec::new();
            }
        };
        let mut nodes = Vec::new();
        // the skinned renderers' bones
        let transform_node: HashMap<ObjRef, usize> = pf
            .nodes
            .iter()
            .enumerate()
            .flat_map(|(i, n)| n.components.iter().filter(|(c, _)| *c == class::TRANSFORM || *c == class::RECT_TRANSFORM).map(move |(_, r)| (*r, i)))
            .collect();
        for n in &pf.nodes {
            let mut renderers = Vec::new();
            for r in &n.renderers {
                let kind = match r.kind {
                    RendererKind::Mesh => "mesh",
                    RendererKind::Skinned => "skinned",
                    RendererKind::Particles => "particles",
                    RendererKind::Other(_) => "other",
                };
                let mesh = if matches!(r.kind, RendererKind::Mesh) {
                    match (r.mesh, r.builtin_mesh) {
                        (Some(m), _) => self.mesh(m).map(MeshRef::Bundle),
                        (None, Some(b)) => Some(MeshRef::Builtin(b)),
                        _ => None,
                    }
                } else {
                    None
                };
                // (a skinned renderer's `mesh` stays None: drawn once the engine skins it)
                let skinned = match (&r.kind, r.mesh) {
                    (RendererKind::Skinned, Some(m)) => self.mesh(m).map(|mesh| crate::pack::SkinnedT {
                        mesh,
                        bones: r.bones.iter().map(|b| b.and_then(|b| transform_node.get(&b).copied())).collect(),
                        root: r.root_bone.and_then(|b| transform_node.get(&b).copied()),
                        bounds: r.aabb,
                        quality: r.quality,
                        update_when_offscreen: r.update_when_offscreen,
                    }),
                    _ => None,
                };
                let materials = if mesh.is_some() || skinned.is_some() { r.materials.iter().map(|m| m.and_then(|m| self.material(m))).collect() } else { Vec::new() };
                if skinned.is_some() {
                    self.out.stats.skinned += 1;
                }
                renderers.push(RendererT { mesh, materials, kind: kind.into(), enabled: r.enabled, skinned, cast_shadows: r.cast_shadows, receive_shadows: r.receive_shadows });
            }
            // TextMeshPro: the text baked into the MeshRenderer it fills at run time
            for &(cid, cref) in &n.components {
                if cid != class::MONO_BEHAVIOUR {
                    continue;
                }
                let Ok(mb) = self.win.read(cref) else { continue };
                if self.script_class(&mb, cref.0) != "TextMeshPro" {
                    continue;
                }
                let rect = n.components.iter().find(|(c, _)| *c == class::RECT_TRANSFORM).and_then(|(_, r)| self.win.read(*r).ok()).map_or([0.0, 0.0, 0.0, 0.0], |rt| {
                    let (size, pivot) = (rt.get("m_SizeDelta").map_or([0.0; 3], |v| v.vec3()), rt.get("m_Pivot").map_or([0.5; 3], |v| v.vec3()));
                    [-pivot[0] * size[0], -pivot[1] * size[1], size[0], size[1]]
                });
                match self.text_mesh(&mb, cref.0, rect, &n.name) {
                    Ok((mesh, materials)) => {
                        // the game's TMP shows nothing from 1.42.1 on (pack::text_drawn)
                        let shown = pack::text_drawn(self.game_version.as_deref());
                        if !shown && !self.out.log.iter().any(|l| l.starts_with("text not drawn")) {
                            self.out.log.push(format!("text not drawn: Beat Saber {} (TextMeshPro fails from {:?})", self.game_version.as_deref().unwrap_or("?"), pack::TMP_TEXT_FAILS_FROM));
                        }
                        let enabled = mb.i("m_Enabled") != 0 && shown;
                        // TMP's MeshRenderer: the node's mesh renderer without a mesh
                        let slot = n.renderers.iter().position(|r| matches!(r.kind, RendererKind::Mesh) && r.mesh.is_none() && r.builtin_mesh.is_none());
                        match slot {
                            Some(i) => {
                                let r = &mut renderers[i];
                                r.mesh = Some(MeshRef::Bundle(mesh));
                                r.materials = materials;
                                r.kind = "text".into();
                                r.enabled = r.enabled && enabled;
                            }
                            // else one with Unity's defaults (casting on, receiving)
                            None => renderers.push(RendererT { mesh: Some(MeshRef::Bundle(mesh)), materials, kind: "text".into(), enabled, skinned: None, cast_shadows: 1, receive_shadows: true }),
                        }
                    }
                    Err(e) => self.out.log.push(format!("text {:?}: {e}", n.name)),
                }
            }
            let other = n.components.iter().map(|(c, _)| *c).filter(|c| ![class::TRANSFORM, class::RECT_TRANSFORM, class::MESH_FILTER, class::MESH_RENDERER, class::ANIMATOR, class::LIGHT].contains(c)).collect();
            let lights = n.components.iter().filter(|(c, _)| *c == class::LIGHT).filter_map(|(_, r)| self.win.read(*r).ok()).map(|v| light(&v)).collect();
            let camera = n.components.iter().find(|(c, _)| *c == class::CAMERA).and_then(|&(_, r)| {
                let v = self.win.read(r).ok()?;
                let target = v.get("m_TargetTexture").and_then(|p| self.win.resolve(r.0, p)).and_then(|t| self.texture(t));
                Some(camera(&v, target))
            });
            let probe = n.components.iter().find(|(c, _)| *c == class::REFLECTION_PROBE).and_then(|&(_, r)| {
                let v = self.win.read(r).ok()?;
                let custom = if v.get("m_Mode").map(|m| m.as_i64()) == Some(2) { v.get("m_CustomBakedTexture").and_then(|p| self.win.resolve(r.0, p)).and_then(|t| self.texture(t)) } else { None };
                Some(probe(&v, custom))
            });
            let force_field = n.components.iter().find(|(c, _)| *c == class::PARTICLE_SYSTEM_FORCE_FIELD).and_then(|&(_, r)| {
                let v = self.win.read(r).ok()?;
                let pm = v.get("m_Parameters")?;
                let mut params = crate::psys::psys_value(pm);
                params["vectorField"] = serde_json::json!(pm.get("m_VectorField").is_some_and(|p| p.i("m_PathID") != 0));
                Some(crate::pack::ForceFieldT { enabled: v.i("m_Enabled") != 0, params })
            });
            // MeshCollider 64, BoxCollider 65, SphereCollider 135, CapsuleCollider 136
            let mut colliders = Vec::new();
            for &(c, r) in n.components.iter().filter(|(c, _)| [64, 65, 135, 136].contains(c)) {
                let Ok(v) = self.win.read(r) else { continue };
                let mesh = if c == 64 { v.get("m_Mesh").and_then(|p| self.collider_mesh(r.0, p)) } else { None };
                colliders.push(pack::ColliderT {
                    class: c,
                    enabled: v.i("m_Enabled") != 0,
                    trigger: v.i("m_IsTrigger") != 0,
                    convex: v.i("m_Convex") != 0,
                    center: v.get("m_Center").map_or([0.0; 3], |x| x.vec3()),
                    size: v.get("m_Size").map_or([1.0; 3], |x| x.vec3()),
                    radius: v.get("m_Radius").map_or(0.5, |x| x.as_f64() as f32),
                    height: v.get("m_Height").map_or(2.0, |x| x.as_f64() as f32),
                    direction: v.get("m_Direction").map_or(1, |x| x.as_i64()),
                    mesh,
                });
            }
            nodes.push(NodeT {
                name: n.name.clone(),
                parent: n.parent,
                active: n.active,
                position: n.position,
                rotation: n.rotation,
                scale: n.scale,
                renderers,
                animator: None,
                other,
                lights,
                particle: None,
                video: None,
                layer: n.layer.clamp(0, 31) as u32,
                camera,
                probe,
                force_field,
                colliders,
            });
        }
        // ParticleSystems: links (sub-emitters, force fields, collision planes) are node indices in the prefab
        let win = self.win;
        let node_of = |r: ObjRef| pf.nodes.iter().position(|n| n.components.iter().any(|(_, c)| *c == r));
        for (ni, n) in pf.nodes.iter().enumerate() {
            let Some(&(_, ps_ref)) = n.components.iter().find(|(c, _)| *c == class::PARTICLE_SYSTEM) else { continue };
            let Ok(ps) = win.read(ps_ref) else { continue };
            let rend_ref = n.components.iter().find(|(c, _)| *c == class::PARTICLE_SYSTEM_RENDERER).map(|(_, r)| *r);
            let rend = rend_ref.and_then(|r| win.read(r).ok());
            let link = |p: &Value| win.resolve(ps_ref.0, p).and_then(node_of).map_or(-1, |i| i as i64);
            let mut tag = crate::psys::particle_tag(&ps, rend.as_ref(), ni as i64, &link);
            // a module's PPtr list as node indices (-1: outside the prefab; null: an empty slot)
            let node_list = |module: &str, field: &str| -> serde_json::Value {
                let list = ps.get(module).map(|m| m.arr(field)).unwrap_or(&[]);
                serde_json::Value::Array(list.iter().map(|p| win.resolve(ps_ref.0, p).map_or(serde_json::Value::Null, |r| serde_json::json!(node_of(r).map_or(-1, |i| i as i64)))).collect())
            };
            if tag["modules"]["ExternalForcesModule"].is_object() {
                tag["modules"]["ExternalForcesModule"]["influenceList"] = node_list("ExternalForcesModule", "influenceList");
            }
            if tag["modules"]["CollisionModule"].is_object() {
                tag["modules"]["CollisionModule"]["planes"] = node_list("CollisionModule", "m_Planes");
            }
            // a Mesh-shaped ShapeModule's mesh
            if tag["modules"]["ShapeModule"]["type"].as_i64() == Some(6) {
                let mesh = ps.get("ShapeModule").and_then(|s| s.get("m_Mesh")).and_then(|p| self.win.resolve(ps_ref.0, p));
                if let Some(m) = mesh.and_then(|m| MeshData::load(self.win, m).ok()) {
                    tag["modules"]["ShapeModule"]["mesh"] = crate::psys::shape_mesh(&m);
                }
            }
            let (mut material, mut trail_material, mut meshes) = (None, None, Vec::new());
            if let (Some(r), Some(rr)) = (&rend, rend_ref) {
                material = r.arr("m_Materials").first().and_then(|m| win.resolve(rr.0, m)).and_then(|m| self.material(m));
                // the TrailModule's material: the second slot
                if tag["modules"]["TrailModule"].is_object() {
                    trail_material = r.arr("m_Materials").get(1).and_then(|m| win.resolve(rr.0, m)).and_then(|m| self.material(m));
                }
                for key in ["m_Mesh", "m_Mesh1", "m_Mesh2", "m_Mesh3"] {
                    if let Some(m) = r.get(key).and_then(|p| win.resolve(rr.0, p)) {
                        if let Some(i) = self.mesh(m) {
                            meshes.push(MeshRef::Bundle(i));
                        }
                    } else if let Some(b) = r.get(key).and_then(|p| win.builtin(rr.0, p)) {
                        meshes.push(MeshRef::Builtin(b));
                    }
                }
            }
            nodes[ni].particle = Some(crate::pack::ParticleT { tag, material, meshes, trail_material });
        }
        // VideoPlayers: the RenderTexture (2) and MaterialOverride (3) modes are drawn, not the camera planes / API only
        for (ni, n) in pf.nodes.iter().enumerate() {
            let Some(&(_, vref)) = n.components.iter().find(|(c, _)| *c == class::VIDEO_PLAYER) else { continue };
            let Ok(vp) = self.win.read(vref) else { continue };
            let render_mode = vp.i("m_RenderMode");
            let enabled = vp.i("m_Enabled") != 0;
            // (m_DataSource 1: a URL)
            let video = if vp.i("m_DataSource") == 0 { vp.get("m_VideoClip").and_then(|p| self.win.resolve(vref.0, p)).and_then(|c| self.video(c)) } else { None };
            let mut target_texture = if render_mode == 2 { vp.get("m_TargetTexture").and_then(|p| self.win.resolve(vref.0, p)).and_then(|t| self.texture(t)) } else { None };
            // MaterialOverride: the clip plays into the texture property m_TargetMaterialProperty ("_MainTex" when empty)
            // of m_TargetMaterialRenderer (none: the GameObject's first Renderer); here a render texture of the clip's
            // size set on per-renderer copies of its materials
            if render_mode == 3 && enabled {
                if let Some(v) = video {
                    let renderer_classes = [class::MESH_RENDERER, class::SKINNED_MESH_RENDERER, class::PARTICLE_SYSTEM_RENDERER];
                    let target = match vp.get("m_TargetMaterialRenderer").and_then(|p| self.win.resolve(vref.0, p)) {
                        Some(cref) => pf.nodes.iter().enumerate().find_map(|(tn, t)| t.components.iter().filter(|(c, _)| renderer_classes.contains(c)).position(|(_, r)| *r == cref).map(|ri| (tn, ri))),
                        None => (!nodes[ni].renderers.is_empty()).then_some((ni, 0)),
                    };
                    let prop = match vp.s("m_TargetMaterialProperty") {
                        "" => "_MainTex".to_string(),
                        s => s.to_string(),
                    };
                    match target.filter(|&(tn, ri)| nodes[tn].renderers.get(ri).is_some_and(|r| r.materials.iter().any(|m| m.is_some()))) {
                        Some((tn, ri)) => {
                            let clip = &self.out.videos[v];
                            self.out.textures.push(crate::pack::TextureT {
                                name: format!("{} (VideoPlayer)", n.name),
                                width: clip.width.max(1),
                                height: clip.height.max(1),
                                faces: 1,
                                layers: 0,
                                mips: 1,
                                format: crate::pack::TexFormat::Rgba8,
                                srgb: clip.srgb,
                                filter: 1,
                                wrap_u: 1,
                                wrap_v: 1,
                                aniso: 1,
                                levels: Vec::new(),
                                render_target: Some(crate::pack::RenderTargetT { color_format: if clip.srgb { 4 } else { 8 }, depth_bits: 0, samples: 1, video: Some(v) }),
                            });
                            let ti = self.out.textures.len() - 1;
                            target_texture = Some(ti);
                            for slot in 0..nodes[tn].renderers[ri].materials.len() {
                                let Some(m) = nodes[tn].renderers[ri].materials[slot] else { continue };
                                let mut copy = self.out.materials[m].clone();
                                match copy.textures.iter_mut().find(|t| t.name == prop) {
                                    Some(t) => t.texture = Some(ti),
                                    None => copy.textures.push(crate::pack::TexEnv { name: prop.clone(), texture: Some(ti), scale: [1.0, 1.0], offset: [0.0, 0.0] }),
                                }
                                self.out.materials.push(copy);
                                let ci = self.out.materials.len() - 1;
                                nodes[tn].renderers[ri].materials[slot] = Some(ci);
                                self.override_copies.push((ci, m));
                                // the copy's waiting ShadowCaster pass
                                let pending: Vec<_> = self.caster_pending.iter().filter(|e| e.0 == m).cloned().collect();
                                for mut e in pending {
                                    e.0 = ci;
                                    self.caster_pending.push(e);
                                }
                            }
                        }
                        None => self.out.log.push(format!("video player {:?}: MaterialOverride target renderer not found (or without materials): not drawn", n.name)),
                    }
                }
            }
            if enabled && (target_texture.is_none() || video.is_none()) {
                self.out.log.push(format!("video player {:?}: render mode {render_mode}, data source {} not drawn", n.name, vp.i("m_DataSource")));
            }
            // the game shows an sRGB clip's frames sRGB-decoded: the RenderTexture is kept sRGB so the copied (encoded)
            // frames sample linear
            if let (Some(t), Some(v)) = (target_texture, video) {
                if self.out.videos[v].srgb {
                    self.out.textures[t].srgb = true;
                }
                if let Some(rt) = self.out.textures[t].render_target.as_mut() {
                    rt.video = Some(v);
                }
            }
            nodes[ni].video = Some(crate::pack::VideoPlayerT {
                video,
                enabled,
                play_on_awake: vp.i("m_PlayOnAwake") != 0,
                looping: vp.i("m_Looping") != 0,
                speed: vp.get("m_PlaybackSpeed").map_or(1.0, |v| v.as_f64() as f32),
                render_mode,
                target_texture,
                aspect: vp.i("m_AspectRatio"),
            });
        }
        for (ni, n) in pf.nodes.iter().enumerate() {
            for (cid, cref) in &n.components {
                if *cid != class::ANIMATOR {
                    continue;
                }
                let Ok(a) = self.win.read(*cref) else { continue };
                let controller = a.get("m_Controller").and_then(|p| self.win.resolve(cref.0, p)).and_then(|c| self.controller(c));
                let avatar = a.get("m_Avatar").and_then(|p| self.win.resolve(cref.0, p)).and_then(|av| self.avatar(av));
                nodes[ni].animator = Some(AnimatorT { controller, enabled: a.i("m_Enabled") != 0, paths: crate::anim::subtree_paths(&nodes, ni), avatar });
            }
        }
        nodes
    }
}

/// The prefabs, materials and textures the events use, by container name.
pub(crate) fn build(b: &mut Builder, prefabs: &[String], materials: &[String], textures: &[String]) {
    for name in prefabs {
        if b.out.prefabs.contains_key(name) {
            continue;
        }
        match b.win.find(name) {
            Some(r) if b.win.class_of(r) == class::GAME_OBJECT => {
                let nodes = b.prefab(r);
                b.out.prefabs.insert(name.clone(), nodes);
            }
            _ => b.out.log.push(format!("prefab {name}: not in the bundle")),
        }
    }
    for name in materials {
        match b.win.find(name) {
            Some(r) if b.win.class_of(r) == class::MATERIAL => {
                if let Some(i) = b.material(r) {
                    b.out.material_names.insert(name.clone(), i);
                }
            }
            _ => b.out.log.push(format!("material {name}: not in the bundle")),
        }
    }
    // every container material the prefabs use too (SetMaterialProperty targets them by name)
    for (name, f, p) in &b.win.container {
        if let Some(i) = b.material_index.get(&(*f, *p)) {
            b.out.material_names.insert(name.clone(), *i);
        }
    }
    // the events set the material asset, not a MaterialOverride copy
    for &(copy, source) in &b.override_copies {
        if let Some(name) = materials.iter().find(|n| b.out.material_names.get(*n) == Some(&source)) {
            b.out.log.push(format!("material {name}: a VideoPlayer's MaterialOverride copy (material {copy}) does not follow its events"));
        }
    }
    for name in textures {
        match b.win.find(name) {
            Some(r) => {
                if let Some(i) = b.texture(r) {
                    b.out.texture_names.insert(name.clone(), i);
                }
            }
            None => b.out.log.push(format!("texture {name}: not in the bundle")),
        }
    }
    b.resolve_casters();
}

/// The tables' last steps once every pass is known: the undrawn materials logged, unread properties dropped, counts.
pub(crate) fn finish_tables(out: &mut PackTables) {
    out.stats.materials_drawn = out.materials.iter().filter(|m| !m.passes.is_empty()).count();
    let undrawn: Vec<String> = out
        .materials
        .iter()
        .filter(|m| m.passes.is_empty())
        .filter_map(|m| m.problem.as_ref().map(|p| format!("material {} ({}): {p}", m.name, m.shader.and_then(|s| out.shaders.get(s)).map_or("", |s| s.name.as_str()))))
        .collect();
    out.log.extend(undrawn);
    trim_properties(out);
    out.stats.meshes = out.meshes.len();
    out.stats.textures = out.textures.len();
    out.stats.clips = out.clips.len();
}

/// Drops the material and shader properties no program of theirs reads (uniforms are filled by name: the others never
/// reach the GPU; Poiyomi materials save ~1000 values each).
fn trim_properties(out: &mut PackTables) {
    use std::collections::HashSet;
    let program_names = |p: &Program| -> Vec<String> {
        let mut v: Vec<String> = p.reflection.blocks.iter().flat_map(|b| b.members.iter().map(|m| m.name.clone())).collect();
        v.extend(p.reflection.textures.iter().map(|t| t.name.clone()));
        v
    };
    let mut by_shader: HashMap<usize, HashSet<String>> = HashMap::new();
    for m in out.materials.iter_mut() {
        // every program the material can draw with (some properties are read only by a caster / ForwardAdd / Vertex pass)
        let entries = m.passes.iter().chain(m.caster.iter()).chain(m.add.iter()).chain(m.vertex_lit.iter());
        let programs: Vec<usize> = entries.flat_map(|p| std::iter::once(p.program).chain(p.variants.iter().map(|v| v.program))).collect();
        let used: HashSet<String> = programs.iter().flat_map(|&p| program_names(&out.programs[p])).collect();
        // `<tex>_ST` / `<tex>_TexelSize` members read a texture slot
        let keep = |n: &str| used.contains(n) || used.contains(&format!("{n}_ST")) || used.contains(&format!("{n}_TexelSize"));
        m.floats.retain(|(n, _)| keep(n));
        m.colors.retain(|(n, _)| keep(n));
        if let Some(s) = m.shader {
            by_shader.entry(s).or_default().extend(used);
        }
    }
    for (i, s) in out.shaders.iter_mut().enumerate() {
        let used = by_shader.remove(&i).unwrap_or_default();
        s.props.retain(|p| used.contains(&p.name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sv(val: f64, name: &str) -> Value {
        Value::Obj(vec![("val".into(), Value::Float(val)), ("name".into(), Value::Str(name.into()))])
    }

    fn op(comp: Value) -> Value {
        Value::Obj(vec![("pass".into(), sv(0.0, "_SOp")), ("fail".into(), sv(0.0, "<noninit>")), ("zFail".into(), sv(0.0, "<noninit>")), ("comp".into(), comp)])
    }

    fn obj(f: &[(&str, Value)]) -> Value {
        Value::Obj(f.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
    }

    #[test]
    fn stencil_from_the_generic_op() {
        // `Stencil { Ref [_SRef] Comp [_SComp] Pass [_SOp] }`: the face ops serialized as Always / Keep
        let unset = op(sv(8.0, "<noninit>"));
        let state = Value::Obj(vec![
            ("stencilOp".into(), op(sv(0.0, "_SComp"))),
            ("stencilOpFront".into(), unset.clone()),
            ("stencilOpBack".into(), unset),
            ("stencilReadMask".into(), sv(255.0, "<noninit>")),
            ("stencilWriteMask".into(), sv(255.0, "<noninit>")),
            ("stencilRef".into(), sv(0.0, "_SRef")),
        ]);
        let floats = vec![("_SComp".to_string(), 6.0), ("_SOp".to_string(), 0.0), ("_SRef".to_string(), 45.0)];
        let s = stencil_state(&state, &floats).expect("a stencil test");
        assert_eq!((s.reference, s.front, s.back), (45, [6, 0, 0, 0], [6, 0, 0, 0]));
        // comparison Disabled (0) / Always and Keep everywhere: no stencil state
        assert!(stencil_state(&state, &[("_SComp".into(), 0.0)]).is_none());
    }

    #[test]
    fn render_texture_asset() {
        let o = obj;
        let rt = o(&[
            ("m_Name", Value::Str("VideoTexture".into())),
            ("m_Width", Value::Int(1280)),
            ("m_Height", Value::Int(720)),
            ("m_AntiAliasing", Value::Int(1)),
            ("m_DepthFormat", Value::Int(2)),
            ("m_ColorFormat", Value::Int(8)),
            ("m_SRGB", Value::Bool(false)),
            ("m_TextureSettings", o(&[("m_FilterMode", Value::Int(1)), ("m_Aniso", Value::Int(0)), ("m_WrapU", Value::Int(1)), ("m_WrapV", Value::Int(1))])),
        ]);
        let (t, note) = render_texture(&rt);
        assert!(note.is_none());
        assert_eq!((t.name.as_str(), t.width, t.height, t.format, t.srgb, t.filter, t.wrap_u, t.levels.len()), ("VideoTexture", 1280, 720, TexFormat::Rgba8, false, 1, 1, 0));
        let r = t.render_target.unwrap();
        assert_eq!((r.color_format, r.depth_bits, r.samples), (8, 24, 1));
        // Unity 2021's depth GraphicsFormat
        let depth = |fields: &[(&str, Value)]| render_texture(&o(fields)).0.render_target.unwrap().depth_bits;
        assert_eq!(depth(&[("m_ColorFormat", Value::Int(0)), ("m_DepthStencilFormat", Value::Int(90))]), 16);
        assert_eq!(depth(&[("m_ColorFormat", Value::Int(8)), ("m_DepthStencilFormat", Value::Int(92))]), 24);
        assert_eq!(depth(&[("m_ColorFormat", Value::Int(8)), ("m_DepthStencilFormat", Value::Int(94))]), 32);
        assert_eq!(depth(&[("m_ColorFormat", Value::Int(8)), ("m_DepthStencilFormat", Value::Int(0))]), 0);
        assert_eq!(depth(&[("m_ColorFormat", Value::Int(8)), ("m_DepthFormat", Value::Int(0)), ("m_DepthStencilFormat", Value::Int(92))]), 0);
        // an unread colour format: R8G8B8A8, noted
        let (_, note) = render_texture(&o(&[("m_ColorFormat", Value::Int(74))]));
        assert!(note.is_some_and(|n| n.contains("74")));
        // R32G32B32A32_SFloat: half floats, noted
        let (t, note) = render_texture(&o(&[("m_ColorFormat", Value::Int(52))]));
        assert!(t.format == TexFormat::Rgba16f && note.is_some_and(|n| n.contains("52")));
        // a camera's rendering path (0 VertexLit; absent: -1, the player's)
        assert_eq!(camera(&o(&[("m_RenderingPath", Value::Int(0))]), None).rendering_path, 0);
        assert_eq!(camera(&o(&[]), None).rendering_path, -1);
    }

    #[test]
    fn camera_component() {
        let o = obj;
        let cam = o(&[
            ("m_Enabled", Value::Int(1)),
            ("m_ClearFlags", Value::Int(3)),
            ("m_BackGroundColor", o(&[("r", Value::Float(0.2)), ("g", Value::Float(0.4)), ("b", Value::Float(0.6)), ("a", Value::Float(0.0))])),
            ("m_NormalizedViewPortRect", o(&[("x", Value::Float(0.0)), ("y", Value::Float(0.25)), ("width", Value::Float(1.0)), ("height", Value::Float(0.5))])),
            ("near clip plane", Value::Float(0.5)),
            ("far clip plane", Value::Float(120.0)),
            ("field of view", Value::Float(40.0)),
            ("orthographic", Value::Bool(true)),
            ("orthographic size", Value::Float(25.0)),
            ("m_Depth", Value::Float(-1000.0)),
            ("m_CullingMask", o(&[("m_Bits", Value::Int(4294934519))])),
        ]);
        let c = camera(&cam, Some(3));
        assert_eq!((c.enabled, c.target, c.clear, c.culling_mask, c.orthographic), (true, Some(3), 3, 0xffff_7ff7, true));
        assert_eq!((c.ortho_size, c.fov, c.near, c.far, c.depth), (25.0, 40.0, 0.5, 120.0, -1000.0));
        assert_eq!((c.background, c.rect), ([0.2, 0.4, 0.6, 0.0], [0.0, 0.25, 1.0, 0.5]));
        // Unity's defaults where a field is missing
        let d = camera(&o(&[]), None);
        assert_eq!((d.enabled, d.clear, d.culling_mask, d.orthographic, d.fov, d.near, d.far, d.rect), (true, 1, u32::MAX, false, 60.0, 0.3, 1000.0, [0.0, 0.0, 1.0, 1.0]));
    }

    #[test]
    fn probe_component() {
        let o = obj;
        let v3 = |x: f64, y: f64, z: f64| o(&[("x", Value::Float(x)), ("y", Value::Float(y)), ("z", Value::Float(z))]);
        let p = o(&[
            ("m_Enabled", Value::Int(1)),
            ("m_Mode", Value::Int(1)),
            ("m_RefreshMode", Value::Int(1)),
            ("m_TimeSlicingMode", Value::Int(2)),
            ("m_Resolution", Value::Int(256)),
            ("m_BoxSize", v3(500.0, 500.0, 500.0)),
            ("m_BoxOffset", v3(0.0, 1.0, 0.0)),
            ("m_NearClip", Value::Float(0.3)),
            ("m_FarClip", Value::Float(5000.0)),
            ("m_ClearFlags", Value::Int(1)),
            ("m_BackGroundColor", o(&[("r", Value::Float(0.25)), ("g", Value::Float(0.5)), ("b", Value::Float(0.75)), ("a", Value::Float(0.0))])),
            ("m_CullingMask", o(&[("m_Bits", Value::Int(536887296))])),
            ("m_IntensityMultiplier", Value::Float(1.0)),
            ("m_HDR", Value::Bool(true)),
            ("m_BoxProjection", Value::Bool(false)),
            ("m_Importance", Value::Int(32767)),
        ]);
        let g = probe(&p, None);
        assert_eq!((g.enabled, g.mode, g.refresh, g.time_slicing, g.resolution, g.clear, g.culling_mask), (true, 1, 1, 2, 256, 1, (1 << 14) | (1 << 29)));
        assert_eq!((g.box_size, g.box_offset, g.near, g.far, g.intensity, g.hdr, g.box_projection, g.importance), ([500.0; 3], [0.0, 1.0, 0.0], 0.3, 5000.0, 1.0, true, false, 32767));
        assert_eq!((g.background, g.custom), ([0.25, 0.5, 0.75, 0.0], None));
        // a Custom probe keeps its cubemap; Unity's defaults where a field is missing
        let c = probe(&o(&[("m_Mode", Value::Int(2))]), Some(7));
        assert_eq!((c.mode, c.custom, c.resolution, c.culling_mask, c.hdr, c.clear), (2, Some(7), 128, u32::MAX, true, 1));
    }

    #[test]
    fn builtin_caster_validates() {
        // the VertexLit ShadowCaster's two modules, and which fallbacks cast with it
        let (vs, fs) = BUILTIN_CASTER_WGSL.split_once("// fragment\n").unwrap();
        crate::dxbc::validate(vs).unwrap();
        crate::dxbc::validate(fs).unwrap();
        assert!(builtin_fallback_casts("Diffuse") && builtin_fallback_casts("VertexLit") && builtin_fallback_casts("Legacy Shaders/Diffuse") && builtin_fallback_casts("Standard"));
        assert!(!builtin_fallback_casts("") && !builtin_fallback_casts("Transparent/Diffuse") && !builtin_fallback_casts("Legacy Shaders/Transparent/VertexLit") && !builtin_fallback_casts("TextMeshPro/Mobile/Distance Field"));
    }
}
