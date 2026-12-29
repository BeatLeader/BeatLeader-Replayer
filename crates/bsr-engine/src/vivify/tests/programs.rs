use super::*;

#[test]
fn tessellator_wgsl_matches_reference() {
    use bsr_vivify::shader::tess::{TriPattern, PART_EVEN, PART_INTEGER, PART_ODD, WGSL};
    let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(
        crate::gpu::instance(),
        None,
        crate::gpu::LimitsChoice::SpecDefault,
    )) else {
        eprintln!("no adapter: skipped");
        return;
    };
    let (device, queue) = (&gpu.device, &gpu.queue);
    let cases: Vec<([f32; 3], f32, u32)> = vec![
        ([5.0; 3], 5.0, PART_INTEGER),
        ([1.0; 3], 1.0, PART_INTEGER),
        ([2.0, 7.3, 3.1], 4.4, PART_INTEGER),
        ([7.9, 6.2, 9.4], 7.83, PART_ODD),
        ([1.0, 1.0, 1.0], 1.0, PART_ODD),
        ([12.5, 1.0, 9.9], 3.2, PART_ODD),
        ([2.0, 5.5, 63.0], 30.1, PART_EVEN),
        ([0.0, 5.0, 5.0], 5.0, PART_INTEGER),
    ];
    let src = format!(
        "@group(0) @binding(0) var<storage, read> cfg: array<vec4<f32>>;\n@group(0) @binding(1) var<storage, read_write> outp: array<f32>;\nvar<private> w: u32;\nfn ts_triangle(a: vec3<f32>, b: vec3<f32>, c: vec3<f32>) {{\n    for (var k = 0u; k < 3u; k = k + 1u) {{\n        let p = select(select(c, b, k == 1u), a, k == 0u);\n        outp[w] = p.x;\n        outp[w + 1u] = p.y;\n        outp[w + 2u] = p.z;\n        w = w + 3u;\n    }}\n}}\n{WGSL}\n@compute @workgroup_size(1)\nfn main(@builtin(workgroup_id) id: vec3<u32>) {{\n    let e = cfg[id.x * 2u];\n    let x = cfg[id.x * 2u + 1u];\n    w = id.x * 40000u + 1u;\n    var n = 0u;\n    if (ts_setup(e.xyz, e.w, u32(x.x), 64.0f)) {{\n        n = ts_count();\n        ts_run();\n    }}\n    outp[id.x * 40000u] = f32(n);\n}}\n"
    );
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("tess test"),
        source: wgpu::ShaderSource::Wgsl(src.into()),
    });
    let pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let cfg: Vec<f32> = cases
        .iter()
        .flat_map(|(e, i, m)| [e[0], e[1], e[2], *i, *m as f32, 0.0, 0.0, 0.0])
        .collect();
    let cfg_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&cfg),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let size = (cases.len() * 40000 * 4) as u64;
    let out = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let read = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipe.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: cfg_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: out.as_entire_binding(),
            },
        ],
    });
    let mut enc = device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipe);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(cases.len() as u32, 1, 1);
    }
    enc.copy_buffer_to_buffer(&out, 0, &read, 0, size);
    queue.submit(Some(enc.finish()));
    read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data: Vec<f32> = bytemuck::cast_slice(&read.slice(..).get_mapped_range().unwrap()).to_vec();
    for (k, (e, i, m)) in cases.iter().enumerate() {
        let at = k * 40000;
        let gpu_tris = data[at] as usize;
        let reference = TriPattern::new(*e, *i, *m, 64.0)
            .map(|p| p.triangles())
            .unwrap_or_default();
        assert_eq!(gpu_tris, reference.len(), "case {k}: count");
        for (t, tri) in reference.iter().enumerate() {
            for (c, p) in tri.iter().enumerate() {
                for (a, &x) in p.iter().enumerate() {
                    let g = data[at + 1 + t * 9 + c * 3 + a];
                    assert!(
                        (g - x).abs() <= 1.0 / 65536.0,
                        "case {k} triangle {t} corner {c}: GPU {g} reference {x}"
                    );
                }
            }
        }
    }
}

