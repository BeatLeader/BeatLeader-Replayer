use std::collections::HashMap;

use super::{
    input_location, FIRST_BUFFER_BINDING, FIRST_TEXTURE_BINDING, FIRST_UNITY_BLOCK_BINDING,
    FRAGMENT_BLOCK_BINDING, VERTEX_BLOCK_BINDING,
};
use crate::pack::{TextureDimension, TextureSlot};

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Ident(String),
    Other(String),
}

fn tokens(line: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let b = line.as_bytes();
    let mut i = 0;
    let mut other = String::new();
    while i < b.len() {
        let c = b[i] as char;
        if c.is_ascii_alphabetic() || c == '_' {
            if !other.is_empty() {
                out.push(Token::Other(std::mem::take(&mut other)));
            }
            let s = i;
            while i < b.len() && ((b[i] as char).is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push(Token::Ident(line[s..i].to_string()));
            continue;
        }
        if c.is_ascii_digit() {
            let s = i;
            while i < b.len() && ((b[i] as char).is_ascii_alphanumeric() || b[i] == b'.') {
                if (b[i] == b'e' || b[i] == b'E')
                    && i + 1 < b.len()
                    && (b[i + 1] == b'-' || b[i + 1] == b'+')
                {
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
        out.push(Token::Other(other));
    }
    out
}

fn idents(line: &str) -> Vec<String> {
    tokens(line)
        .into_iter()
        .filter_map(|t| match t {
            Token::Ident(s) => Some(s),
            _ => None,
        })
        .collect()
}

const PRECISIONS: &[&str] = &["highp", "mediump", "lowp"];

fn sampler_kind(t: &str) -> Option<(TextureDimension, bool, char)> {
    let (kind, rest) = match t.as_bytes().first() {
        Some(b'u') => ('u', &t[1..]),
        Some(b'i') => ('i', &t[1..]),
        _ => ('f', t),
    };
    Some(match rest {
        "sampler2D" => (TextureDimension::D2, false, kind),
        "sampler2DShadow" => (TextureDimension::D2, true, kind),
        "sampler2DArray" => (TextureDimension::D2Array, false, kind),
        "sampler2DArrayShadow" => (TextureDimension::D2Array, true, kind),
        "sampler3D" => (TextureDimension::D3, false, kind),
        "samplerCube" => (TextureDimension::Cube, false, kind),
        "samplerCubeShadow" => (TextureDimension::Cube, true, kind),
        "samplerCubeArray" => (TextureDimension::CubeArray, false, kind),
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

fn texture_type(dim: &TextureDimension, kind: char) -> String {
    let d = match dim {
        TextureDimension::D2 => "texture2D",
        TextureDimension::D2Array => "texture2DArray",
        TextureDimension::D3 => "texture3D",
        TextureDimension::Cube => "textureCube",
        TextureDimension::CubeArray => "textureCubeArray",
    };
    format!("{}{d}", kind_prefix(kind))
}

fn combined_type(dim: &TextureDimension, shadow: bool, kind: char) -> String {
    let p = kind_prefix(kind);
    let d = match dim {
        TextureDimension::D2 => "sampler2D",
        TextureDimension::D2Array => "sampler2DArray",
        TextureDimension::D3 => "sampler3D",
        TextureDimension::Cube => "samplerCube",
        TextureDimension::CubeArray => "samplerCubeArray",
    };
    format!("{p}{d}{}", if shadow { "Shadow" } else { "" })
}

#[derive(Debug, Default)]
pub struct BindingPlan {
    pub textures: Vec<TextureSlot>,
    pub unity_blocks: Vec<(String, u32)>,
    pub buffers: Vec<String>,
    pub varyings: HashMap<String, u32>,
}

impl BindingPlan {
    fn texture(
        &mut self,
        name: &str,
        dim: TextureDimension,
        shadow: bool,
        kind: char,
    ) -> TextureSlot {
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
            layers: Vec::new(),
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
        // WebGPU has no precision qualifiers (and naga rejects them on block members): everything
        // is 32-bit
        if t.starts_with("precision ") {
            continue;
        }
        // multiview (STEREO_MULTIVIEW_ON variants): the viewer renders one view, the left eye
        if t.starts_with("layout(num_views") {
            continue;
        }
        if t.starts_with("#define UNITY_BINDING") || t.starts_with("#define UNITY_LOCATION") {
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
            let name = ids
                .iter()
                .skip_while(|s| s.as_str() != "uniform")
                .nth(1)
                .cloned()
                .unwrap_or_default();
            let b = plan.unity_block(&name);
            body.push(format!(
                "layout(set = 0, binding = {b}, std140) uniform {name} {{"
            ));
            in_block = true;
            continue;
        }
        // storage buffers (procedural-instancing particle variants): `layout(std430, binding = 0)
        // readonly buffer X {`
        if t.starts_with("layout(std430") && ids.iter().any(|s| s == "buffer") {
            let name = ids
                .iter()
                .skip_while(|s| s.as_str() != "buffer")
                .nth(1)
                .cloned()
                .unwrap_or_default();
            let b = FIRST_BUFFER_BINDING
                + plan
                    .buffers
                    .iter()
                    .position(|n| *n == name)
                    .unwrap_or_else(|| {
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
        let mut ids_np: Vec<&str> = ids
            .iter()
            .map(|s| s.as_str())
            .filter(|s| !PRECISIONS.contains(s))
            .collect();
        if ids_np.first() == Some(&"UNITY_LOCATION") {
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
            let decl = t.trim_start_matches("UNITY_LOCATION").trim_start();
            let decl = decl
                .split_once("uniform")
                .map(|(_, r)| r.trim())
                .unwrap_or(decl);
            loose.push(decl.to_string());
            if loose_at.is_none() {
                loose_at = Some(body.len());
            }
            continue;
        }
        let q = ids_np.iter().position(|s| *s == "in" || *s == "out");
        if let Some(qi) = q {
            let is_decl = !t.starts_with("layout")
                && t.ends_with(';')
                && !t.contains('=')
                && !t.contains('(')
                && ids_np[..qi].iter().all(|s| {
                    matches!(
                        *s,
                        "flat" | "smooth" | "noperspective" | "centroid" | "layout" | "location"
                    )
                })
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
                let flat = !ids_np[..qi].contains(&"flat")
                    && dir == (if vertex { "out" } else { "in" })
                    && (ty.starts_with('u') || ty.starts_with('i'));
                body.push(format!(
                    "layout(location = {loc}) {}{}",
                    if flat { "flat " } else { "" },
                    t
                ));
                continue;
            }
        }
        body.push(line.to_string());
    }
    let block_name = if vertex {
        "VivifyVertex"
    } else {
        "VivifyFragment"
    };
    let block_binding = if vertex {
        VERTEX_BLOCK_BINDING
    } else {
        FRAGMENT_BLOCK_BINDING
    };
    let frame = "layout(set = 0, binding = 0, std140) uniform VivifyFrame { vec4 vivify_frame; };"
        .to_string();
    let mut header = vec![frame];
    if !loose.is_empty() {
        let mut b =
            format!("layout(set = 0, binding = {block_binding}, std140) uniform {block_name} {{\n");
        for d in &loose {
            b.push_str("    ");
            b.push_str(d);
            b.push('\n');
        }
        b.push_str("};");
        header.push(b);
    }
    let at = loose_at.unwrap_or_else(|| {
        body.iter()
            .position(|l| !l.trim_start().starts_with('#'))
            .unwrap_or(body.len())
    });
    for (k, h) in header.into_iter().enumerate() {
        body.insert(at + k, h);
    }
    let names: HashMap<&str, &TextureSlot> =
        samplers.iter().map(|(n, s)| (n.as_str(), s)).collect();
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
                Token::Ident(id) => {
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
                Token::Other(o) => s.push_str(&o),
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
