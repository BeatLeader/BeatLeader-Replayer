//! Browser privacy settings can hold the adapter at the WebGPU defaults: every layout without
//! Vivify fits those; a Vivify program that does not fit is left out.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StageCounts {
    pub sampled_textures: u32,
    pub samplers: u32,
    pub storage_buffers: u32,
    pub uniform_buffers: u32,
    pub storage_textures: u32,
}

pub const STAGES: [(&str, wgpu::ShaderStages); 3] = [
    ("vertex", wgpu::ShaderStages::VERTEX),
    ("fragment", wgpu::ShaderStages::FRAGMENT),
    ("compute", wgpu::ShaderStages::COMPUTE),
];

pub fn stage_counts(groups: &[&[wgpu::BindGroupLayoutEntry]]) -> [StageCounts; 3] {
    let mut out = [StageCounts::default(); 3];
    for g in groups {
        for e in g.iter() {
            let n = e.count.map_or(1, |c| c.get());
            for (i, (_, stage)) in STAGES.iter().enumerate() {
                if !e.visibility.contains(*stage) {
                    continue;
                }
                let c = &mut out[i];
                match e.ty {
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        ..
                    } => c.uniform_buffers += n,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { .. },
                        ..
                    } => c.storage_buffers += n,
                    wgpu::BindingType::Sampler(_) => c.samplers += n,
                    wgpu::BindingType::Texture { .. } | wgpu::BindingType::ExternalTexture => {
                        c.sampled_textures += n
                    }
                    wgpu::BindingType::StorageTexture { .. } => c.storage_textures += n,
                    _ => {}
                }
            }
        }
    }
    out
}

pub fn exceeded(groups: &[&[wgpu::BindGroupLayoutEntry]], limits: &wgpu::Limits) -> Option<String> {
    if groups.len() as u32 > limits.max_bind_groups {
        return Some(format!(
            "{} bind groups, limit {}",
            groups.len(),
            limits.max_bind_groups
        ));
    }
    let (mut dyn_uniform, mut dyn_storage) = (0, 0);
    for g in groups {
        if let Some(b) = g.iter().map(|e| e.binding).max() {
            if b >= limits.max_bindings_per_bind_group {
                return Some(format!(
                    "binding number {b}, limit {}",
                    limits.max_bindings_per_bind_group
                ));
            }
        }
        for e in g.iter() {
            if let wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: true,
                ..
            } = e.ty
            {
                match ty {
                    wgpu::BufferBindingType::Uniform => dyn_uniform += 1,
                    _ => dyn_storage += 1,
                }
            }
        }
    }
    if dyn_uniform > limits.max_dynamic_uniform_buffers_per_pipeline_layout {
        return Some(format!(
            "{dyn_uniform} dynamic uniform buffers, limit {}",
            limits.max_dynamic_uniform_buffers_per_pipeline_layout
        ));
    }
    if dyn_storage > limits.max_dynamic_storage_buffers_per_pipeline_layout {
        return Some(format!(
            "{dyn_storage} dynamic storage buffers, limit {}",
            limits.max_dynamic_storage_buffers_per_pipeline_layout
        ));
    }
    for (c, (stage, _)) in stage_counts(groups).iter().zip(STAGES) {
        for (n, limit, what) in [
            (
                c.sampled_textures,
                limits.max_sampled_textures_per_shader_stage,
                "sampled textures",
            ),
            (c.samplers, limits.max_samplers_per_shader_stage, "samplers"),
            (
                c.storage_buffers,
                limits.max_storage_buffers_per_shader_stage,
                "storage buffers",
            ),
            (
                c.uniform_buffers,
                limits.max_uniform_buffers_per_shader_stage,
                "uniform buffers",
            ),
            (
                c.storage_textures,
                limits.max_storage_textures_per_shader_stage,
                "storage textures",
            ),
        ] {
            if n > limit {
                return Some(format!("{n} {what} in the {stage} stage, limit {limit}"));
            }
        }
    }
    None
}

