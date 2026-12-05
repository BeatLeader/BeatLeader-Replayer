//! Compiled programs inside a Unity Shader object.
//!
//! `Shader.compressedBlob` holds one LZ4 blob per `platforms` entry, split into segments; segment 0 starts with the
//! entry table (count, then offset, length, segment per entry). An entry is a serialized subprogram.
//!
//! The parsed form maps passes / keyword variants to entries: Unity 2019.4 lists `progVertex.m_SubPrograms[]` etc.
//! with inline parameters and keyword indices into the pass's `m_NameIndices`; Unity 2021.3 lists
//! `m_PlayerSubPrograms[tier][]` with `m_KeywordIndices` into the shader's `m_KeywordNames`, and GLES / Vulkan entries
//! carry both stages (only `progVertex` is filled).

use crate::reader::Reader;
use crate::value::Value;
use crate::Error;

// ShaderCompilerPlatform
pub const PLATFORM_D3D11: i64 = 4;
pub const PLATFORM_GLES3: i64 = 9;
pub const PLATFORM_VULKAN: i64 = 18;

/// ShaderGpuProgramType values the bundles use.
pub mod gpu {
    pub const GLES31_AEP: i64 = 2;
    pub const GLES31: i64 = 3;
    pub const GLES3: i64 = 4;
    /// GLSL text programs (`#version 300 es` / `310 es`).
    pub fn is_gles(t: i64) -> bool {
        (GLES31_AEP..=GLES3).contains(&t)
    }
    pub const DX11_VERTEX_SM40: i64 = 15;
    pub const DX11_VERTEX_SM50: i64 = 16;
    pub const DX11_PIXEL_SM40: i64 = 17;
    pub const DX11_PIXEL_SM50: i64 = 18;
    pub const DX11_GEOMETRY_SM40: i64 = 19;
    pub const DX11_GEOMETRY_SM50: i64 = 20;
    pub const DX11_HULL_SM50: i64 = 21;
    pub const DX11_DOMAIN_SM50: i64 = 22;
    pub const SPIRV: i64 = 25;
}

pub struct PlatformBlob {
    pub platform: i64,
    /// (offset, length, segment)
    pub entries: Vec<(usize, usize, usize)>,
    pub segments: Vec<Vec<u8>>,
}

impl PlatformBlob {
    pub fn entry(&self, index: usize) -> Option<&[u8]> {
        let &(off, len, seg) = self.entries.get(index)?;
        self.segments.get(seg)?.get(off..off + len)
    }
}

fn u32_rows(v: Option<&Value>) -> Vec<Vec<usize>> {
    match v {
        Some(Value::Array(rows)) => rows
            .iter()
            .map(|r| match r {
                Value::Array(a) => a.iter().map(|x| x.as_i64() as usize).collect(),
                x => vec![x.as_i64() as usize],
            })
            .collect(),
        _ => Vec::new(),
    }
}

