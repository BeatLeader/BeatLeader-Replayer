use super::*;

impl ExtRenderer {
    pub(super) fn collect_pipelines(&mut self, device: &wgpu::Device) {
        for (key, result) in self.compiler.poll(device) {
            self.building.remove(&key);
            match (key, result) {
                (Key::Render(id), Ok(Built::Render(p))) => {
                    self.pipelines.insert(id, p);
                }
                (Key::Compute(id), Ok(Built::Compute(p))) => {
                    self.computes.insert(id, p);
                }
                (_, Ok(_)) => {}
                (_, Err(e)) => self.error(e),
            }
        }
        if let Some((n, ms)) = self.compiler.wave_done() {
            log::info!("extension {}: {n} pipelines built in {ms:.0} ms", self.name);
            self.last_build = Some((n, ms));
        }
    }

    pub(super) fn build_render(&mut self, device: &wgpu::Device, id: u32) -> Result<(), String> {
        let command = self
            .pipeline_commands
            .get(&id)
            .cloned()
            .ok_or_else(|| format!("pipeline {id}: no command"))?;
        let desc = match ext::decode_commands(&command) {
            Ok(mut c) if c.len() == 1 => match c.pop() {
                Some(Command::RenderPipeline(d)) => d,
                _ => return Err(format!("pipeline {id}: not a pipeline")),
            },
            _ => return Err(format!("pipeline {id}: its command")),
        };
        let module = self
            .shaders
            .get(&desc.shader)
            .ok_or_else(|| format!("pipeline {id}: no shader {}", desc.shader))?
            .clone();
        let mut layouts = Vec::new();
        match desc.target {
            Target::Scene => layouts.push(self.frame_layout.clone()),
            Target::Screen => layouts.push(self.screen_layout.clone()),
            Target::Offscreen(_) => {}
        }
        for l in &desc.layouts {
            layouts.push(
                self.layouts
                    .get(l)
                    .cloned()
                    .ok_or_else(|| format!("pipeline {id}: no layout {l}"))?,
            );
        }
        let samples = if desc.target == Target::Scene {
            self.samples
        } else {
            1
        };
        let label = format!("ext{} pipeline {id}", self.tag);
        let mut labels = vec![format!("{label} x{samples}")];
        if desc.target == Target::Scene {
            labels.push(format!("{label} mirror x{samples}"));
        }
        let inputs = RenderInputs {
            command,
            module,
            layouts,
            color_format: self.color_format,
            depth_format: self.depth_format,
            samples: self.samples,
            label,
        };
        let make: compile::Make =
            Box::new(move |device| make_pipeline(device, &inputs).map(Built::Render));
        self.building.remove(&Key::Render(id));
        match self
            .compiler
            .build(device, Key::Render(id), labels, make, self.sync_pipelines)
        {
            Some(built) => {
                if let Built::Render(p) = built? {
                    self.pipelines.insert(id, p);
                }
            }
            None => {
                self.pipelines.remove(&id);
                self.building_since(Key::Render(id), Kind::RenderPipeline, id);
            }
        }
        Ok(())
    }

    pub(super) fn building_since(&mut self, key: Key, kind: Kind, id: u32) {
        let seq = self.seqs.get(&(kind, id)).copied().unwrap_or(self.next_seq);
        self.building.insert(key, (seq, self.calls));
    }

    pub fn set_samples(&mut self, device: &wgpu::Device, samples: u32) {
        if samples == self.samples {
            return;
        }
        self.samples = samples;
        let scene = |bytes: &Vec<u8>| {
            matches!(
                ext::decode_commands(bytes).ok().and_then(|mut c| c.pop()),
                Some(Command::RenderPipeline(d)) if d.target == Target::Scene
            )
        };
        let mut ids: Vec<u32> = self
            .pipeline_commands
            .iter()
            .filter(|(_, b)| scene(b))
            .map(|(&id, _)| id)
            .collect();
        ids.sort_unstable();
        for id in ids {
            self.made(Kind::RenderPipeline, id);
            if let Err(e) = self.build_render(device, id) {
                self.error(e);
            }
        }
    }
}