pub fn player_layouts() -> Vec<(String, Vec<Vec<wgpu::BindGroupLayoutEntry>>)> {
    let names = [
        "env scene",
        "env mirror",
        "env particles",
        "env lines",
        "env (objects set)",
    ];
    let mut out: Vec<(String, Vec<Vec<wgpu::BindGroupLayoutEntry>>)> =
        crate::renderer::FRAME_VARIANTS
            .iter()
            .zip(names)
            .map(|(&m, name)| {
                (
                    name.to_string(),
                    vec![
                        crate::renderer::frame_entries(m),
                        crate::renderer::material_entries(),
                    ],
                )
            })
            .collect();
    let (objects, grab) = crate::objects::ObjectRenderer::layout_entries();
    let (instances, reflection) = crate::objects::ObjectRenderer::track_mirror_layout_entries();
    let frame = crate::renderer::frame_entries(crate::objects::FRAME_OBJECTS);
    out.push(("objects".into(), vec![frame.clone(), objects.clone()]));
    out.push((
        "objects TrackMirror".into(),
        vec![
            frame.clone(),
            instances,
            crate::renderer::material_entries(),
            reflection,
        ],
    ));
    out.push(("objects grab".into(), vec![frame, objects, grab]));
    out
}

#[cfg(test)]
pub(crate) fn used_bindings(
    wgsl: &str,
) -> Vec<(
    naga::ShaderStage,
    String,
    std::collections::BTreeSet<(u32, u32)>,
)> {
    let module =
        naga::front::wgsl::parse_str(wgsl).unwrap_or_else(|e| panic!("{}", e.emit_to_string(wgsl)));
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{}", e.emit_to_string(wgsl)));
    module
        .entry_points
        .iter()
        .enumerate()
        .map(|(i, ep)| {
            let fi = info.get_entry_point(i);
            let set = module
                .global_variables
                .iter()
                .filter(|(h, _)| !fi[*h].is_empty())
                .filter_map(|(_, gv)| gv.binding.as_ref().map(|b| (b.group, b.binding)))
                .collect();
            (ep.stage, ep.name.clone(), set)
        })
        .collect()
}

