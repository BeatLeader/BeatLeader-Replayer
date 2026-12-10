mod rewrite;

pub use rewrite::{rewrite_stage, BindingPlan};

pub const FRAME_BINDING: u32 = 0;

pub const VERTEX_BLOCK_BINDING: u32 = 1;

pub const FRAGMENT_BLOCK_BINDING: u32 = 2;

pub const FIRST_UNITY_BLOCK_BINDING: u32 = 3;

pub const FIRST_BUFFER_BINDING: u32 = 12;

pub const FIRST_TEXTURE_BINDING: u32 = 16;

use crate::pack::{Block, Converted, Member, Reflection, VertexInput};

/// Vertex attribute locations by Unity's HLSLcc input names.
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
        let naga::TypeInner::Struct { members, span } = &ty.inner else {
            continue;
        };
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
                naga::TypeInner::Vector { size, scalar } => {
                    (scalar_kind(*scalar), *size as u32, 1, 0)
                }
                naga::TypeInner::Matrix {
                    columns,
                    rows,
                    scalar,
                } => (scalar_kind(*scalar), *columns as u32 * *rows as u32, 1, 0),
                naga::TypeInner::Array { base, size, stride } => {
                    let n = match size {
                        naga::ArraySize::Constant(n) => n.get(),
                        _ => 0,
                    };
                    let (k, c) = match &module.types[*base].inner {
                        naga::TypeInner::Scalar(s) => (scalar_kind(*s), 1),
                        naga::TypeInner::Vector { size, scalar } => {
                            (scalar_kind(*scalar), *size as u32)
                        }
                        naga::TypeInner::Matrix {
                            columns,
                            rows,
                            scalar,
                        } => (scalar_kind(*scalar), *columns as u32 * *rows as u32),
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
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map_err(|e| e.emit_to_string(src))?;
    // naga writes an f32 as `{value}f`, digits only from 1e16 up
    let mut wgsl = crate::shader::literals::rewrite_rejected(
        &naga::back::wgsl::write_string(&module, &info, naga::back::wgsl::WriterFlags::empty())
            .map_err(|e| format!("wgsl out: {e}"))?,
    );
    if stage == naga::ShaderStage::Fragment {
        // GLSL samples textures under divergent branches freely; WGSL's uniformity analysis rejects
        // that
        wgsl.insert_str(0, "diagnostic(off, derivative_uniformity);\n");
    }
    // the WGSL must parse and validate again (what the browser's compiler sees)
    let back = naga::front::wgsl::parse_str(&wgsl)
        .map_err(|e| format!("wgsl re-parse: {}", e.emit_to_string(&wgsl)))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    )
    .validate(&back)
    .map_err(|e| format!("wgsl re-validate: {}", e.emit_to_string(&wgsl)))?;
    Ok((wgsl, module))
}

pub fn convert_gles3(program: &str) -> Result<Converted, ConvertError> {
    // WebGPU has no geometry / tessellation stages
    for stage in ["GEOMETRY", "HULL", "DOMAIN"] {
        if program
            .lines()
            .any(|l| l.trim() == format!("#ifdef {stage}"))
        {
            return Err(ConvertError {
                stage: "split",
                message: format!("{} stage (WebGPU has none)", stage.to_ascii_lowercase()),
                source: String::new(),
            });
        }
    }
    let (v, f) = split_stages(program);
    let v = v.ok_or_else(|| ConvertError {
        stage: "split",
        message: "no VERTEX section".into(),
        source: String::new(),
    })?;
    let f = f.ok_or_else(|| ConvertError {
        stage: "split",
        message: "no FRAGMENT section".into(),
        source: String::new(),
    })?;
    let mut plan = BindingPlan::default();
    let vs = rewrite_stage(&v, true, &mut plan).map_err(|m| ConvertError {
        stage: "rewrite-v",
        message: m,
        source: v.clone(),
    })?;
    let fs = rewrite_stage(&f, false, &mut plan).map_err(|m| ConvertError {
        stage: "rewrite-f",
        message: m,
        source: f.clone(),
    })?;
    let (vertex_wgsl, vm) = to_wgsl(&vs, naga::ShaderStage::Vertex).map_err(|m| ConvertError {
        stage: "vertex",
        message: m,
        source: vs.clone(),
    })?;
    let (fragment_wgsl, fm) =
        to_wgsl(&fs, naga::ShaderStage::Fragment).map_err(|m| ConvertError {
            stage: "fragment",
            message: m,
            source: fs.clone(),
        })?;
    // every fragment input must be a vertex output (a pipeline with a gap fails to build)
    let locations = |m: &naga::Module, outputs: bool| -> Vec<u32> {
        let mut v = Vec::new();
        for ep in &m.entry_points {
            let mut add = |b: &Option<naga::Binding>, ty: naga::Handle<naga::Type>| match (
                b,
                &m.types[ty].inner,
            ) {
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
    if let Some(missing) = locations(&fm, false)
        .into_iter()
        .find(|l| !vouts.contains(l))
    {
        return Err(ConvertError {
            stage: "link",
            message: format!("fragment input location {missing} has no vertex output"),
            source: fs.clone(),
        });
    }
    let mut reflection = Reflection {
        textures: plan.textures.clone(),
        ..Default::default()
    };
    reflect_blocks(&vm, true, &mut reflection);
    reflect_blocks(&fm, false, &mut reflection);
    // what naga made of each texture: a depth texture for shadow samplers (`texture_depth_2d`), the
    // sample kind
    for t in reflection.textures.iter_mut() {
        for m in [&vm, &fm] {
            for (_, gv) in m.global_variables.iter() {
                let Some(rb) = &gv.binding else { continue };
                if rb.binding == t.texture_binding {
                    if let naga::TypeInner::Image { class, .. } = &m.types[gv.ty].inner {
                        match class {
                            naga::ImageClass::Depth { .. } => t.shadow = true,
                            naga::ImageClass::Sampled {
                                kind: naga::ScalarKind::Sint,
                                ..
                            } => t.kind = 'i',
                            naga::ImageClass::Sampled {
                                kind: naga::ScalarKind::Uint,
                                ..
                            } => t.kind = 'u',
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
                    naga::TypeInner::Vector { size, scalar } => {
                        (*size as u32, scalar_kind(*scalar))
                    }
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
    Ok(Converted {
        vertex_wgsl,
        fragment_wgsl,
        compute_wgsl: String::new(),
        reflection,
    })
}