pub fn platform_blobs(shader: &Value) -> Result<Vec<PlatformBlob>, Error> {
    let offsets = u32_rows(shader.get("offsets"));
    let clens = u32_rows(shader.get("compressedLengths"));
    let dlens = u32_rows(shader.get("decompressedLengths"));
    let blob = shader.bytes("compressedBlob");
    let mut out = Vec::new();
    for (pi, platform) in shader.arr("platforms").iter().map(|v| v.as_i64()).enumerate() {
        let mut segments = Vec::new();
        for (s, &off) in offsets.get(pi).into_iter().flatten().enumerate() {
            let (cl, dl) = (clens[pi][s], dlens[pi][s]);
            let src = blob.get(off..off + cl).ok_or(Error::Eof)?;
            let mut d = vec![0u8; dl];
            lz4_flex::block::decompress_into(src, &mut d).map_err(|e| Error::Format(format!("shader lz4: {e}")))?;
            segments.push(d);
        }
        let mut entries = Vec::new();
        if let Some(seg0) = segments.first() {
            let mut r = Reader::new(seg0, false);
            let count = r.u32()? as usize;
            // Before 2019.3 each entry has just offset + length; later writers add a segment index. Validate both
            // layouts against the decoded segments, so older Unity bundles use the ordinary shader translator too.
            let table = |stride: usize| -> Option<Vec<(usize, usize, usize)>> {
                let end = count.checked_mul(stride)?.checked_add(4)?;
                if end > seg0.len() { return None; }
                let mut r = Reader::new(seg0, false);
                r.skip(4).ok()?;
                let mut entries = Vec::with_capacity(count);
                for _ in 0..count {
                    let off = r.u32().ok()? as usize;
                    let len = r.u32().ok()? as usize;
                    let seg = if stride == 12 { r.u32().ok()? as usize } else { 0 };
                    if seg == 0 && off < end { return None; }
                    segments.get(seg)?.get(off..off.checked_add(len)?)?;
                    entries.push((off, len, seg));
                }
                Some(entries)
            };
            entries = table(12).or_else(|| table(8)).ok_or_else(|| Error::Format("invalid shader subprogram table".into()))?;
        }
        out.push(PlatformBlob { platform, entries, segments });
    }
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct SubProgramCode {
    pub version: i32,
    pub gpu_type: i64,
    pub keywords: Vec<String>,
    pub code: Vec<u8>,
}

/// A serialized subprogram (LoadGpuProgramFromData).
pub fn parse_subprogram(raw: &[u8]) -> Result<SubProgramCode, Error> {
    let mut r = Reader::new(raw, false);
    let version = r.i32()?;
    let gpu_type = r.i32()? as i64;
    r.skip(12)?; // statsALU, statsTEX, statsFlow
    if version >= 201608170 {
        r.skip(4)?; // statsTempRegister
    }
    let kn = r.i32()?;
    let mut keywords = Vec::new();
    for _ in 0..kn.max(0) {
        keywords.push(r.aligned_string()?);
    }
    if (201806140..202012090).contains(&version) {
        let ln = r.i32()?;
        for _ in 0..ln.max(0) {
            keywords.push(r.aligned_string()?);
        }
    }
    let n = r.i32()?;
    let code = r.bytes(n.max(0) as usize)?.to_vec();
    Ok(SubProgramCode { version, gpu_type, keywords, code })
}

/// The DXBC container inside a D3D11 subprogram's code (Unity prefixes a few bytes).
pub fn dxbc_container(code: &[u8]) -> Option<&[u8]> {
    let i = code.windows(4).position(|w| w == b"DXBC")?;
    let size = u32::from_le_bytes(code.get(i + 24..i + 28)?.try_into().ok()?) as usize;
    code.get(i..i + size.min(code.len() - i))
}

#[derive(Debug, Clone)]
pub struct Variant {
    pub stage: &'static str,
    pub blob_index: usize,
    pub keywords: Vec<String>,
    pub gpu_type: i64,
    pub tier: i64,
    /// Unity 2019: the subprogram's inline parameters.
    pub params: Option<Value>,
    /// Unity 2021.2+: the platform blob entry holding the parameters ([`params_2021`]), and the stage's
    /// m_CommonParameters shared by every variant (the 2019 form).
    pub param_blob: Option<usize>,
    pub common: Option<std::rc::Rc<Value>>,
}

/// A Unity 2021.2+ subprogram's parameters: its platform blob entry merged by name with the stage's
/// m_CommonParameters (the entry first; a common buffer's members also when only the entry binds it).
///
/// The entry: int version; int group count; per group an aligned string name ("" = $Globals), int used size, int
/// member count, per member (aligned string name, int type, rows, columns, is-matrix, array size, byte offset), int
/// struct count; int binding count; per binding an aligned string name, int type (0 texture + a uint: bit 0
/// multisampled, the rest the dimension; 1 constant buffer slot; 2 structured buffer; 3 UAV; 4 inline sampler state),
/// int index, int extra (a texture's sampler, a sampler's packed state).
pub fn params_2021(entry: &[u8], common: Option<&Value>, name: &dyn Fn(i64) -> Option<String>) -> Result<crate::dxbc::Params, String> {
    use crate::dxbc::{CBufferParam, Params, TextureParam};
    let mut pos = 0usize;
    let i32_ = |pos: &mut usize| -> Result<i32, String> {
        let b = entry.get(*pos..*pos + 4).ok_or("parameter blob truncated")?;
        *pos += 4;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let string = |pos: &mut usize| -> Result<String, String> {
        let n = i32_(pos)?.max(0) as usize;
        let s = String::from_utf8_lossy(entry.get(*pos..*pos + n).ok_or("parameter blob truncated")?).into_owned();
        *pos = (*pos + n).div_ceil(4) * 4;
        Ok(s)
    };
    let kind = |t: i32| match t {
        1 | 4 => 'i',
        2 | 5 => 'u',
        _ => 'f',
    };
    let member = |pos: &mut usize| -> Result<crate::pack::Member, String> {
        let name = string(pos)?;
        let (ty, rows, cols, matrix, array, offset) = (i32_(pos)?, i32_(pos)?, i32_(pos)?, i32_(pos)? > 0, i32_(pos)?, i32_(pos)?);
        if matrix && rows != 4 {
            return Err(format!("matrix {name} with {rows} rows"));
        }
        Ok(crate::pack::Member {
            name,
            offset: offset as u32,
            kind: kind(ty),
            components: if matrix { 16 } else { cols.clamp(1, 4) as u32 },
            count: array.max(1) as u32,
            stride: if array > 0 { if matrix { 64 } else { 16 } } else { 0 },
        })
    };
    let _version = i32_(&mut pos)?;
    let mut groups: Vec<(String, u32, Vec<crate::pack::Member>)> = Vec::new();
    for g in 0..i32_(&mut pos)? {
        let gname = string(&mut pos)?;
        let used = i32_(&mut pos)?.max(0) as u32;
        let mut members = Vec::new();
        for _ in 0..i32_(&mut pos)? {
            members.push(member(&mut pos)?);
        }
        let structs = i32_(&mut pos)?;
        if structs > 0 {
            return Err(format!("constant buffer {gname}: struct parameters"));
        }
        if g == 0 && members.is_empty() {
            continue;
        }
        groups.push((if gname.is_empty() { "$Globals".into() } else { gname }, used, members));
    }
    let mut out = Params::default();
    let mut slots: Vec<(String, u32)> = Vec::new();
    for _ in 0..i32_(&mut pos)? {
        let bname = string(&mut pos)?;
        let (ty, index, extra) = (i32_(&mut pos)?, i32_(&mut pos)?, i32_(&mut pos)?);
        match ty {
            0 => {
                let more = i32_(&mut pos)? as u32;
                out.textures.push(TextureParam { name: bname, slot: index as u32, sampler: (0..16).contains(&extra).then_some(extra as u32), dim: (more >> 1) as i64, multisampled: more & 1 != 0 });
            }
            1 => slots.push((bname, index as u32)),
            2 | 3 => out.buffers += 1,
            4 => out.samplers.push((index as u32, extra as u32)),
            t => return Err(format!("parameter binding {bname}: type {t}")),
        }
    }
    // the stage's common parameters: a buffer's slot may be there only
    let cp = common.map(|c| crate::dxbc::params_2019(c, name)).transpose()?;
    for cb in cp.iter().flat_map(|cp| &cp.cbuffers) {
        if !slots.iter().any(|(n, _)| *n == cb.name) {
            slots.push((cb.name.clone(), cb.slot));
        }
    }
    for (gname, used, mut members) in groups {
        let Some(&(_, slot)) = slots.iter().find(|(n, _)| *n == gname) else { continue };
        members.sort_by_key(|m| m.offset);
        out.cbuffers.push(CBufferParam { name: gname, slot, size: used, members });
    }
    for (n, slot) in &slots {
        if !out.cbuffers.iter().any(|c| &c.name == n) {
            out.cbuffers.push(CBufferParam { name: n.clone(), slot: *slot, size: 0, members: Vec::new() });
        }
    }
    let merge = |mine: &mut CBufferParam, cb: CBufferParam| {
        mine.size = mine.size.max(cb.size);
        for m in cb.members {
            if !mine.members.iter().any(|x| x.name == m.name) {
                mine.members.push(m);
            }
        }
        mine.members.sort_by_key(|m| m.offset);
    };
    // then what the variant's entry lacks of them
    if let Some(cp) = cp {
        for cb in cp.cbuffers {
            match out.cbuffers.iter_mut().find(|x| x.name == cb.name) {
                Some(mine) => merge(mine, cb),
                None => out.cbuffers.push(cb),
            }
        }
        for t in cp.textures {
            if !out.textures.iter().any(|x| x.name == t.name) {
                out.textures.push(t);
            }
        }
        for s in cp.samplers {
            if !out.samplers.iter().any(|x| x.0 == s.0) {
                out.samplers.push(s);
            }
        }
        out.buffers += cp.buffers;
    }
    // and the members of common buffers bound only by the variant's entry (their slot differs between variants)
    if let Some(c) = common {
        for cb in crate::dxbc::unbound_cbuffers_2019(c, name)? {
            if let Some(mine) = out.cbuffers.iter_mut().find(|x| x.name == cb.name) {
                merge(mine, cb);
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct PassDesc {
    pub kind: i64,
    pub name: String,
    pub use_name: String,
    pub tags: Vec<(String, String)>,
    pub state: Value,
    pub variants: Vec<Variant>,
    /// `m_NameIndices`: index -> keyword / parameter name (Unity 2019's parameters name things by these indices).
    pub names: Vec<(i64, String)>,
    /// A GrabPass's texture ("" = the unnamed `_GrabTexture`).
    pub texture_name: String,
}

impl PassDesc {
    pub fn name_of(&self, index: i64) -> Option<String> {
        self.names.iter().find(|(i, _)| *i == index).map(|(_, s)| s.clone())
    }
}

pub use crate::pack::PropDesc;

#[derive(Debug, Clone)]
pub struct ShaderDesc {
    pub name: String,
    pub props: Vec<PropDesc>,
    pub subshaders: Vec<(Vec<(String, String)>, Vec<PassDesc>)>,
    pub platforms: Vec<i64>,
    pub fallback: String,
}

fn tags(v: Option<&Value>) -> Vec<(String, String)> {
    match v.and_then(|t| t.get("tags")) {
        Some(Value::Map(m)) => {
            m.iter().map(|(a, b)| (a.as_str().unwrap_or("").to_string(), b.as_str().unwrap_or("").to_string())).collect()
        }
        _ => Vec::new(),
    }
}

impl ShaderDesc {
    pub fn from_value(shader: &Value) -> ShaderDesc {
        let pf = shader.get("m_ParsedForm").cloned().unwrap_or(Value::Obj(vec![]));
        let props = pf
            .get("m_PropInfo")
            .map(|p| p.arr("m_Props"))
            .unwrap_or(&[])
            .iter()
            .map(|p| PropDesc {
                name: p.s("m_Name").to_string(),
                kind: p.i("m_Type"),
                default: [p.f("m_DefValue[0]"), p.f("m_DefValue[1]"), p.f("m_DefValue[2]"), p.f("m_DefValue[3]")],
                default_texture: p.get("m_DefTexture").map(|t| t.s("m_DefaultName").to_string()).unwrap_or_default(),
                tex_dim: p.get("m_DefTexture").map(|t| t.i("m_TexDim")).unwrap_or(0),
                flags: p.i("m_Flags"),
            })
            .collect();
        let shader_keywords: Vec<String> =
            pf.arr("m_KeywordNames").iter().map(|v| v.as_str().unwrap_or("").to_string()).collect();
        let mut subshaders = Vec::new();
        for ss in pf.arr("m_SubShaders") {
            let mut passes = Vec::new();
            for p in ss.arr("m_Passes") {
                // name table: name -> index (2019 keywords index it)
                let mut names: Vec<(i64, String)> = Vec::new();
                if let Some(Value::Map(m)) = p.get("m_NameIndices") {
                    for (k, v) in m {
                        names.push((v.as_i64(), k.as_str().unwrap_or("").to_string()));
                    }
                }
                let name_of = |i: i64| names.iter().find(|(n, _)| *n == i).map(|(_, s)| s.clone());
                let mut variants = Vec::new();
                for (stage, field) in [
                    ("vertex", "progVertex"),
                    ("fragment", "progFragment"),
                    ("geometry", "progGeometry"),
                    ("hull", "progHull"),
                    ("domain", "progDomain"),
                ] {
                    let Some(prog) = p.get(field) else { continue };
                    for sp in prog.arr("m_SubPrograms") {
                        let mut kws = Vec::new();
                        for k in sp.arr("m_GlobalKeywordIndices").iter().chain(sp.arr("m_LocalKeywordIndices")) {
                            if let Some(n) = name_of(k.as_i64()) {
                                kws.push(n);
                            }
                        }
                        for k in sp.arr("m_KeywordIndices") {
                            if let Some(n) = shader_keywords.get(k.as_i64() as usize) {
                                kws.push(n.clone());
                            } else if let Some(n) = name_of(k.as_i64()) {
                                kws.push(n);
                            }
                        }
                        variants.push(Variant {
                            stage,
                            blob_index: sp.i("m_BlobIndex") as usize,
                            keywords: kws,
                            gpu_type: sp.i("m_GpuProgramType"),
                            tier: sp.i("m_ShaderHardwareTier"),
                            params: Some(sp.clone()),
                            param_blob: None,
                            common: None,
                        });
                    }
                    if let Some(Value::Array(tiers)) = prog.get("m_PlayerSubPrograms") {
                        // 2021.2+: per variant a parameter blob entry, and the stage's common parameters
                        let blobs = prog.arr("m_ParameterBlobIndices");
                        let common = prog.get("m_CommonParameters").map(|c| std::rc::Rc::new(c.clone()));
                        for (tier, list) in tiers.iter().enumerate() {
                            let tier_blobs: Vec<i64> = match blobs.get(tier) {
                                Some(Value::Array(a)) => a.iter().map(|x| x.as_i64()).collect(),
                                Some(Value::Words(w)) => w.iter().map(|&x| x as i64).collect(),
                                _ => Vec::new(),
                            };
                            for (j, sp) in list.as_array().iter().enumerate() {
                                let kws = sp
                                    .arr("m_KeywordIndices")
                                    .iter()
                                    .filter_map(|k| shader_keywords.get(k.as_i64() as usize).cloned())
                                    .collect();
                                variants.push(Variant {
                                    stage,
                                    blob_index: sp.i("m_BlobIndex") as usize,
                                    keywords: kws,
                                    gpu_type: sp.i("m_GpuProgramType"),
                                    tier: tier as i64,
                                    params: None,
                                    param_blob: tier_blobs.get(j).filter(|&&b| b >= 0).map(|&b| b as usize),
                                    common: common.clone(),
                                });
                            }
                        }
                    }
                }
                passes.push(PassDesc {
                    kind: p.i("m_Type"),
                    name: p.get("m_State").map(|s| s.s("m_Name").to_string()).unwrap_or_default(),
                    use_name: p.s("m_UseName").to_string(),
                    tags: tags(p.get("m_Tags")).into_iter().chain(tags(p.path("m_State.m_Tags"))).collect(),
                    state: p.get("m_State").cloned().unwrap_or(Value::Obj(vec![])),
                    variants,
                    names,
                    texture_name: p.s("m_TextureName").to_string(),
                });
            }
            subshaders.push((tags(ss.get("m_Tags")), passes));
        }
        ShaderDesc {
            name: pf.s("m_Name").to_string(),
            props,
            subshaders,
            platforms: shader.arr("platforms").iter().map(|v| v.as_i64()).collect(),
            fallback: pf.s("m_FallbackName").to_string(),
        }
    }
}

/// Keywords that only select the game's VR stereo / instancing paths (the viewer renders mono).
pub fn is_stereo_keyword(k: &str) -> bool {
    matches!(
        k,
        "STEREO_INSTANCING_ON"
            | "UNITY_SINGLE_PASS_STEREO"
            | "STEREO_MULTIVIEW_ON"
            | "STEREO_CUBEMAP_RENDER_ON"
            | "INSTANCING_ON"
            | "PROCEDURAL_INSTANCING_ON"
    )
}

/// Unity's variant pick for a stage: among the variants whose keywords are all enabled, the one with the most keywords
/// (ties: the first, i.e. the lowest tier). A keyword every variant has counts as enabled: the build kept only that
/// keyword of its set, so the game draws one of them whatever the material enables.
pub fn pick_variant<'a>(variants: &'a [Variant], stage: &str, gpu_types: &[i64], enabled: &[String]) -> Option<&'a Variant> {
    let of_stage = || variants.iter().filter(|v| v.stage == stage && gpu_types.contains(&v.gpu_type));
    let always: Vec<&String> = of_stage().next().map_or(Vec::new(), |first| first.keywords.iter().filter(|k| of_stage().all(|v| v.keywords.contains(k))).collect());
    let mut best: Option<(&Variant, usize)> = None;
    for v in of_stage() {
        if !v.keywords.iter().all(|k| enabled.iter().any(|e| e == k) || always.contains(&k)) {
            continue;
        }
        let score = v.keywords.len();
        match best {
            Some((_, s)) if s >= score => {}
            _ => best = Some((v, score)),
        }
    }
    best.map(|(v, _)| v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variant(blob_index: usize, keywords: &[&str]) -> Variant {
        Variant { stage: "vertex", blob_index, keywords: keywords.iter().map(|k| k.to_string()).collect(), gpu_type: 15, tier: 0, params: None, param_blob: None, common: None }
    }

    #[test]
    fn variant_pick() {
        let on = |ks: &[&str]| ks.iter().map(|k| k.to_string()).collect::<Vec<_>>();
        let plain = [variant(0, &[]), variant(1, &["DIRECTIONAL"]), variant(2, &["DIRECTIONAL", "SHADOWS_SCREEN"])];
        assert_eq!(pick_variant(&plain, "vertex", &[15], &on(&["DIRECTIONAL", "LIGHTPROBE_SH"])).map(|v| v.blob_index), Some(1));
        assert_eq!(pick_variant(&plain, "vertex", &[15], &on(&[])).map(|v| v.blob_index), Some(0));
        let lcd = [variant(0, &["DIRECTIONAL", "_ALTHEMECOLOR_OFF"]), variant(2, &["DIRECTIONAL", "LIGHTPROBE_SH", "_ALTHEMECOLOR_OFF"]), variant(4, &["DIRECTIONAL", "SHADOWS_SCREEN", "_ALTHEMECOLOR_OFF"])];
        assert_eq!(pick_variant(&lcd, "vertex", &[15], &on(&["DIRECTIONAL", "LIGHTPROBE_SH"])).map(|v| v.blob_index), Some(2));
        // a keyword only some variants have stays off unless enabled
        assert_eq!(pick_variant(&lcd, "vertex", &[15], &on(&["DIRECTIONAL"])).map(|v| v.blob_index), Some(0));
        assert_eq!(pick_variant(&lcd, "fragment", &[17], &on(&["DIRECTIONAL"])).map(|v| v.blob_index), None);
    }

    /// The variant's entry binds $Globals (slot 0) and UnityLighting (slot 2) and lists only `_Color`; the common
    /// parameters bind only $Globals and hold `_LightColor0` and UnityLighting's members. All four reach the result.
    #[test]
    fn params_2021_common_members() {
        let mut e: Vec<u8> = Vec::new();
        let int = |e: &mut Vec<u8>, v: i32| e.extend_from_slice(&v.to_le_bytes());
        let string = |e: &mut Vec<u8>, s: &str| {
            e.extend_from_slice(&(s.len() as i32).to_le_bytes());
            e.extend_from_slice(s.as_bytes());
            while e.len() % 4 != 0 {
                e.push(0);
            }
        };
        int(&mut e, 0x0c0a_75ba);
        int(&mut e, 3);
        // group 0: the unnamed one, empty
        string(&mut e, "");
        for v in [0, 0, 0] {
            int(&mut e, v);
        }
        string(&mut e, "$Globals");
        int(&mut e, 160);
        int(&mut e, 1);
        string(&mut e, "_Color");
        for v in [0, 1, 4, 0, 0, 144] {
            int(&mut e, v);
        }
        int(&mut e, 0);
        string(&mut e, "UnityLighting");
        for v in [768, 0, 0] {
            int(&mut e, v);
        }
        int(&mut e, 2);
        string(&mut e, "$Globals");
        for v in [1, 0, 0] {
            int(&mut e, v);
        }
        string(&mut e, "UnityLighting");
        for v in [1, 2, 0] {
            int(&mut e, v);
        }
        let obj = |kv: Vec<(&str, Value)>| Value::Obj(kv.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
        let vector = |name: i64, at: i64| obj(vec![("m_NameIndex", Value::Int(name)), ("m_Index", Value::Int(at)), ("m_ArraySize", Value::Int(0)), ("m_Type", Value::Int(0)), ("m_Dim", Value::Int(4))]);
        let cbuffer = |name: i64, size: i64, vectors: Vec<Value>| obj(vec![("m_NameIndex", Value::Int(name)), ("m_MatrixParams", Value::Array(vec![])), ("m_VectorParams", Value::Array(vectors)), ("m_StructParams", Value::Array(vec![])), ("m_Size", Value::Int(size))]);
        let common = obj(vec![
            ("m_ConstantBuffers", Value::Array(vec![cbuffer(5, 160, vec![vector(8, 32)]), cbuffer(6, 768, vec![vector(9, 0), vector(10, 736)])])),
            ("m_ConstantBufferBindings", Value::Array(vec![obj(vec![("m_NameIndex", Value::Int(5)), ("m_Index", Value::Int(0))])])),
        ]);
        let names = |i: i64| -> Option<String> { Some(["$Globals", "UnityLighting", "", "_LightColor0", "_WorldSpaceLightPos0", "unity_OcclusionMaskSelector"].get((i - 5) as usize)?.to_string()) };
        let p = params_2021(&e, Some(&common), &names).unwrap();
        let members = |cb: &str| -> Vec<(String, u32)> { p.cbuffers.iter().find(|c| c.name == cb).unwrap().members.iter().map(|m| (m.name.clone(), m.offset)).collect() };
        assert_eq!(members("$Globals"), vec![("_LightColor0".to_string(), 32), ("_Color".to_string(), 144)]);
        assert_eq!(members("UnityLighting"), vec![("_WorldSpaceLightPos0".to_string(), 0), ("unity_OcclusionMaskSelector".to_string(), 736)]);
        assert_eq!(p.cbuffers.iter().find(|c| c.name == "UnityLighting").map(|c| (c.slot, c.size)), Some((2, 768)));
    }
}