fn slot(name: &str, texture_binding: u32) -> pack::TextureSlot {
    pack::TextureSlot {
        name: name.into(),
        dim: TextureDimension::D2,
        shadow: false,
        texture_binding,
        sampler_binding: texture_binding + 1,
        kind: 'f',
        layers: Vec::new(),
    }
}

#[test]
fn program_layout_declared_bindings() {
    let refl = pack::Reflection {
        blocks: vec![pack::Block {
            name: "cb0".into(),
            binding: 1,
            size: 16,
            members: vec![],
            vertex: true,
            fragment: false,
        }],
        textures: vec![slot("_MainTex", 2), slot("_Mask", 4)],
        ..Default::default()
    };
    let vertex = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n@group(0) @binding(1) var<uniform> cb0: Cb0;";
    let fragment = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n@group(0) @binding(2) var t0: texture_2d<f32>;\n@group(0) @binding(4) var t1: texture_2d<f32>;\n@group(0) @binding(3) var s0: sampler;";
    let e = program_entries(&refl, vertex, fragment);
    let vis = |b: u32| e.iter().find(|x| x.binding == b).map(|x| x.visibility);
    assert_eq!(vis(0), Some(wgpu::ShaderStages::VERTEX_FRAGMENT));
    assert_eq!(vis(1), Some(wgpu::ShaderStages::VERTEX));
    assert_eq!(vis(2), Some(wgpu::ShaderStages::FRAGMENT));
    assert_eq!(vis(3), Some(wgpu::ShaderStages::FRAGMENT));
    assert_eq!(vis(4), Some(wgpu::ShaderStages::FRAGMENT));
    assert_eq!(vis(5), None);
    assert_eq!(program_entries_full(&refl).len(), 6);
    assert_eq!(
        program_fits(&refl, &e, vertex, fragment, &wgpu::Limits::default()),
        Ok(())
    );
}

#[test]
fn program_over_the_limits_is_refused() {
    let refl = pack::Reflection {
        textures: (0..17)
            .map(|k| slot(&format!("_T{k}"), 2 + 2 * k))
            .collect(),
        ..Default::default()
    };
    let mut fragment =
        String::from("@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n");
    for k in 0..17 {
        fragment += &format!("@group(0) @binding({}) var t{k}: texture_2d<f32>;\n@group(0) @binding({}) var s{k}: sampler;\n", 2 + 2 * k, 3 + 2 * k);
    }
    let vertex = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;";
    let e = program_entries(&refl, vertex, &fragment);
    let defaults = wgpu::Limits::default();
    assert_eq!(
        program_fits(&refl, &e, vertex, &fragment, &defaults),
        Err("17 sampled textures in the fragment stage, limit 16".to_string())
    );
    let more = wgpu::Limits {
        max_sampled_textures_per_shader_stage: 48,
        max_samplers_per_shader_stage: 48,
        ..defaults.clone()
    };
    assert_eq!(program_fits(&refl, &e, vertex, &fragment, &more), Ok(()));
    let none = pack::Reflection::default();
    let fields: Vec<String> = (0..17)
        .map(|k| format!("@location({k}) l{k}: vec4<f32>"))
        .collect();
    let vs = format!("struct VOut {{\n    @builtin(position) pos: vec4<f32>,\n    {},\n}}\n@vertex\nfn main(@location(0) a0: vec4<f32>) -> VOut {{\n    var o: VOut;\n    return o;\n}}\n", fields.join(",\n    "));
    let fs = "@fragment\nfn main(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {\n    return fc;\n}\n";
    assert_eq!(program_varyings(&vs, fs), Some(17));
    assert_eq!(
        program_fits(&none, &[], &vs, fs, &defaults),
        Err("17 inter-stage variables, limit 16".to_string())
    );
}

