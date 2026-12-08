use super::*;

impl VivifyRenderer {
    /// VERTEXLIGHT_ON variants the lights rule out get no draw.
    pub(in crate::vivify) fn pass_programs(
        &self,
        material: usize,
        pass: &pack::PassEntry,
        vertex_lights: (bool, bool),
    ) -> Vec<(usize, Option<(u32, Vec<u32>)>)> {
        if pass.variants.is_empty() {
            return vec![(pass.program, None)];
        }
        let switches = &self.pack.tables.materials[material].switches;
        let bit = |k: &String| {
            switches
                .iter()
                .position(|s| s == k)
                .map_or(0, |i| 1u32 << i)
        };
        let keys: u32 = pass
            .variants
            .iter()
            .flat_map(|v| v.on.iter())
            .fold(0, |m, k| m | bit(k));
        let mut out: Vec<(usize, Option<(u32, Vec<u32>)>)> = Vec::new();
        let (can, always) = vertex_lights;
        for v in pass.variants.iter().filter(|v| {
            if v.on.iter().any(|k| k == "VERTEXLIGHT_ON") {
                can
            } else {
                !always
            }
        }) {
            let on = v.on.iter().fold(0, |m, k| m | bit(k));
            match out.iter_mut().find(|(p, _)| *p == v.program) {
                Some((_, Some((_, masks)))) => masks.push(on),
                _ => out.push((v.program, Some((keys, vec![on])))),
            }
        }
        out
    }

    /// An invalid layout would invalidate the browser's frame: nothing past the limits reaches the
    /// device.
    pub(in crate::vivify) fn make_program(
        &self,
        device: &wgpu::Device,
        index: usize,
    ) -> (Option<GpuProgram>, Option<String>) {
        let p = &self.pack.tables.programs[index];
        let (vertex, fragment) = self.pack.wgsl(p);
        let entries =
            if PROGRAM_LAYOUT_AB.load(std::sync::atomic::Ordering::Relaxed) & AB_FULL_LAYOUT != 0 {
                program_entries_full(&p.reflection)
            } else {
                program_entries(&p.reflection, vertex, fragment)
            };
        let mut limits = device.limits();
        let cap = PROGRAM_TEXTURE_LIMIT.load(std::sync::atomic::Ordering::Relaxed);
        if cap > 0 {
            limits.max_sampled_textures_per_shader_stage =
                limits.max_sampled_textures_per_shader_stage.min(cap);
        }
        if let Err(why) = program_fits(&p.reflection, &entries, vertex, fragment, &limits) {
            return (
                None,
                Some(format!(
                    "{}: {why}, more than this device allows: not drawn (its draws are skipped)",
                    p.shader
                )),
            );
        }
        let compute = self.pack.compute_wgsl(p);
        let geo_entries = p
            .reflection
            .geometry
            .is_some_and(|g| !g.inline)
            .then(|| compute_entries(&p.reflection, compute));
        if let Some(why) = geo_entries
            .as_ref()
            .and_then(|e| crate::limits::exceeded(&[e], &limits))
        {
            return (None, Some(format!("{}: geometry pre-pass {why}, more than this device allows: not drawn (its draws are skipped)", p.shader)));
        }
        let ((vs, fs, cs), module_error) = scoped(device, || {
            (
                device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(&p.shader),
                    source: wgpu::ShaderSource::Wgsl(vertex.into()),
                }),
                device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(&p.shader),
                    source: wgpu::ShaderSource::Wgsl(fragment.into()),
                }),
                geo_entries.is_some().then(|| {
                    device.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some(&p.shader),
                        source: wgpu::ShaderSource::Wgsl(compute.into()),
                    })
                }),
            )
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vivify program"),
            entries: &entries,
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vivify program"),
            bind_group_layouts: &[Some(&bgl)],
            ..Default::default()
        });
        let module_error = module_error.map(|e| {
            format!(
                "{}: shader module rejected by the device: {}",
                p.shader,
                one_line(&e)
            )
        });
        let mut bindings: Vec<u32> = entries.iter().map(|e| e.binding).collect();
        bindings.sort_unstable();
        let geo = cs.zip(geo_entries).map(|(cs, e)| {
            let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("vivify geometry"),
                entries: &e,
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("vivify geometry"),
                bind_group_layouts: &[Some(&bgl)],
                ..Default::default()
            });
            let mut bindings: Vec<u32> = e.iter().map(|x| x.binding).collect();
            bindings.sort_unstable();
            GeometryPrepass {
                cs,
                bind_group_layout: bgl,
                layout,
                bindings,
            }
        });
        (
            Some(GpuProgram {
                vertex: vs,
                fragment: fs,
                bind_group_layout: bgl,
                layout,
                bindings,
                geometry: geo,
            }),
            module_error,
        )
    }
}