/// Fragment built-ins count against the same maxInterStageShaderVariables limit.
#[cfg(test)]
pub(crate) fn inter_stage(wgsl: &str) -> Vec<(naga::ShaderStage, String, u32, u32)> {
    use naga::{Binding, BuiltIn, TypeInner};
    let module =
        naga::front::wgsl::parse_str(wgsl).unwrap_or_else(|e| panic!("{}", e.emit_to_string(wgsl)));
    let walk = |ty: naga::Handle<naga::Type>,
                binding: Option<&Binding>,
                locs: &mut u32,
                builtins: &mut u32| {
        let mut one = |b: &Binding| match b {
            Binding::Location { location, .. } => *locs = (*locs).max(location + 1),
            Binding::BuiltIn(
                BuiltIn::FrontFacing
                | BuiltIn::SampleIndex
                | BuiltIn::SampleMask
                | BuiltIn::PrimitiveIndex,
            ) => *builtins += 1,
            _ => {}
        };
        match (&module.types[ty].inner, binding) {
            (_, Some(b)) => one(b),
            (TypeInner::Struct { members, .. }, None) => members
                .iter()
                .filter_map(|m| m.binding.as_ref())
                .for_each(one),
            _ => {}
        }
    };
    module
        .entry_points
        .iter()
        .filter(|ep| {
            matches!(
                ep.stage,
                naga::ShaderStage::Vertex | naga::ShaderStage::Fragment
            )
        })
        .map(|ep| {
            let (mut locs, mut builtins) = (0, 0);
            if ep.stage == naga::ShaderStage::Vertex {
                if let Some(r) = &ep.function.result {
                    walk(r.ty, r.binding.as_ref(), &mut locs, &mut builtins);
                }
            } else {
                for a in &ep.function.arguments {
                    walk(a.ty, a.binding.as_ref(), &mut locs, &mut builtins);
                }
            }
            (ep.stage, ep.name.clone(), locs, builtins)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn player_layouts_fit_the_default_limits() {
        let limits = wgpu::Limits::default();
        for (name, groups) in player_layouts() {
            let refs: Vec<&[wgpu::BindGroupLayoutEntry]> =
                groups.iter().map(|g| g.as_slice()).collect();
            let c = stage_counts(&refs);
            println!(
                "{name}: groups {}; vertex tex {} smp {} sto {} uni {}; fragment tex {} smp {} sto {} uni {}",
                refs.len(),
                c[0].sampled_textures,
                c[0].samplers,
                c[0].storage_buffers,
                c[0].uniform_buffers,
                c[1].sampled_textures,
                c[1].samplers,
                c[1].storage_buffers,
                c[1].uniform_buffers
            );
            assert_eq!(exceeded(&refs, &limits), None, "{name}");
        }
        // the whole frame group + a material does not fit (the reason for the frame variants)
        let all = crate::renderer::frame_entries((1 << 20) - 1);
        let material = crate::renderer::material_entries();
        let before = stage_counts(&[&all, &material]);
        assert_eq!(
            (before[0].sampled_textures, before[1].sampled_textures),
            (18, 19)
        );
        assert_eq!(
            exceeded(&[&all, &material], &limits).as_deref(),
            Some("18 sampled textures in the vertex stage, limit 16")
        );
    }

    /// The environment families and the objects are checked in material.rs and objects/mod.rs.
    #[test]
    fn other_programs_fit_the_default_limits() {
        let limits = wgpu::Limits::default();
        let sources = [
            ("post", include_str!("shaders/post.wgsl").to_string()),
            ("cinema", include_str!("shaders/cinema.wgsl").to_string()),
            ("overlay", crate::overlay::SHADER.to_string()),
            ("song view", crate::song_view::SHADER.to_string()),
            (
                "side view composite",
                crate::side_views::composite_source(
                    "texture_depth_2d",
                    "let cov = select(0.0, 1.0, textureLoad(depth, p, 0) > 0.0);",
                ),
            ),
        ];
        for (name, src) in &sources {
            for (stage, entry, locs, builtins) in inter_stage(src) {
                println!("{name} {entry} ({stage:?}): {locs} locations, {builtins} built-ins");
                assert!(
                    locs + builtins <= limits.max_inter_stage_shader_variables,
                    "{name} {entry}"
                );
            }
        }
        let env = crate::env::VERTEX_LAYOUT;
        println!(
            "environment vertex layout: {} attributes, stride {}",
            env.attributes.len(),
            env.array_stride
        );
        assert!(
            env.attributes.len() as u32 <= limits.max_vertex_attributes
                && env.array_stride <= limits.max_vertex_buffer_array_stride as u64
        );
    }

    /// Skipped without an adapter or the packs (web/envs, web/objects.bsobj.gz).
    #[test]
    fn renderer_at_the_default_limits() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let gz = |p: &std::path::Path| -> Option<Vec<u8>> {
            let bytes = std::fs::read(p).ok()?;
            let mut raw = Vec::new();
            std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw)
                .ok()?;
            Some(raw)
        };
        let Some(objects) = gz(&root.join("web/objects.bsobj.gz")) else {
            eprintln!("no web/objects.bsobj.gz: skipped");
            return;
        };
        let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(
            crate::gpu::instance(),
            None,
            crate::gpu::LimitsChoice::SpecDefault,
        )) else {
            eprintln!("no adapter: skipped");
            return;
        };
        assert_eq!(
            gpu.device.limits().max_sampled_textures_per_shader_stage,
            16
        );
        let errors: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = errors.clone();
        gpu.device
            .on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
                sink.lock().unwrap().push(e.to_string())
            }));
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut r = crate::Renderer::new(&gpu.device, &gpu.queue, format);
        r.objects
            .load_assets(&gpu.device, &gpu.queue, &objects)
            .expect("objects");
        let (w, h) = (96, 64);
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test target"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let mut loaded = 0;
        // bigmirror: the mirror; bts: particles, soft depth, clouds; billie: water, rain, lightmaps
        for env in ["bigmirror", "bts", "billie"] {
            let Some(pack) = gz(&root.join(format!("web/envs/{env}.bsenv.gz"))) else {
                continue;
            };
            r.load_env(&gpu.device, &gpu.queue, &pack)
                .unwrap_or_else(|e| panic!("{env}: {e}"));
            for direct in [false, true] {
                r.set_direct_draws(&gpu.device, direct);
                r.render(&gpu.device, &gpu.queue, &view, w, h, 10.0);
                let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            }
            r.set_direct_draws(&gpu.device, false);
            loaded += 1;
        }
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let errors = errors.lock().unwrap();
        assert!(
            errors.is_empty(),
            "{} validation errors, the first: {}",
            errors.len(),
            errors[0]
        );
        eprintln!("{loaded} environments rendered at the default limits");
    }
}