#[test]
fn program_varyings_match_naga() {
    let vs = "struct VOut {\n    @builtin(position) pos: vec4<f32>,\n    @location(0) l0: vec4<f32>,\n    @location(3) @interpolate(linear, sample) l3: vec4<f32>,\n    @location(5) @interpolate(flat) l5: vec4<u32>,\n}\n@vertex\nfn main(@location(0) a0: vec4<f32>, @location(1) a1: vec3<f32>) -> VOut {\n    var o: VOut;\n    o.pos = a0;\n    return o;\n}\n";
    let fs_struct = "struct PIn {\n    @location(0) l0: vec4<f32>,\n    @location(3) @interpolate(linear, sample) l3: vec4<f32>,\n    @builtin(position) fc: vec4<f32>,\n    @builtin(front_facing) ff: bool,\n}\n@fragment\nfn main(i: PIn) -> @location(0) vec4<f32> {\n    return i.l0;\n}\n";
    let fs_params = "@fragment\nfn main(@location(1) uv: vec2<f32>, @location(4) @interpolate(flat) n: u32, @builtin(position) fc: vec4<f32>, @builtin(sample_index) si: u32) -> @location(0) vec4<f32> {\n    return vec4(uv, fc.xy);\n}\n";
    for fs in [fs_struct, fs_params] {
        let naga_count = crate::limits::inter_stage(vs)
            .into_iter()
            .chain(crate::limits::inter_stage(fs))
            .map(|(_, _, l, b)| l + b)
            .max();
        assert_eq!(program_varyings(vs, fs), naga_count, "{fs}");
    }
    assert_eq!(program_varyings(vs, fs_struct), Some(6));
    assert_eq!(program_varyings(vs, fs_params), Some(6));
}

#[test]
fn geometry_prepass_layouts() {
    let g = pack::GeometryProgram {
        vertices_per_triangle: 30,
        vertex_binding: 90,
        index_binding: 91,
        out_binding: 92,
        draw_binding: 93,
        primitive_vertices: 3,
        record_words: 1 + 12 + 12 * 44,
        tess: None,
        inline: false,
    };
    let refl = pack::Reflection {
        blocks: vec![pack::Block {
            name: "cb0".into(),
            binding: 3,
            size: 16,
            members: vec![],
            vertex: true,
            fragment: true,
        }],
        textures: vec![slot("_Noise", 16)],
        geometry: Some(g),
        ..Default::default()
    };
    let vertex = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n@group(0) @binding(93) var<storage, read> gout: array<u32>;";
    let fragment = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n@group(0) @binding(3) var<uniform> ub3: Ub3;\n@group(0) @binding(16) var tb16: texture_2d<f32>;\n@group(0) @binding(17) var sb17: sampler;";
    let compute = "@group(0) @binding(3) var<uniform> ub3: Ub3;\n@group(0) @binding(16) var tb16: texture_2d<f32>;\n@group(0) @binding(17) var sb17: sampler;\n@group(0) @binding(90) var<storage, read> gvb: array<f32>;\n@group(0) @binding(91) var<storage, read> gib: array<u32>;\n@group(0) @binding(92) var<storage, read_write> gout: array<u32>;";
    let draw = program_entries(&refl, vertex, fragment);
    let vis = |e: &[wgpu::BindGroupLayoutEntry], b: u32| {
        e.iter().find(|x| x.binding == b).map(|x| x.visibility)
    };
    assert_eq!(vis(&draw, 93), Some(wgpu::ShaderStages::VERTEX));
    assert_eq!(
        (vis(&draw, 90), vis(&draw, 91), vis(&draw, 92)),
        (None, None, None)
    );
    assert_eq!(vis(&draw, 3), Some(wgpu::ShaderStages::FRAGMENT));
    let pre = compute_entries(&refl, compute);
    assert!(pre
        .iter()
        .all(|e| e.visibility == wgpu::ShaderStages::COMPUTE));
    let mut bindings: Vec<u32> = pre.iter().map(|e| e.binding).collect();
    bindings.sort_unstable();
    assert_eq!(bindings, vec![3, 16, 17, 90, 91, 92]);
    assert!(pre.iter().any(|e| e.binding == 92
        && matches!(
            e.ty,
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: false },
                ..
            }
        )));
    let limits = wgpu::Limits::default();
    assert_eq!(crate::limits::exceeded(&[&draw], &limits), None);
    assert_eq!(crate::limits::exceeded(&[&pre], &limits), None);
    // the diagnostic full layout leaves the writable records out (no writable storage in the vertex
    // stage)
    assert!(program_entries_full(&refl).iter().all(|e| e.binding != 92));
}

