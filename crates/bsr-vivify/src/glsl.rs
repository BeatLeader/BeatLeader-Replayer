//! Unity GLES3 programs (HLSLcc output, `#version 300 es`) -> Vulkan-flavoured GLSL 450 -> naga -> WGSL.
//!
//! naga's GLSL frontend takes only GLSL 440+ with Vulkan semantics, so the text is rewritten first:
//! - the `#ifdef VERTEX` / `#ifdef FRAGMENT` halves become two modules;
//! - loose `uniform` values move into one std140 block per stage (`VivifyVertex` / `VivifyFragment`); Unity's own
//!   `UNITY_BINDING(n)` blocks get a binding shared by name across the stages;
//! - combined samplers (`sampler2D _MainTex`) become `texture2D _MainTex` + `sampler _MainTex_vsmp`, each use
//!   `sampler2D(_MainTex, _MainTex_vsmp)`;
//! - stage inputs / outputs get explicit locations (vertex inputs by Unity's semantic names, varyings by name);
//! - `main` is wrapped: GLES clip z in [-w, w] goes to the viewer's reversed-Z [0, w] as `(w - z) / 2`, and
//!   `vivify_frame.y` flips y for GL-style targets; the fragment stage sees GL's bottom-left `gl_FragCoord` and depth.
//!
//! Everything lives in bind group 0; the reflection names every uniform member with its std140 offset.

use std::collections::HashMap;

pub const FRAME_BINDING: u32 = 0;
pub const VERTEX_BLOCK_BINDING: u32 = 1;
pub const FRAGMENT_BLOCK_BINDING: u32 = 2;
pub const FIRST_UNITY_BLOCK_BINDING: u32 = 3;
pub const FIRST_BUFFER_BINDING: u32 = 12;
pub const FIRST_TEXTURE_BINDING: u32 = 16;

pub use crate::pack::{Block, Converted, Member, Reflection, TexDim, TextureSlot, VertexInput};

/// Vertex attribute locations by Unity's HLSLcc input names (where the engine binds mesh channels).
pub fn input_location(name: &str) -> Option<u32> {
    let base = name.trim_start_matches("in_");
    Some(match base {
        "POSITION0" => 0,
        "NORMAL0" => 1,
        "TANGENT0" => 2,
        "COLOR0" => 3,
        "TEXCOORD0" => 4,
        "TEXCOORD1" => 5,
        "TEXCOORD2" => 6,
        "TEXCOORD3" => 7,
        "TEXCOORD4" => 8,
        "TEXCOORD5" => 9,
        "TEXCOORD6" => 10,
        "TEXCOORD7" => 11,
        "BLENDWEIGHTS0" | "BLENDWEIGHT0" => 12,
        "BLENDINDICES0" => 13,
        _ => return None,
    })
}

