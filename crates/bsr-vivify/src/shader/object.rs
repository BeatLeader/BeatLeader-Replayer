use crate::unity::reader::Reader;
use crate::unity::value::Value;
use crate::Error;

// ShaderCompilerPlatform
pub const PLATFORM_D3D11: i64 = 4;

pub const PLATFORM_GLES3: i64 = 9;

/// ShaderGpuProgramType values the bundles use.
pub mod gpu {
    pub const GLES31_AEP: i64 = 2;
    pub const GLES3: i64 = 4;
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
    for (pi, platform) in shader
        .array("platforms")
        .iter()
        .map(|v| v.as_i64())
        .enumerate()
    {
        let mut segments = Vec::new();
        for (s, &off) in offsets.get(pi).into_iter().flatten().enumerate() {
            let (cl, dl) = (clens[pi][s], dlens[pi][s]);
            let src = blob.get(off..off + cl).ok_or(Error::Eof)?;
            let mut d = vec![0u8; dl];
            lz4_flex::block::decompress_into(src, &mut d)
                .map_err(|e| Error::Format(format!("shader lz4: {e}")))?;
            segments.push(d);
        }
        let mut entries = Vec::new();
        if let Some(seg0) = segments.first() {
            let mut r = Reader::new(seg0, false);
            let count = r.u32()? as usize;
            // Before 2019.3 an entry has just offset + length; later writers add a segment index.
            // Both layouts are checked against the decoded segments.
            let table = |stride: usize| -> Option<Vec<(usize, usize, usize)>> {
                let end = count.checked_mul(stride)?.checked_add(4)?;
                if end > seg0.len() {
                    return None;
                }
                let mut r = Reader::new(seg0, false);
                r.skip(4).ok()?;
                let mut entries = Vec::with_capacity(count);
                for _ in 0..count {
                    let off = r.u32().ok()? as usize;
                    let len = r.u32().ok()? as usize;
                    let seg = if stride == 12 {
                        r.u32().ok()? as usize
                    } else {
                        0
                    };
                    if seg == 0 && off < end {
                        return None;
                    }
                    segments.get(seg)?.get(off..off.checked_add(len)?)?;
                    entries.push((off, len, seg));
                }
                Some(entries)
            };
            entries = table(12)
                .or_else(|| table(8))
                .ok_or_else(|| Error::Format("invalid shader subprogram table".into()))?;
        }
        out.push(PlatformBlob {
            platform,
            entries,
            segments,
        });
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

/// LoadGpuProgramFromData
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
    Ok(SubProgramCode {
        version,
        gpu_type,
        keywords,
        code,
    })
}

/// Unity prefixes a few bytes.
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
    /// Unity 2021.2+: the platform blob entry holding the parameters, and the stage's
    /// m_CommonParameters shared by every variant.
    pub param_blob: Option<usize>,
    pub common: Option<std::rc::Rc<Value>>,
}

#[derive(Debug, Clone)]
pub struct PassDesc {
    pub kind: i64,
    pub name: String,
    pub use_name: String,
    pub tags: Vec<(String, String)>,
    pub state: Value,
    pub variants: Vec<Variant>,
    /// `m_NameIndices` (Unity 2019's parameters name things by these indices)
    pub names: Vec<(i64, String)>,
    /// "" = the unnamed `_GrabTexture`
    pub texture_name: String,
}

impl PassDesc {
    pub fn name_of(&self, index: i64) -> Option<String> {
        self.names
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, s)| s.clone())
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
    /// declared `_local`: a global Shader.EnableKeyword of the same name doesn't reach them
    pub local_keywords: Vec<String>,
    pub keyword_enums: Vec<Vec<String>>,
}

fn keyword_enum(prop: &str, attribute: &str) -> Option<Vec<String>> {
    let names = attribute.strip_prefix("KeywordEnum(")?.strip_suffix(')')?;
    Some(
        names
            .split(',')
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(|n| format!("{prop}_{n}").replace(' ', "_").to_uppercase())
            .collect(),
    )
}

