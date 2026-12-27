use super::*;

pub(super) const STRIDE: u64 = pack::VERTEX_STRIDE;

const OFF_COLOR: u64 = 40;

pub(super) fn attr_offset(location: u32) -> u64 {
    match location {
        0 => 0,
        1 => 12,
        2 => 24,
        3 => OFF_COLOR,
        4..=11 => 56 + 16 * (location as u64 - 4),
        _ => OFF_COLOR,
    }
}

/// Diagnostic (bsr-shot --vivify-full-layout): every reflection binding in both stages.
pub static PROGRAM_LAYOUT_AB: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub const AB_FULL_LAYOUT: u32 = 1;

/// Diagnostic (bsr-shot --vivify-max-textures): a per-stage sampled texture limit (0: the
/// device's).
pub static PROGRAM_TEXTURE_LIMIT: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

fn declared_bindings(wgsl: &str) -> std::collections::BTreeSet<u32> {
    let mut out = std::collections::BTreeSet::new();
    let mut rest = wgsl;
    while let Some(i) = rest.find("@binding(") {
        rest = &rest[i + "@binding(".len()..];
        if let Some(n) = rest.find(')').and_then(|j| rest[..j].trim().parse().ok()) {
            out.insert(n);
        }
    }
    out
}

fn program_binding_types(refl: &pack::Reflection) -> Vec<(u32, wgpu::BindingType)> {
    let uniform = wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: false,
        min_binding_size: None,
    };
    let mut out = vec![(0, uniform)];
    out.extend(refl.blocks.iter().map(|b| (b.binding, uniform)));
    let depth_samplers = depth_samplers(refl);
    let sampler = |comparison: bool, binding: u32| {
        wgpu::BindingType::Sampler(if comparison {
            wgpu::SamplerBindingType::Comparison
        } else if depth_samplers.contains(&binding) {
            wgpu::SamplerBindingType::NonFiltering
        } else {
            wgpu::SamplerBindingType::Filtering
        })
    };
    for t in &refl.textures {
        let view_dimension = match t.dim {
            TextureDimension::D2 => wgpu::TextureViewDimension::D2,
            TextureDimension::D2Array => wgpu::TextureViewDimension::D2Array,
            TextureDimension::D3 => wgpu::TextureViewDimension::D3,
            TextureDimension::Cube => wgpu::TextureViewDimension::Cube,
            TextureDimension::CubeArray => wgpu::TextureViewDimension::CubeArray,
        };
        let sample_type = if t.shadow {
            wgpu::TextureSampleType::Depth
        } else {
            match t.kind {
                'i' => wgpu::TextureSampleType::Sint,
                'u' => wgpu::TextureSampleType::Uint,
                // the camera's depth texture is R32Float, AudioLink's Rgba32Float: unfilterable
                _ => wgpu::TextureSampleType::Float {
                    filterable: !unfilterable(&t.name),
                },
            }
        };
        out.push((
            t.texture_binding,
            wgpu::BindingType::Texture {
                sample_type,
                view_dimension,
                multisampled: false,
            },
        ));
        out.push((t.sampler_binding, sampler(t.shadow, t.sampler_binding)));
    }
    for s in &refl.samplers {
        out.push((s.binding, sampler(s.comparison, s.binding)));
    }
    if let Some(g) = &refl.geometry {
        for (b, read_only) in [
            (g.vertex_binding, true),
            (g.index_binding, true),
            (g.out_binding, false),
            (g.draw_binding, true),
        ] {
            out.push((
                b,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            ));
        }
    }
    out
}

pub fn compute_entries(refl: &pack::Reflection, compute: &str) -> Vec<wgpu::BindGroupLayoutEntry> {
    let cs = declared_bindings(compute);
    let mut out: Vec<wgpu::BindGroupLayoutEntry> = Vec::new();
    for (binding, ty) in program_binding_types(refl) {
        if cs.contains(&binding) && !out.iter().any(|e| e.binding == binding) {
            out.push(wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty,
                count: None,
            });
        }
    }
    out
}

/// WebGPU's limits are per stage; the translator binds a D3D11 sampler register once.
pub fn program_entries(
    refl: &pack::Reflection,
    vertex: &str,
    fragment: &str,
) -> Vec<wgpu::BindGroupLayoutEntry> {
    let (vs, fs) = (declared_bindings(vertex), declared_bindings(fragment));
    let mut out: Vec<wgpu::BindGroupLayoutEntry> = Vec::new();
    for (binding, ty) in program_binding_types(refl) {
        let mut visibility = wgpu::ShaderStages::NONE;
        if vs.contains(&binding) {
            visibility |= wgpu::ShaderStages::VERTEX;
        }
        if fs.contains(&binding) {
            visibility |= wgpu::ShaderStages::FRAGMENT;
        }
        if !visibility.is_empty() && !out.iter().any(|e| e.binding == binding) {
            out.push(wgpu::BindGroupLayoutEntry {
                binding,
                visibility,
                ty,
                count: None,
            });
        }
    }
    out
}

