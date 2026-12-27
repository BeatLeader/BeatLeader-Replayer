use super::*;

mod capture;
mod run;

pub(super) struct BlitDraw {
    pub(super) material: usize,
    pub(super) pass: usize,
    pub(super) program: usize,
    pub(super) state: RenderStateDesc,
    pub(super) plans: Vec<usize>,
}

impl BlitDraw {
    pub(super) fn key(&self, format: wgpu::TextureFormat) -> PipeKey {
        PipeKey {
            program: self.program,
            state: state_key(&self.state),
            target: TargetKind::Blit(format),
            samples: 1,
        }
    }
}

/// Vivify's MaterialData: a material's draws, or a plain copy (CommandBuffer.Blit(src, dst)).
#[derive(Clone, Debug)]
pub(super) struct BlitStep {
    pub(super) draws: Vec<usize>,
    pub(super) copy: bool,
    pub(super) source: String,
    pub(super) targets: Vec<String>,
}

pub(super) struct Chain {
    pub(super) size: [u32; 2],
    pub(super) _tex: [wgpu::Texture; 2],
    pub(super) view: [wgpu::TextureView; 2],
}

#[derive(Default)]
pub(super) struct BlitPool {
    pub(super) buffers: Vec<wgpu::Buffer>,
    pub(super) cursor: usize,
}

impl BlitPool {
    pub(super) fn take(&mut self, device: &wgpu::Device, size: u64) -> usize {
        let slot = match (self.cursor..self.buffers.len()).find(|&i| self.buffers[i].size() == size)
        {
            Some(i) => {
                self.buffers.swap(i, self.cursor);
                self.cursor
            }
            None => {
                self.buffers
                    .push(device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("vivify blit block"),
                        size,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }));
                let last = self.buffers.len() - 1;
                self.buffers.swap(last, self.cursor);
                self.cursor
            }
        };
        self.cursor += 1;
        slot
    }
}

pub(super) const FLIP_WGSL: &str = "
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
struct V { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var o: V;
    o.p = vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
    // a vertical flip: output row r reads source row (h - 1 - r)
    o.uv = vec2<f32>(x, y);
    return o;
}
// a plain copy between two GL-oriented textures: output row r reads source row r
@vertex fn vs_copy(@builtin(vertex_index) i: u32) -> V {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var o: V;
    o.p = vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, 1.0 - y);
    return o;
}
@fragment fn fs(v: V) -> @location(0) vec4<f32> { return textureSampleLevel(src, smp, v.uv, 0.0); }
// into the frame's target: the chain's alpha (the game's bloom mask through the MainEffect) is not shown
@fragment fn fs_opaque(v: V) -> @location(0) vec4<f32> { return vec4<f32>(textureSampleLevel(src, smp, v.uv, 0.0).rgb, 1.0); }
";

impl VivifyRenderer {
    pub(super) fn build_blits(&mut self, device: &wgpu::Device) {
        let mut done: HashMap<usize, Vec<usize>> = HashMap::new();
        for b in self.show.blits.clone() {
            let Some(asset) = &b.asset else { continue };
            let Some(&mat) = self.pack.tables.material_names.get(asset) else {
                continue;
            };
            if done.contains_key(&mat) {
                continue;
            }
            let mut list = Vec::new();
            for (pi, pass) in self.pack.tables.materials[mat]
                .passes
                .clone()
                .into_iter()
                .enumerate()
            {
                if self.programs.get(pass.program).is_none_or(|p| p.is_none()) {
                    continue;
                }
                self.make_inline_samplers(device, pass.program);
                let n = self.pack.tables.programs[pass.program]
                    .reflection
                    .blocks
                    .len();
                let plans = (0..n)
                    .map(|k| self.block_plan(pass.program, k, Some(mat)))
                    .collect();
                self.blit_draws.push(BlitDraw {
                    material: mat,
                    pass: pi,
                    program: pass.program,
                    state: pass.state.clone(),
                    plans,
                });
                list.push(self.blit_draws.len() - 1);
            }
            done.insert(mat, list);
        }
        self.blit_of_material = done;
    }

    pub fn has_after_effects(&self) -> bool {
        !self.steps[1].is_empty()
    }

    pub fn has_before_effects(&self) -> bool {
        !self.steps[0].is_empty()
    }

    pub(super) fn screen_pass(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        src: &wgpu::TextureView,
        dst: &wgpu::TextureView,
    ) {
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vivify chain"),
            layout: &self.flip_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(src),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.clamp_sampler),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vivify chain"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: dst,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }

    pub(super) fn chain_pipelines(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        if self.chain_pipes.contains_key(&format) {
            return;
        }
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vivify chain"),
            source: wgpu::ShaderSource::Wgsl(FLIP_WGSL.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vivify chain"),
            bind_group_layouts: &[Some(&self.flip_bgl)],
            ..Default::default()
        });
        let mk = |vs: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("vivify chain"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipes = (mk("vs"), mk("vs_copy"));
        self.chain_pipes.insert(format, pipes);
    }

    pub(super) fn plan_blit_steps(&mut self, time: f32, dt: f32) {
        for (k, order) in [BlitOrder::BeforeMainEffect, BlitOrder::AfterMainEffect]
            .into_iter()
            .enumerate()
        {
            let mut steps = Vec::new();
            for b in self.show.active_blits(time, dt, order) {
                if self.debug_hide.blits && b.destinations.iter().all(|x| x == "_Main") {
                    continue;
                }
                let mut draws = Vec::new();
                match &b.asset {
                    Some(asset) => {
                        // a material the bundle lacks: the mod returns before adding the effect
                        let Some(&mat) = self.pack.tables.material_names.get(asset) else {
                            continue;
                        };
                        if self
                            .hide_materials
                            .iter()
                            .any(|m| *m == self.pack.tables.materials[mat].name)
                        {
                            continue;
                        }
                        for &bd in self
                            .blit_of_material
                            .get(&mat)
                            .map(|v| v.as_slice())
                            .unwrap_or(&[])
                        {
                            let shown = self.only_shader.as_ref().is_none_or(|s| {
                                self.pack.tables.programs[self.blit_draws[bd].program].shader == *s
                            });
                            if b.pass
                                .is_none_or(|p| p >= 0 && p as usize == self.blit_draws[bd].pass)
                                && shown
                            {
                                draws.push(bd);
                            }
                        }
                        if draws.is_empty() {
                            continue;
                        }
                    }
                    None => {}
                }
                steps.push(BlitStep {
                    draws,
                    copy: b.asset.is_none(),
                    source: b.source.clone(),
                    targets: b.destinations.clone(),
                });
            }
            self.steps[k] = steps;
        }
    }

    pub(super) fn resolve_blit_pipelines(&mut self, device: &wgpu::Device, time: f32) {
        let mut keys = Vec::new();
        for steps in &self.steps {
            for s in steps {
                let formats: Vec<wgpu::TextureFormat> = s
                    .targets
                    .iter()
                    .map(|t| self.named_format(t))
                    .chain(std::iter::once(self.out_format))
                    .collect();
                for &bd in &s.draws {
                    for &f in &formats {
                        keys.push(self.blit_draws[bd].key(f));
                    }
                }
            }
        }
        for k in keys {
            if !self.pipelines.contains_key(&k) {
                self.note_late(&k, time);
            }
            self.pipeline_for(device, &k);
        }
    }
}