pub(super) struct RenderInputs {
    pub(super) command: Vec<u8>,
    pub(super) module: wgpu::ShaderModule,
    pub(super) layouts: Vec<wgpu::BindGroupLayout>,
    pub(super) color_format: wgpu::TextureFormat,
    pub(super) depth_format: wgpu::TextureFormat,
    pub(super) samples: u32,
    pub(super) label: String,
}

pub(super) fn make_pipeline(
    device: &wgpu::Device,
    inputs: &RenderInputs,
) -> Result<Pipeline, String> {
    let RenderInputs {
        command,
        module,
        color_format,
        depth_format,
        label,
        ..
    } = inputs;
    let desc = match ext::decode_commands(command).ok().and_then(|mut c| c.pop()) {
        Some(Command::RenderPipeline(d)) => d,
        _ => return Err(format!("{label}: its command")),
    };
    let id = desc.id;
    let layouts: Vec<Option<&wgpu::BindGroupLayout>> = inputs.layouts.iter().map(Some).collect();
    let attributes: Vec<Vec<wgpu::VertexAttribute>> = desc
        .buffers
        .iter()
        .map(|b| {
            b.attributes
                .iter()
                .map(|a| wgpu::VertexAttribute {
                    format: vertex_format(a.format),
                    offset: a.offset,
                    shader_location: a.location,
                })
                .collect()
        })
        .collect();
    let buffers: Vec<Option<wgpu::VertexBufferLayout>> = desc
        .buffers
        .iter()
        .zip(&attributes)
        .map(|(b, a)| {
            Some(wgpu::VertexBufferLayout {
                array_stride: b.stride,
                step_mode: if b.instance {
                    wgpu::VertexStepMode::Instance
                } else {
                    wgpu::VertexStepMode::Vertex
                },
                attributes: a,
            })
        })
        .collect();
    let (format, samples, depth_stencil) = match desc.target {
        Target::Scene => (
            *color_format,
            inputs.samples,
            Some(wgpu::DepthStencilState {
                format: *depth_format,
                depth_write_enabled: Some(desc.depth.is_some_and(|d| d.write)),
                depth_compare: Some(
                    desc.depth
                        .map_or(wgpu::CompareFunction::Always, |d| compare(d.compare)),
                ),
                stencil: wgpu::StencilState::default(),
                bias: Default::default(),
            }),
        ),
        Target::Offscreen(f) => (texture_format(f), 1, None),
        Target::Screen => (*color_format, 1, None),
    };
    let targets = [Some(wgpu::ColorTargetState {
        format,
        blend: desc.blend.map(blend_state),
        write_mask: wgpu::ColorWrites::from_bits_truncate(desc.write_mask as u32),
    })];
    let cull_mode = match desc.cull {
        ext::Cull::None => None,
        ext::Cull::Front => Some(wgpu::Face::Front),
        ext::Cull::Back => Some(wgpu::Face::Back),
    };
    let (p, e) = crate::vivify::scoped(device, || {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &layouts,
            ..Default::default()
        });
        // the labels build_render polls the page's compiles by
        let make = |front_face: wgpu::FrontFace, mirror: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(&format!(
                    "{label}{} x{samples}",
                    if mirror { " mirror" } else { "" }
                )),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(desc.vertex_entry),
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: topology(desc.topology),
                    front_face,
                    cull_mode,
                    ..Default::default()
                },
                depth_stencil: depth_stencil.clone(),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                fragment: desc.fragment_entry.map(|entry| wgpu::FragmentState {
                    module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let (front, flipped) = if desc.front_ccw {
            (wgpu::FrontFace::Ccw, wgpu::FrontFace::Cw)
        } else {
            (wgpu::FrontFace::Cw, wgpu::FrontFace::Ccw)
        };
        let main = make(front, false);
        let mirror = (desc.target == Target::Scene).then(|| make(flipped, true));
        Pipeline {
            main,
            mirror,
            screen: desc.target == Target::Screen,
            groups: desc.layouts.len(),
        }
    });
    checked(e, || format!("pipeline {id}"))?;
    Ok(p)
}