pub fn program_entries_full(refl: &pack::Reflection) -> Vec<wgpu::BindGroupLayoutEntry> {
    let storage = |ty: &wgpu::BindingType| {
        matches!(
            ty,
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { .. },
                ..
            }
        )
    };
    program_binding_types(refl)
        .into_iter()
        .filter(|(_, ty)| {
            !matches!(
                ty,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    ..
                }
            )
        })
        .map(|(binding, ty)| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: if storage(&ty) {
                wgpu::ShaderStages::VERTEX
            } else {
                wgpu::ShaderStages::VERTEX_FRAGMENT
            },
            ty,
            count: None,
        })
        .collect()
}

fn split_top(s: &str) -> Vec<&str> {
    let (mut level, mut start, mut out) = (0i32, 0, Vec::new());
    for (k, c) in s.char_indices() {
        match c {
            '(' | '<' => level += 1,
            ')' | '>' => level -= 1,
            ',' if level == 0 => {
                out.push(&s[start..k]);
                start = k + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

fn varying_of(item: &str) -> (u32, u32) {
    if let Some(i) = item.find("@location(") {
        let rest = &item[i + "@location(".len()..];
        if let Some(n) = rest
            .find(')')
            .and_then(|j| rest[..j].trim().parse::<u32>().ok())
        {
            return (n + 1, 0);
        }
    }
    if let Some(i) = item.find("@builtin(") {
        let rest = &item[i + "@builtin(".len()..];
        if let Some(j) = rest.find(')') {
            return (
                0,
                u32::from(
                    [
                        "front_facing",
                        "sample_index",
                        "sample_mask",
                        "primitive_index",
                    ]
                    .contains(&rest[..j].trim()),
                ),
            );
        }
    }
    (0, 0)
}

fn struct_varyings(wgsl: &str, name: &str) -> Option<(u32, u32)> {
    let mut at = 0;
    while let Some(i) = wgsl[at..].find("struct ") {
        let rest = &wgsl[at + i + "struct ".len()..];
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        if &rest[..end] == name {
            let open = rest.find('{')?;
            let close = open + rest[open..].find('}')?;
            return Some(
                split_top(&rest[open + 1..close])
                    .into_iter()
                    .map(varying_of)
                    .fold((0, 0), |a, v| (a.0.max(v.0), a.1 + v.1)),
            );
        }
        at += i + "struct ".len();
    }
    None
}

pub fn program_varyings(vertex: &str, fragment: &str) -> Option<u32> {
    let v = &vertex[vertex.find("@vertex")?..];
    let ret = &v[v.find("->")? + 2..];
    let ret = ret[..ret.find('{')?].trim();
    let vout = if ret.contains('@') {
        varying_of(ret)
    } else {
        struct_varyings(vertex, ret)?
    };
    let f = &fragment[fragment.find("@fragment")?..];
    let open = f.find('(')?;
    let mut depth = 0i32;
    let mut close = None;
    for (k, c) in f[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(open + k);
                    break;
                }
            }
            _ => {}
        }
    }
    let mut fin = (0u32, 0u32);
    for item in split_top(&f[open + 1..close?])
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let (l, b) = if item.contains('@') {
            varying_of(item)
        } else {
            struct_varyings(fragment, item.split(':').nth(1)?.trim())?
        };
        fin = (fin.0.max(l), fin.1 + b);
    }
    Some((vout.0 + vout.1).max(fin.0 + fin.1))
}

pub fn program_fits(
    refl: &pack::Reflection,
    entries: &[wgpu::BindGroupLayoutEntry],
    vertex: &str,
    fragment: &str,
    limits: &wgpu::Limits,
) -> Result<(), String> {
    if let Some(why) = crate::limits::exceeded(&[entries], limits) {
        return Err(why);
    }
    if refl.geometry.is_none() {
        if let Some(l) = refl.inputs.iter().map(|i| i.location).max() {
            if l >= limits.max_vertex_attributes
                || refl.inputs.len() as u32 > limits.max_vertex_attributes
            {
                return Err(format!(
                    "vertex attribute location {l} ({} attributes), limit {}",
                    refl.inputs.len(),
                    limits.max_vertex_attributes
                ));
            }
        }
    }
    if let Some(n) = refl.outputs.iter().map(|(l, _)| l + 1).max() {
        if n > limits.max_color_attachments {
            return Err(format!(
                "{n} color outputs, limit {}",
                limits.max_color_attachments
            ));
        }
    }
    if let Some(n) = program_varyings(vertex, fragment) {
        if n > limits.max_inter_stage_shader_variables {
            return Err(format!(
                "{n} inter-stage variables, limit {}",
                limits.max_inter_stage_shader_variables
            ));
        }
    }
    Ok(())
}

pub(super) fn is_depth_texture(name: &str) -> bool {
    DEPTH_TEXTURES.contains(&name)
}

fn unfilterable(name: &str) -> bool {
    is_depth_texture(name) || name == AUDIO_LINK_TEXTURE
}

pub(super) fn depth_samplers(refl: &pack::Reflection) -> Vec<u32> {
    let depth: Vec<&pack::TextureSlot> = refl
        .textures
        .iter()
        .filter(|t| unfilterable(&t.name) && !t.shadow)
        .collect();
    if depth.is_empty() {
        return Vec::new();
    }
    let mut v: Vec<u32> = depth.iter().map(|t| t.sampler_binding).collect();
    v.extend(
        refl.sampled
            .iter()
            .filter(|(t, _)| depth.iter().any(|d| d.texture_binding == *t))
            .map(|(_, s)| *s),
    );
    v.sort();
    v.dedup();
    v
}