/// The top-level `#ifdef VERTEX ... #endif` / `#ifdef FRAGMENT ... #endif` bodies.
pub fn split_stages(src: &str) -> (Option<String>, Option<String>) {
    let mut vertex = None;
    let mut fragment = None;
    let lines: Vec<&str> = src.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim();
        let which = if t == "#ifdef VERTEX" {
            Some(true)
        } else if t == "#ifdef FRAGMENT" {
            Some(false)
        } else {
            None
        };
        if let Some(is_vertex) = which {
            let mut depth = 1;
            let mut j = i + 1;
            let mut body = String::new();
            while j < lines.len() {
                let u = lines[j].trim_start();
                if u.starts_with("#if") {
                    depth += 1;
                } else if u.starts_with("#endif") {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                body.push_str(lines[j]);
                body.push('\n');
                j += 1;
            }
            if is_vertex {
                vertex = Some(body);
            } else {
                fragment = Some(body);
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }
    (vertex, fragment)
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Other(String),
}

/// Tokens of one line: identifiers and everything else (spacing kept in `Other`).
fn tokens(line: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let b = line.as_bytes();
    let mut i = 0;
    let mut other = String::new();
    while i < b.len() {
        let c = b[i] as char;
        if c.is_ascii_alphabetic() || c == '_' {
            if !other.is_empty() {
                out.push(Tok::Other(std::mem::take(&mut other)));
            }
            let s = i;
            while i < b.len() && ((b[i] as char).is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push(Tok::Ident(line[s..i].to_string()));
            continue;
        }
        if c.is_ascii_digit() {
            // numbers (incl. 1.0e-5, 0x1F, 1u) stay one token so their letters are not identifiers
            let s = i;
            while i < b.len() && ((b[i] as char).is_ascii_alphanumeric() || b[i] == b'.') {
                if (b[i] == b'e' || b[i] == b'E') && i + 1 < b.len() && (b[i + 1] == b'-' || b[i + 1] == b'+') {
                    i += 1;
                }
                i += 1;
            }
            other.push_str(&line[s..i]);
            continue;
        }
        other.push(c);
        i += 1;
    }
    if !other.is_empty() {
        out.push(Tok::Other(other));
    }
    out
}

fn idents(line: &str) -> Vec<String> {
    tokens(line)
        .into_iter()
        .filter_map(|t| match t {
            Tok::Ident(s) => Some(s),
            _ => None,
        })
        .collect()
}

const PRECISIONS: &[&str] = &["highp", "mediump", "lowp"];

fn sampler_kind(t: &str) -> Option<(TexDim, bool, char)> {
    let (kind, rest) = match t.as_bytes().first() {
        Some(b'u') => ('u', &t[1..]),
        Some(b'i') => ('i', &t[1..]),
        _ => ('f', t),
    };
    Some(match rest {
        "sampler2D" => (TexDim::D2, false, kind),
        "sampler2DShadow" => (TexDim::D2, true, kind),
        "sampler2DArray" => (TexDim::D2Array, false, kind),
        "sampler2DArrayShadow" => (TexDim::D2Array, true, kind),
        "sampler3D" => (TexDim::D3, false, kind),
        "samplerCube" => (TexDim::Cube, false, kind),
        "samplerCubeShadow" => (TexDim::Cube, true, kind),
        "samplerCubeArray" => (TexDim::CubeArray, false, kind),
        _ => return None,
    })
}

fn kind_prefix(kind: char) -> &'static str {
    match kind {
        'u' => "u",
        'i' => "i",
        _ => "",
    }
}

fn texture_type(dim: &TexDim, kind: char) -> String {
    let d = match dim {
        TexDim::D2 => "texture2D",
        TexDim::D2Array => "texture2DArray",
        TexDim::D3 => "texture3D",
        TexDim::Cube => "textureCube",
        TexDim::CubeArray => "textureCubeArray",
    };
    format!("{}{d}", kind_prefix(kind))
}

fn combined_type(dim: &TexDim, shadow: bool, kind: char) -> String {
    let p = kind_prefix(kind);
    let d = match dim {
        TexDim::D2 => "sampler2D",
        TexDim::D2Array => "sampler2DArray",
        TexDim::D3 => "sampler3D",
        TexDim::Cube => "samplerCube",
        TexDim::CubeArray => "samplerCubeArray",
    };
    format!("{p}{d}{}", if shadow { "Shadow" } else { "" })
}

/// Bindings shared by the two stages of one program.
#[derive(Debug, Default)]
pub struct BindingPlan {
    pub textures: Vec<TextureSlot>,
    pub unity_blocks: Vec<(String, u32)>,
    pub buffers: Vec<String>,
    pub varyings: HashMap<String, u32>,
}

impl BindingPlan {
    fn texture(&mut self, name: &str, dim: TexDim, shadow: bool, kind: char) -> TextureSlot {
        if let Some(t) = self.textures.iter().find(|t| t.name == name) {
            return t.clone();
        }
        let n = self.textures.len() as u32;
        let t = TextureSlot {
            name: name.to_string(),
            dim,
            shadow,
            kind,
            texture_binding: FIRST_TEXTURE_BINDING + 2 * n,
            sampler_binding: FIRST_TEXTURE_BINDING + 2 * n + 1,
        };
        self.textures.push(t.clone());
        t
    }

    fn unity_block(&mut self, name: &str) -> u32 {
        if let Some((_, b)) = self.unity_blocks.iter().find(|(n, _)| n == name) {
            return *b;
        }
        let b = FIRST_UNITY_BLOCK_BINDING + self.unity_blocks.len() as u32;
        self.unity_blocks.push((name.to_string(), b));
        b
    }
}

#[derive(Debug)]
pub struct ConvertError {
    pub stage: &'static str,
    pub message: String,
    pub source: String,
}

impl std::fmt::Display for ConvertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.stage, self.message)
    }
}