impl ShaderDesc {
    /// Unity keeps a KeywordEnum set's first keyword for a material that enables none of the set, when the set has
    /// no `_` (every variant has one of its keywords).
    pub fn with_enum_defaults(&self, enabled: &[String], variants: &[Variant]) -> Vec<String> {
        let mut out = enabled.to_vec();
        for set in &self.keyword_enums {
            let always_one = variants
                .iter()
                .all(|v| v.keywords.iter().any(|k| set.contains(k)));
            if always_one && !set.iter().any(|k| enabled.contains(k)) {
                out.extend(set.first().cloned());
            }
        }
        out
    }
}

fn tags(v: Option<&Value>) -> Vec<(String, String)> {
    match v.and_then(|t| t.get("tags")) {
        Some(Value::Map(m)) => m
            .iter()
            .map(|(a, b)| {
                (
                    a.as_str().unwrap_or("").to_string(),
                    b.as_str().unwrap_or("").to_string(),
                )
            })
            .collect(),
        _ => Vec::new(),
    }
}

impl ShaderDesc {
    pub fn from_value(shader: &Value) -> ShaderDesc {
        let pf = shader
            .get("m_ParsedForm")
            .cloned()
            .unwrap_or(Value::Obj(vec![]));
        let props = pf
            .get("m_PropInfo")
            .map(|p| p.array("m_Props"))
            .unwrap_or(&[])
            .iter()
            .map(|p| PropDesc {
                name: p.string("m_Name").to_string(),
                kind: p.int("m_Type"),
                default: [
                    p.float("m_DefValue[0]"),
                    p.float("m_DefValue[1]"),
                    p.float("m_DefValue[2]"),
                    p.float("m_DefValue[3]"),
                ],
                default_texture: p
                    .get("m_DefTexture")
                    .map(|t| t.string("m_DefaultName").to_string())
                    .unwrap_or_default(),
                tex_dim: p
                    .get("m_DefTexture")
                    .map(|t| t.int("m_TexDim"))
                    .unwrap_or(0),
                flags: p.int("m_Flags"),
            })
            .collect();
        let keyword_enums = pf
            .get("m_PropInfo")
            .map(|p| p.array("m_Props"))
            .unwrap_or(&[])
            .iter()
            .flat_map(|p| {
                let name = p.string("m_Name");
                p.array("m_Attributes")
                    .iter()
                    .filter_map(move |a| keyword_enum(name, a.as_str()?))
            })
            .collect();
        let shader_keywords: Vec<String> = pf
            .array("m_KeywordNames")
            .iter()
            .map(|v| v.as_str().unwrap_or("").to_string())
            .collect();
        // 2021.2+: one flag byte per keyword, 1 = local
        let mut local_keywords: Vec<String> = match pf.get("m_KeywordFlags") {
            Some(Value::Bytes(flags)) => shader_keywords
                .iter()
                .zip(flags)
                .filter(|(_, f)| *f & 1 != 0)
                .map(|(k, _)| k.clone())
                .collect(),
            _ => Vec::new(),
        };
        let mut subshaders = Vec::new();
        for ss in pf.array("m_SubShaders") {
            let mut passes = Vec::new();
            for p in ss.array("m_Passes") {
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
                    for sp in prog.array("m_SubPrograms") {
                        let mut kws = Vec::new();
                        for k in sp.array("m_GlobalKeywordIndices") {
                            if let Some(n) = name_of(k.as_i64()) {
                                kws.push(n);
                            }
                        }
                        for k in sp.array("m_LocalKeywordIndices") {
                            if let Some(n) = name_of(k.as_i64()) {
                                if !local_keywords.contains(&n) {
                                    local_keywords.push(n.clone());
                                }
                                kws.push(n);
                            }
                        }
                        for k in sp.array("m_KeywordIndices") {
                            if let Some(n) = shader_keywords.get(k.as_i64() as usize) {
                                kws.push(n.clone());
                            } else if let Some(n) = name_of(k.as_i64()) {
                                kws.push(n);
                            }
                        }
                        variants.push(Variant {
                            stage,
                            blob_index: sp.int("m_BlobIndex") as usize,
                            keywords: kws,
                            gpu_type: sp.int("m_GpuProgramType"),
                            tier: sp.int("m_ShaderHardwareTier"),
                            params: Some(sp.clone()),
                            param_blob: None,
                            common: None,
                        });
                    }
                    if let Some(Value::Array(tiers)) = prog.get("m_PlayerSubPrograms") {
                        let blobs = prog.array("m_ParameterBlobIndices");
                        let common = prog
                            .get("m_CommonParameters")
                            .map(|c| std::rc::Rc::new(c.clone()));
                        for (tier, list) in tiers.iter().enumerate() {
                            let tier_blobs: Vec<i64> = match blobs.get(tier) {
                                Some(Value::Array(a)) => a.iter().map(|x| x.as_i64()).collect(),
                                Some(Value::Words(w)) => w.iter().map(|&x| x as i64).collect(),
                                _ => Vec::new(),
                            };
                            for (j, sp) in list.as_array().iter().enumerate() {
                                let kws = sp
                                    .array("m_KeywordIndices")
                                    .iter()
                                    .filter_map(|k| {
                                        shader_keywords.get(k.as_i64() as usize).cloned()
                                    })
                                    .collect();
                                variants.push(Variant {
                                    stage,
                                    blob_index: sp.int("m_BlobIndex") as usize,
                                    keywords: kws,
                                    gpu_type: sp.int("m_GpuProgramType"),
                                    tier: tier as i64,
                                    params: None,
                                    param_blob: tier_blobs
                                        .get(j)
                                        .filter(|&&b| b >= 0)
                                        .map(|&b| b as usize),
                                    common: common.clone(),
                                });
                            }
                        }
                    }
                }
                passes.push(PassDesc {
                    kind: p.int("m_Type"),
                    name: p
                        .get("m_State")
                        .map(|s| s.string("m_Name").to_string())
                        .unwrap_or_default(),
                    use_name: p.string("m_UseName").to_string(),
                    tags: tags(p.get("m_Tags"))
                        .into_iter()
                        .chain(tags(p.path("m_State.m_Tags")))
                        .collect(),
                    state: p.get("m_State").cloned().unwrap_or(Value::Obj(vec![])),
                    variants,
                    names,
                    texture_name: p.string("m_TextureName").to_string(),
                });
            }
            subshaders.push((tags(ss.get("m_Tags")), passes));
        }
        ShaderDesc {
            name: pf.string("m_Name").to_string(),
            props,
            subshaders,
            platforms: shader
                .array("platforms")
                .iter()
                .map(|v| v.as_i64())
                .collect(),
            fallback: pf.string("m_FallbackName").to_string(),
            local_keywords,
            keyword_enums,
        }
    }
}