#[test]
fn inline_geometry_layout() {
    let g = pack::GeometryProgram {
        vertices_per_triangle: 6,
        vertex_binding: 90,
        index_binding: 91,
        out_binding: 92,
        draw_binding: 93,
        primitive_vertices: 1,
        record_words: 1 + 4 + 4 * 8,
        tess: None,
        inline: true,
    };
    let refl = pack::Reflection {
        blocks: vec![pack::Block {
            name: "cb0".into(),
            binding: 3,
            size: 16,
            members: vec![],
            vertex: true,
            fragment: true,
        }],
        textures: vec![slot("_MainTex", 16)],
        geometry: Some(g),
        ..Default::default()
    };
    let vertex = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n@group(0) @binding(3) var<uniform> ub3: Ub3;\n@group(0) @binding(16) var tb16: texture_2d<f32>;\n@group(0) @binding(17) var sb17: sampler;\n@group(0) @binding(90) var<storage, read> gvb: array<f32>;\n@group(0) @binding(91) var<storage, read> gib: array<u32>;\n@group(0) @binding(93) var<storage, read> gout: array<u32>;";
    let fragment = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n@group(0) @binding(3) var<uniform> ub3: Ub3;";
    let draw = program_entries(&refl, vertex, fragment);
    let vis = |b: u32| draw.iter().find(|x| x.binding == b).map(|x| x.visibility);
    assert_eq!(
        (vis(90), vis(91), vis(93), vis(92)),
        (
            Some(wgpu::ShaderStages::VERTEX),
            Some(wgpu::ShaderStages::VERTEX),
            Some(wgpu::ShaderStages::VERTEX),
            None
        )
    );
    assert_eq!(
        (vis(16), vis(17), vis(3)),
        (
            Some(wgpu::ShaderStages::VERTEX),
            Some(wgpu::ShaderStages::VERTEX),
            Some(wgpu::ShaderStages::VERTEX_FRAGMENT)
        )
    );
    assert!(draw.iter().all(|e| !matches!(
        e.ty,
        wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: false },
            ..
        }
    )));
    assert_eq!(
        crate::limits::exceeded(&[&draw], &wgpu::Limits::default()),
        None
    );
    assert!(compute_entries(&refl, "").is_empty());
}

#[test]
fn depth_texture_samplers() {
    let slot = |name: &str, t: u32| pack::TextureSlot {
        name: name.into(),
        dim: TextureDimension::D2,
        shadow: false,
        texture_binding: t,
        sampler_binding: t + 1,
        kind: 'f',
        layers: Vec::new(),
    };
    let refl = pack::Reflection {
        textures: vec![slot("_MainTex", 16), slot("_CameraDepthTexture", 18)],
        sampled: vec![(16, 17), (18, 21), (18, 19)],
        ..Default::default()
    };
    assert_eq!(depth_samplers(&refl), vec![19, 21]);
    let refl = pack::Reflection {
        textures: vec![slot("_MainTex", 16)],
        sampled: vec![(16, 17)],
        ..Default::default()
    };
    assert!(depth_samplers(&refl).is_empty());
    assert!(
        is_depth_texture("_LastCameraDepthTexture")
            && !is_depth_texture("_CameraDepthNormalsTexture")
    );
}