/// Rewrite one stage's text to Vulkan GLSL 450.
pub fn rewrite_stage(text: &str, vertex: bool, plan: &mut BindingPlan) -> Result<String, String> {
    let mut out = String::with_capacity(text.len() + 1024);
    out.push_str("#version 450\n");
    let mut loose: Vec<String> = Vec::new();
    let mut loose_at: Option<usize> = None;
    let mut samplers: Vec<(String, TextureSlot)> = Vec::new();
    let mut body: Vec<String> = Vec::new();
    let mut next_out_loc = 0u32;
    let mut in_block = false;
    for raw in text.lines() {
        let line = raw.trim_end();
        let t = line.trim_start();
        if t.starts_with("#version") || t.starts_with("#extension") {
            continue;
        }
        // WebGPU has no precision qualifiers (and naga rejects them on block members): everything is 32-bit
        if t.starts_with("precision ") {
            continue;
        }
        // multiview (STEREO_MULTIVIEW_ON variants): the viewer renders one view, the left eye
        if t.starts_with("layout(num_views") {
            continue;
        }
        if t.starts_with("#define UNITY_BINDING") || t.starts_with("#define UNITY_LOCATION") {
            // replaced by explicit layouts below
            continue;
        }
        if t.starts_with('#') {
            body.push(line.to_string());
            continue;
        }
        let ids = idents(t);
        let first = ids.first().map(|s| s.as_str()).unwrap_or("");
        // Unity uniform blocks: `UNITY_BINDING(n) uniform Name {`
        if first == "UNITY_BINDING" {
            let name = ids.iter().skip_while(|s| s.as_str() != "uniform").nth(1).cloned().unwrap_or_default();
            let b = plan.unity_block(&name);
            body.push(format!("layout(set = 0, binding = {b}, std140) uniform {name} {{"));
            in_block = true;
            continue;
        }
        // storage buffers (procedural-instancing particle variants): `layout(std430, binding = 0) readonly buffer X {`
        if t.starts_with("layout(std430") && ids.iter().any(|s| s == "buffer") {
            let name = ids.iter().skip_while(|s| s.as_str() != "buffer").nth(1).cloned().unwrap_or_default();
            let b = FIRST_BUFFER_BINDING + plan.buffers.iter().position(|n| *n == name).unwrap_or_else(|| {
                plan.buffers.push(name.clone());
                plan.buffers.len() - 1
            }) as u32;
            let rest = t.split_once(')').map(|(_, r)| r).unwrap_or("");
            body.push(format!("layout(std430, set = 0, binding = {b}){rest}"));
            in_block = !t.contains('}');
            continue;
        }
        if in_block {
            if t.starts_with("};") || t == "}" {
                in_block = false;
            }
            body.push(line.replace("UNITY_UNIFORM", ""));
            continue;
        }
        let mut ids_np: Vec<&str> = ids.iter().map(|s| s.as_str()).filter(|s| !PRECISIONS.contains(s)).collect();
        if ids_np.first() == Some(&"UNITY_LOCATION") {
            // UNITY_LOCATION(n) uniform ... : the digits are not identifiers
            ids_np.remove(0);
        }
        if ids_np.first() == Some(&"uniform") && t.ends_with(';') && !t.contains('{') {
            let ty = ids_np.get(1).copied().unwrap_or("");
            if let Some((dim, shadow, kind)) = sampler_kind(ty) {
                let name = ids_np.get(2).copied().unwrap_or("").to_string();
                let slot = plan.texture(&name, dim.clone(), shadow, kind);
                body.push(format!(
                    "layout(set = 0, binding = {}) uniform {} {};",
                    slot.texture_binding,
                    texture_type(&dim, kind),
                    name
                ));
                body.push(format!(
                    "layout(set = 0, binding = {}) uniform sampler{} {}_vsmp;",
                    slot.sampler_binding,
                    if shadow { "Shadow" } else { "" },
                    name
                ));
                samplers.push((name, slot));
                continue;
            }
            // a loose value uniform: into this stage's block
            let decl = t.trim_start_matches("UNITY_LOCATION").trim_start();
            let decl = decl.split_once("uniform").map(|(_, r)| r.trim()).unwrap_or(decl);
            loose.push(decl.to_string());
            if loose_at.is_none() {
                loose_at = Some(body.len());
            }
            continue;
        }
        // stage inputs / outputs without a layout of their own
        let q = ids_np.iter().position(|s| *s == "in" || *s == "out");
        if let Some(qi) = q {
            let is_decl = !t.starts_with("layout")
                && t.ends_with(';')
                && !t.contains('=')
                && !t.contains('(')
                && ids_np[..qi].iter().all(|s| matches!(*s, "flat" | "smooth" | "noperspective" | "centroid" | "layout" | "location"))
                && ids_np.len() >= qi + 3;
            if is_decl {
                let dir = ids_np[qi];
                let ty = ids_np[qi + 1];
                let name = ids_np[qi + 2].to_string();
                let loc = if vertex && dir == "in" {
                    input_location(&name).unwrap_or(14)
                } else if vertex && dir == "out" {
                    let l = next_out_loc;
                    next_out_loc += 1;
                    plan.varyings.insert(name.clone(), l);
                    l
                } else if !vertex && dir == "in" {
                    match plan.varyings.get(&name) {
                        Some(l) => *l,
                        None => {
                            let l = 20 + plan.varyings.len() as u32;
                            plan.varyings.insert(name.clone(), l);
                            l
                        }
                    }
                } else {
                    0
                };
                // integer varyings must be flat
                let flat = !ids_np[..qi].contains(&"flat") && dir == (if vertex { "out" } else { "in" }) && (ty.starts_with('u') || ty.starts_with('i'));
                body.push(format!("layout(location = {loc}) {}{}", if flat { "flat " } else { "" }, t));
                continue;
            }
        }
        body.push(line.to_string());
    }
    let block_name = if vertex { "VivifyVertex" } else { "VivifyFragment" };
    let block_binding = if vertex { VERTEX_BLOCK_BINDING } else { FRAGMENT_BLOCK_BINDING };
    let frame = "layout(set = 0, binding = 0, std140) uniform VivifyFrame { vec4 vivify_frame; };".to_string();
    let mut header = vec![frame];
    if !loose.is_empty() {
        let mut b = format!("layout(set = 0, binding = {block_binding}, std140) uniform {block_name} {{\n");
        for d in &loose {
            b.push_str("    ");
            b.push_str(d);
            b.push('\n');
        }
        b.push_str("};");
        header.push(b);
    }
    // the header goes where the first loose uniform was (after the #defines the declarations may use), or at the
    // first non-preprocessor line
    let at = loose_at.unwrap_or_else(|| body.iter().position(|l| !l.trim_start().starts_with('#')).unwrap_or(body.len()));
    for (k, h) in header.into_iter().enumerate() {
        body.insert(at + k, h);
    }
    // sampler uses -> constructors; gl_ builtins; main wrapper
    let names: HashMap<&str, &TextureSlot> = samplers.iter().map(|(n, s)| (n.as_str(), s)).collect();
    for line in &body {
        let t = line.trim_start();
        if t.starts_with('#') {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let is_texdecl = t.starts_with("layout(set = 0, binding =") && t.contains(" uniform ");
        let mut s = String::with_capacity(line.len() + 16);
        for tok in tokens(line) {
            match tok {
                Tok::Ident(id) => {
                    if !is_texdecl {
                        if let Some(slot) = names.get(id.as_str()) {
                            s.push_str(&format!(
                                "{}({}, {}_vsmp)",
                                combined_type(&slot.dim, slot.shadow, slot.kind),
                                id,
                                id
                            ));
                            continue;
                        }
                    }
                    match id.as_str() {
                        // GLSL's are int; naga declares the Vulkan builtins as uint
                        "gl_InstanceID" => s.push_str("int(gl_InstanceIndex)"),
                        "gl_VertexID" => s.push_str("int(gl_VertexIndex)"),
                        "gl_ViewID_OVR" => s.push_str("0u"),
                        "highp" | "mediump" | "lowp" => {}
                        "gl_FragCoord" if !vertex => s.push_str("vivify_FragCoord"),
                        "main" => s.push_str("vivify_main"),
                        _ => s.push_str(&id),
                    }
                }
                Tok::Other(o) => s.push_str(&o),
            }
        }
        out.push_str(&s);
        out.push('\n');
    }
    if vertex {
        out.push_str(
            "void main() {\n    vivify_main();\n    gl_Position.y = gl_Position.y * vivify_frame.y;\n    gl_Position.z = (gl_Position.w - gl_Position.z) * 0.5;\n}\n",
        );
    } else {
        // vivify_frame.x = target height in pixels (GL's window origin is the bottom-left corner)
        let pre = "vec4 vivify_FragCoord;\n";
        out = out.replacen("void vivify_main", &format!("{pre}void vivify_main"), 1);
        out.push_str(
            "void main() {\n    vivify_FragCoord = vec4(gl_FragCoord.x, vivify_frame.y < 0.0 ? gl_FragCoord.y : vivify_frame.x - gl_FragCoord.y, 1.0 - gl_FragCoord.z, gl_FragCoord.w);\n    vivify_main();\n}\n",
        );
    }
    Ok(out)
}

fn scalar_kind(s: naga::Scalar) -> char {
    match s.kind {
        naga::ScalarKind::Float => 'f',
        naga::ScalarKind::Sint => 'i',
        naga::ScalarKind::Uint => 'u',
        naga::ScalarKind::Bool => 'b',
        _ => '?',
    }
}

fn reflect_blocks(module: &naga::Module, vertex: bool, out: &mut Reflection) {
    for (_, gv) in module.global_variables.iter() {
        if gv.space != naga::AddressSpace::Uniform {
            continue;
        }
        let Some(rb) = &gv.binding else { continue };
        // VivifyFrame is the engine's own (filled outside the reflection)
        if rb.binding == FRAME_BINDING {
            continue;
        }
        let ty = &module.types[gv.ty];
        let naga::TypeInner::Struct { members, span } = &ty.inner else { continue };
        if let Some(b) = out.blocks.iter_mut().find(|b| b.binding == rb.binding) {
            if vertex {
                b.vertex = true;
            } else {
                b.fragment = true;
            }
            continue;
        }
        let mut ms = Vec::new();
        for m in members {
            let (kind, components, count, stride) = match &module.types[m.ty].inner {
                naga::TypeInner::Scalar(s) => (scalar_kind(*s), 1, 1, 0),
                naga::TypeInner::Vector { size, scalar } => (scalar_kind(*scalar), *size as u32, 1, 0),
                naga::TypeInner::Matrix { columns, rows, scalar } => {
                    (scalar_kind(*scalar), *columns as u32 * *rows as u32, 1, 0)
                }
                naga::TypeInner::Array { base, size, stride } => {
                    let n = match size {
                        naga::ArraySize::Constant(n) => n.get(),
                        _ => 0,
                    };
                    let (k, c) = match &module.types[*base].inner {
                        naga::TypeInner::Scalar(s) => (scalar_kind(*s), 1),
                        naga::TypeInner::Vector { size, scalar } => (scalar_kind(*scalar), *size as u32),
                        naga::TypeInner::Matrix { columns, rows, scalar } => {
                            (scalar_kind(*scalar), *columns as u32 * *rows as u32)
                        }
                        _ => ('?', 0),
                    };
                    (k, c, n, *stride)
                }
                _ => ('?', 0, 1, 0),
            };
            ms.push(Member {
                name: m.name.clone().unwrap_or_default(),
                offset: m.offset,
                kind,
                components,
                count,
                stride,
            });
        }
        out.blocks.push(Block {
            name: ty.name.clone().unwrap_or_default(),
            binding: rb.binding,
            size: *span,
            members: ms,
            vertex,
            fragment: !vertex,
        });
    }
}

fn to_wgsl(src: &str, stage: naga::ShaderStage) -> Result<(String, naga::Module), String> {
    let mut fe = naga::front::glsl::Frontend::default();
    let opts = naga::front::glsl::Options::from(stage);
    let module = fe.parse(&opts, src).map_err(|e| e.emit_to_string(src))?;
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|e| e.emit_to_string(src))?;
    let mut wgsl = naga::back::wgsl::write_string(&module, &info, naga::back::wgsl::WriterFlags::empty())
        .map_err(|e| format!("wgsl out: {e}"))?;
    if stage == naga::ShaderStage::Fragment {
        // GLSL samples textures under divergent branches freely; WGSL's uniformity analysis rejects that
        wgsl.insert_str(0, "diagnostic(off, derivative_uniformity);\n");
    }
    // the WGSL must parse and validate again (what the browser's compiler sees)
    let back = naga::front::wgsl::parse_str(&wgsl).map_err(|e| format!("wgsl re-parse: {}", e.emit_to_string(&wgsl)))?;
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::default())
        .validate(&back)
        .map_err(|e| format!("wgsl re-validate: {}", e.emit_to_string(&wgsl)))?;
    Ok((wgsl, module))
}