/// Keywords selecting only the game's VR stereo / instancing paths (the viewer renders mono).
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

/// Unity's variant pick: among the variants whose keywords are all enabled, the one with the most
/// keywords (ties: the lowest tier). A keyword every variant has counts as enabled: the build kept
/// only that keyword of its set.
pub fn pick_variant<'a>(
    variants: &'a [Variant],
    stage: &str,
    gpu_types: &[i64],
    enabled: &[String],
) -> Option<&'a Variant> {
    let of_stage = || {
        variants
            .iter()
            .filter(|v| v.stage == stage && gpu_types.contains(&v.gpu_type))
    };
    let always: Vec<&String> = of_stage().next().map_or(Vec::new(), |first| {
        first
            .keywords
            .iter()
            .filter(|k| of_stage().all(|v| v.keywords.contains(k)))
            .collect()
    });
    let mut best: Option<(&Variant, usize)> = None;
    for v in of_stage() {
        if !v
            .keywords
            .iter()
            .all(|k| enabled.iter().any(|e| e == k) || always.contains(&k))
        {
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
        Variant {
            stage: "vertex",
            blob_index,
            keywords: keywords.iter().map(|k| k.to_string()).collect(),
            gpu_type: 15,
            tier: 0,
            params: None,
            param_blob: None,
            common: None,
        }
    }

    #[test]
    fn variant_pick() {
        let on = |ks: &[&str]| ks.iter().map(|k| k.to_string()).collect::<Vec<_>>();
        let plain = [
            variant(0, &[]),
            variant(1, &["DIRECTIONAL"]),
            variant(2, &["DIRECTIONAL", "SHADOWS_SCREEN"]),
        ];
        assert_eq!(
            pick_variant(
                &plain,
                "vertex",
                &[15],
                &on(&["DIRECTIONAL", "LIGHTPROBE_SH"])
            )
            .map(|v| v.blob_index),
            Some(1)
        );
        assert_eq!(
            pick_variant(&plain, "vertex", &[15], &on(&[])).map(|v| v.blob_index),
            Some(0)
        );
        let lcd = [
            variant(0, &["DIRECTIONAL", "_ALTHEMECOLOR_OFF"]),
            variant(2, &["DIRECTIONAL", "LIGHTPROBE_SH", "_ALTHEMECOLOR_OFF"]),
            variant(4, &["DIRECTIONAL", "SHADOWS_SCREEN", "_ALTHEMECOLOR_OFF"]),
        ];
        assert_eq!(
            pick_variant(
                &lcd,
                "vertex",
                &[15],
                &on(&["DIRECTIONAL", "LIGHTPROBE_SH"])
            )
            .map(|v| v.blob_index),
            Some(2)
        );
        assert_eq!(
            pick_variant(&lcd, "vertex", &[15], &on(&["DIRECTIONAL"])).map(|v| v.blob_index),
            Some(0)
        );
        assert_eq!(
            pick_variant(&lcd, "fragment", &[17], &on(&["DIRECTIONAL"])).map(|v| v.blob_index),
            None
        );
    }

    #[test]
    fn keyword_enum_first_is_default() {
        let desc = ShaderDesc {
            name: String::new(),
            props: Vec::new(),
            subshaders: Vec::new(),
            platforms: Vec::new(),
            fallback: String::new(),
            local_keywords: Vec::new(),
            keyword_enums: vec![keyword_enum("_AxisExclusion", "KeywordEnum(X, Y,Z,None)").unwrap()],
        };
        let set = [
            variant(0, &["_AXISEXCLUSION_X"]),
            variant(2, &["_AXISEXCLUSION_X", "_CUSTOMCOLORS_ON"]),
            variant(4, &["_AXISEXCLUSION_NONE", "_CUSTOMCOLORS_ON"]),
        ];
        let pick = |set: &[Variant], on: &[&str]| {
            let on: Vec<String> = on.iter().map(|k| k.to_string()).collect();
            pick_variant(set, "vertex", &[15], &desc.with_enum_defaults(&on, set))
                .map(|v| v.blob_index)
        };
        assert_eq!(pick(&set, &[]), Some(0));
        assert_eq!(pick(&set, &["_CUSTOMCOLORS_ON"]), Some(2));
        assert_eq!(
            pick(&set, &["_AXISEXCLUSION_NONE", "_CUSTOMCOLORS_ON"]),
            Some(4)
        );
        assert_eq!(pick(&set, &["_AXISEXCLUSION_Y"]), None);
        let underscore = [variant(0, &[]), variant(1, &["_AXISEXCLUSION_X"])];
        assert_eq!(pick(&underscore, &[]), Some(0));
    }

    #[test]
    fn local_keywords_from_flags() {
        let names = ["DIRECTIONAL", "MAIN_EFFECT_ENABLED", "_NORMALMAP"];
        let shader = Value::Obj(vec![(
            "m_ParsedForm".into(),
            Value::Obj(vec![
                (
                    "m_KeywordNames".into(),
                    Value::Array(names.iter().map(|n| Value::Str(n.to_string())).collect()),
                ),
                ("m_KeywordFlags".into(), Value::Bytes(vec![0, 0, 1])),
            ]),
        )]);
        assert_eq!(
            ShaderDesc::from_value(&shader).local_keywords,
            ["_NORMALMAP"]
        );
    }
}