/// Convert one GLES3 program (both stages in one text) to two WGSL modules + reflection.
pub fn convert_gles3(program: &str) -> Result<Converted, ConvertError> {
    // WebGPU has no geometry / tessellation stages (the fragment stage would read the geometry stage's outputs)
    for stage in ["GEOMETRY", "HULL", "DOMAIN"] {
        if program.lines().any(|l| l.trim() == format!("#ifdef {stage}")) {
            return Err(ConvertError { stage: "split", message: format!("{} stage (WebGPU has none)", stage.to_ascii_lowercase()), source: String::new() });
        }
    }
    let (v, f) = split_stages(program);
    let v = v.ok_or_else(|| ConvertError { stage: "split", message: "no VERTEX section".into(), source: String::new() })?;
    let f =
        f.ok_or_else(|| ConvertError { stage: "split", message: "no FRAGMENT section".into(), source: String::new() })?;
    let mut plan = BindingPlan::default();
    let vs = rewrite_stage(&v, true, &mut plan).map_err(|m| ConvertError { stage: "rewrite-v", message: m, source: v.clone() })?;
    let fs = rewrite_stage(&f, false, &mut plan).map_err(|m| ConvertError { stage: "rewrite-f", message: m, source: f.clone() })?;
    let (vertex_wgsl, vm) = to_wgsl(&vs, naga::ShaderStage::Vertex)
        .map_err(|m| ConvertError { stage: "vertex", message: m, source: vs.clone() })?;
    let (fragment_wgsl, fm) = to_wgsl(&fs, naga::ShaderStage::Fragment)
        .map_err(|m| ConvertError { stage: "fragment", message: m, source: fs.clone() })?;
    // every fragment input must be a vertex output (a pipeline with a gap fails to build)
    let locations = |m: &naga::Module, outputs: bool| -> Vec<u32> {
        let mut v = Vec::new();
        for ep in &m.entry_points {
            let mut add = |b: &Option<naga::Binding>, ty: naga::Handle<naga::Type>| match (b, &m.types[ty].inner) {
                (Some(naga::Binding::Location { location, .. }), _) => v.push(*location),
                (None, naga::TypeInner::Struct { members, .. }) => {
                    for mb in members {
                        if let Some(naga::Binding::Location { location, .. }) = &mb.binding {
                            v.push(*location);
                        }
                    }
                }
                _ => {}
            };
            if outputs {
                if let Some(r) = &ep.function.result {
                    add(&r.binding, r.ty);
                }
            } else {
                for a in &ep.function.arguments {
                    add(&a.binding, a.ty);
                }
            }
        }
        v
    };
    let vouts = locations(&vm, true);
    if let Some(missing) = locations(&fm, false).into_iter().find(|l| !vouts.contains(l)) {
        return Err(ConvertError { stage: "link", message: format!("fragment input location {missing} has no vertex output"), source: fs.clone() });
    }
    let mut reflection = Reflection { textures: plan.textures.clone(), ..Default::default() };
    reflect_blocks(&vm, true, &mut reflection);
    reflect_blocks(&fm, false, &mut reflection);
    // what naga made of each texture: a depth texture for shadow samplers (`texture_depth_2d`), the sample kind
    for t in reflection.textures.iter_mut() {
        for m in [&vm, &fm] {
            for (_, gv) in m.global_variables.iter() {
                let Some(rb) = &gv.binding else { continue };
                if rb.binding == t.texture_binding {
                    if let naga::TypeInner::Image { class, .. } = &m.types[gv.ty].inner {
                        match class {
                            naga::ImageClass::Depth { .. } => t.shadow = true,
                            naga::ImageClass::Sampled { kind: naga::ScalarKind::Sint, .. } => t.kind = 'i',
                            naga::ImageClass::Sampled { kind: naga::ScalarKind::Uint, .. } => t.kind = 'u',
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    for ep in &vm.entry_points {
        for arg in &ep.function.arguments {
            if let Some(naga::Binding::Location { location, .. }) = &arg.binding {
                let (components, kind) = match &vm.types[arg.ty].inner {
                    naga::TypeInner::Vector { size, scalar } => (*size as u32, scalar_kind(*scalar)),
                    naga::TypeInner::Scalar(s) => (1, scalar_kind(*s)),
                    _ => (0, '?'),
                };
                reflection.inputs.push(VertexInput {
                    name: arg.name.clone().unwrap_or_default(),
                    location: *location,
                    components,
                    kind,
                });
            }
        }
    }
    for ep in &fm.entry_points {
        if let Some(r) = &ep.function.result {
            let mut push = |b: &Option<naga::Binding>, ty: naga::Handle<naga::Type>| {
                if let Some(naga::Binding::Location { location, .. }) = b {
                    let c = match &fm.types[ty].inner {
                        naga::TypeInner::Vector { size, .. } => *size as u32,
                        _ => 1,
                    };
                    reflection.outputs.push((*location, c));
                }
            };
            match &fm.types[r.ty].inner {
                naga::TypeInner::Struct { members, .. } => {
                    for m in members {
                        push(&m.binding, m.ty);
                    }
                }
                _ => push(&r.binding, r.ty),
            }
        }
    }
    Ok(Converted { vertex_wgsl, fragment_wgsl, compute_wgsl: String::new(), reflection })
}
