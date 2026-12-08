use super::*;

impl Renderer {
    pub(super) fn pipeline(
        &mut self,
        device: &wgpu::Device,
        key: &PipelineKey,
    ) -> Result<wgpu::RenderPipeline, String> {
        if let Some(p) = self.pipeline_cache.get(key) {
            return Ok(p.clone());
        }
        let shared_key = format!(
            "{:016x}:{}:{:?}:{:?}",
            crate::shared_assets::hash(key),
            self.samples,
            self.bloom_format,
            self.depth_format
        );
        if let Some(p) = crate::shared_assets::pipeline(device, &shared_key) {
            self.pipeline_cache.insert(key.clone(), p.clone());
            return Ok(p);
        }
        // a primed key: the call below returns its asynchronously compiled pipeline
        self.primed.remove(key);
        let pipeline = self.create_pipeline(device, key)?;
        crate::shared_assets::store_pipeline(device, shared_key, pipeline.clone());
        self.pipeline_cache.insert(key.clone(), pipeline.clone());
        Ok(pipeline)
    }

    /// In the browser they are stand-ins until every started compile resolved, then created again.
    pub(super) fn finish_startup(&mut self, device: &wgpu::Device) -> bool {
        if !self.startup_pending {
            return true;
        }
        if let Some(a) = &self.async_pipelines {
            if a.pending() > 0 {
                return false;
            }
            let failures = a.take_failures();
            if !failures.is_empty() {
                log::warn!(
                    "asynchronous pipeline compiles failed (created synchronously): {failures}"
                );
            }
        }
        self.post.recreate(device);
        self.objects.recreate_pipelines(device);
        self.stencil_ref_pipeline = stencil_ref_pipeline(device, self.depth_format, self.samples);
        self.startup_pending = false;
        true
    }

    /// 1 or 4 (the reflection takes the same); a change creates every main-pass and reflection
    /// pipeline again.
    pub fn set_samples(&mut self, device: &wgpu::Device, samples: u32) {
        let samples = if samples >= 4 { 4 } else { 1 };
        if samples == self.samples {
            return;
        }
        self.samples = samples;
        // the pre-pass and soft-depth pipelines are single-sampled
        self.pipeline_cache
            .retain(|k, _| !matches!(k.pass, PassKind::Main | PassKind::Mirror));
        self.primed
            .retain(|k| !matches!(k.pass, PassKind::Main | PassKind::Mirror));
        self.warmed
            .retain(|k| !matches!(k.pass, PassKind::Main | PassKind::Mirror));
        self.sky_pipelines = None;
        self.sky_warmed = false;
        self.objects.set_samples(device, samples);
        self.objects_warmed = false;
        if let Some(x) = &mut self.ext {
            x.set_samples(device, samples);
        }
        self.stencil_ref_pipeline = stencil_ref_pipeline(device, self.depth_format, samples);
        self.mirror_targets =
            MirrorTargets::new(device, self.mirror_targets.size, samples, self.depth_format);
        self.targets = None;
        if self.env_ready {
            self.env_pipelines.clear();
            if let Err(e) = self
                .build_pipelines(device)
                .and_then(|()| self.ensure_sky_pipelines(device))
            {
                log::error!("pipelines: {e}");
            }
            self.rebuild_frame_groups(device);
            self.warm_pending = true;
        }
    }

    pub fn samples(&self) -> u32 {
        self.samples
    }

    pub fn async_pipelines(&self) -> Option<&crate::async_pipelines::AsyncPipelines> {
        self.async_pipelines.as_ref()
    }

    /// MainEffectContainer.PostProcessEnabled: the composite and the objects at once, the
    /// environment at the next `bind_light_show`.
    pub fn set_post_process(&mut self, on: bool) {
        self.post_process = on;
        self.objects.post_process_enabled = on;
    }

    /// The priming calls' handles are dropped stand-ins; later `pipeline` calls take the compiled
    /// pipelines.
    pub(super) fn prime_pipelines(
        &mut self,
        device: &wgpu::Device,
        keys: &[PipelineKey],
    ) -> Result<(), String> {
        let Some(a) = self.async_pipelines.take() else {
            return Ok(());
        };
        let mut result = Ok(());
        for key in keys {
            if self.pipeline_cache.contains_key(key) || self.primed.contains(key) {
                continue;
            }
            a.prime(true);
            let made = self.create_pipeline(device, key);
            a.prime(false);
            match made {
                Ok(_stand_in) => {
                    self.primed.insert(key.clone());
                }
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        self.async_pipelines = Some(a);
        result
    }

    /// The label carries the key's id, the same in every call for that key.
    pub(super) fn create_pipeline(
        &mut self,
        device: &wgpu::Device,
        key: &PipelineKey,
    ) -> Result<wgpu::RenderPipeline, String> {
        let id = self.prepare_pipeline(device, key)?;
        Ok(self.pipeline_context().build(device, key, id))
    }

    pub(super) fn prepare_pipeline(
        &mut self,
        device: &wgpu::Device,
        key: &PipelineKey,
    ) -> Result<u32, String> {
        let next = self.pipeline_ids.len() as u32;
        let id = *self.pipeline_ids.entry(key.clone()).or_insert(next);
        let (_, mod_key, defines) = pipeline_blend(key);
        if !self.modules.contains_key(&mod_key) {
            let src = key
                .family
                .wgsl(&defines)
                .map_err(|e| format!("{:?} {:?}: {e}", key.family, defines))?;
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(&format!("{:?}", key.family)),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            });
            self.modules.insert(mod_key, module);
        }
        Ok(id)
    }

    pub(super) fn pipeline_context(&self) -> PipelineContext<'_> {
        PipelineContext {
            modules: &self.modules,
            layouts: &self.pipeline_layouts,
            samples: self.samples,
            bloom_format: self.bloom_format,
            depth_format: self.depth_format,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn create_pipelines_parallel(
        &mut self,
        device: &wgpu::Device,
        keys: &[PipelineKey],
    ) -> Result<usize, String> {
        let mut todo: Vec<(PipelineKey, u32)> = Vec::new();
        for key in keys {
            if self.pipeline_cache.contains_key(key) || todo.iter().any(|(k, _)| k == key) {
                continue;
            }
            let id = self.prepare_pipeline(device, key)?;
            todo.push((key.clone(), id));
        }
        let ctx = self.pipeline_context();
        let made = crate::post::par_map(&todo, |(key, id)| ctx.build(device, key, *id));
        let n = made.len();
        for ((key, _), p) in todo.into_iter().zip(made) {
            self.pipeline_cache.insert(key, p);
        }
        Ok(n)
    }
}

/// The 8-bit targets fold destination-independent blends (material::gpu_blend); the float pre-pass
/// keeps its blends (the blend unit's round-toward-zero stores).
pub(super) fn pipeline_blend(
    key: &PipelineKey,
) -> (
    Option<wgpu::BlendState>,
    (Family, Vec<String>),
    BTreeSet<String>,
) {
    let (blend, fold) = match key.pass {
        PassKind::Main | PassKind::Mirror => crate::material::gpu_blend(key.family, &key.state),
        PassKind::Prepass | PassKind::SoftDepth => (key.state.blend, None),
    };
    let mut defines = key.defines.clone();
    defines.extend(fold.map(str::to_string));
    let mod_key = (key.family, defines.iter().cloned().collect::<Vec<_>>());
    (blend, mod_key, defines)
}

pub(super) struct PipelineContext<'a> {
    pub(super) modules: &'a HashMap<(Family, Vec<String>), wgpu::ShaderModule>,
    pub(super) layouts: &'a [wgpu::PipelineLayout],
    pub(super) samples: u32,
    pub(super) bloom_format: wgpu::TextureFormat,
    pub(super) depth_format: wgpu::TextureFormat,
}

impl PipelineContext<'_> {
    pub(super) fn build(
        &self,
        device: &wgpu::Device,
        key: &PipelineKey,
        _id: u32,
    ) -> wgpu::RenderPipeline {
        let (blend, mod_key, _) = pipeline_blend(key);
        let module = &self.modules[&mod_key];
        let s = key.state;
        let stencil = match s.stencil {
            Some(st) => {
                let face = wgpu::StencilFaceState {
                    compare: st.compare,
                    fail_op: st.fail,
                    depth_fail_op: st.depth_fail,
                    pass_op: st.pass,
                };
                wgpu::StencilState {
                    front: face,
                    back: face,
                    read_mask: st.read_mask,
                    write_mask: st.write_mask,
                }
            }
            None => wgpu::StencilState::default(),
        };
        let (color_format, samples, depth) = match key.pass {
            PassKind::Main | PassKind::Mirror => (SCENE_FORMAT, self.samples, true),
            PassKind::Prepass => (self.bloom_format, 1, false),
            PassKind::SoftDepth => (SCENE_FORMAT, 1, true),
        };
        let soft_depth = key.pass == PassKind::SoftDepth;
        let depth_format = if soft_depth {
            SOFT_DEPTH_FORMAT
        } else {
            self.depth_format
        };
        // the light buffer has no alpha: blends that read the destination alpha see 1
        let buffers: &[Option<wgpu::VertexBufferLayout>] = if key.family.vertex_buffer() {
            &[Some(VERTEX_LAYOUT)]
        } else {
            &[]
        };
        let color_targets = [Some(wgpu::ColorTargetState {
            format: color_format,
            blend,
            write_mask: if s.color_write {
                wgpu::ColorWrites::ALL
            } else {
                wgpu::ColorWrites::empty()
            },
        })];
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            // a primed descriptor is found again by its label: it names the sample count too
            label: Some(&format!(
                "{:?} {:?} {:?} x{samples} #{:016x} {:?} {:?}",
                key.family,
                key.defines,
                key.pass,
                crate::shared_assets::hash(key),
                self.bloom_format,
                self.depth_format
            )),
            layout: Some(&self.layouts[frame_variant(key.family.frame_bindings())]),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers,
            },
            // D3D clockwise front faces; the mirrored view flips the winding and GL.invertCulling
            // flips it back
            primitive: wgpu::PrimitiveState {
                front_face: if key.pass == PassKind::Mirror {
                    wgpu::FrontFace::Ccw
                } else {
                    wgpu::FrontFace::Cw
                },
                cull_mode: s.cull,
                ..Default::default()
            },
            depth_stencil: depth.then(|| wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(s.depth_write),
                depth_compare: Some(s.depth_compare),
                stencil,
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: samples,
                ..Default::default()
            },
            // the soft-depth pass writes depth only through an empty fs_none: Safari rejects a
            // pipeline without a fragment stage in a render bundle
            fragment: Some(if soft_depth {
                wgpu::FragmentState {
                    module,
                    entry_point: Some("fs_none"),
                    compilation_options: Default::default(),
                    targets: &[],
                }
            } else {
                wgpu::FragmentState {
                    module,
                    entry_point: Some(key.family.fragment_entry(&key.defines)),
                    compilation_options: Default::default(),
                    targets: &color_targets,
                }
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

impl Renderer {
    pub(super) fn build_pipelines(&mut self, device: &wgpu::Device) -> Result<(), String> {
        self.build_pipelines_step(device, usize::MAX).map(|_| ())
    }

    /// The scene only appends keys.
    pub(super) fn build_pipelines_step(
        &mut self,
        device: &wgpu::Device,
        max_new: usize,
    ) -> Result<bool, String> {
        let Some(env) = self.env.take() else {
            return Ok(true);
        };
        let mut created = 0;
        let mut err = None;
        while self.env_pipelines.len() < env.pipelines.len() {
            let key = &env.pipelines[self.env_pipelines.len()];
            let cached = self.pipeline_cache.contains_key(key);
            if !cached && created >= max_new {
                break;
            }
            match self.pipeline(device, key) {
                Ok(p) => self.env_pipelines.push(p),
                Err(e) => {
                    err = Some(e);
                    break;
                }
            }
            created += usize::from(!cached);
        }
        let done = self.env_pipelines.len() == env.pipelines.len();
        self.env = Some(env);
        match err {
            Some(e) => Err(e),
            None => Ok(done),
        }
    }
}

pub(super) fn stencil_ref_pipeline(
    device: &wgpu::Device,
    depth_format: wgpu::TextureFormat,
    samples: u32,
) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("stencil reference carrier"),
        source: wgpu::ShaderSource::Wgsl("@vertex fn vs_main() -> @builtin(position) vec4<f32> { return vec4(0.0); }\n@fragment fn fs_main() -> @location(0) vec4<f32> { return vec4(0.0); }".into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("stencil reference carrier"),
        bind_group_layouts: &[],
        ..Default::default()
    });
    let face = wgpu::StencilFaceState {
        compare: wgpu::CompareFunction::Equal,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: wgpu::StencilOperation::Keep,
        pass_op: wgpu::StencilOperation::Keep,
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("stencil reference carrier"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: depth_format,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState {
                front: face,
                back: face,
                read_mask: 0xff,
                write_mask: 0,
            },
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: SCENE_FORMAT,
                blend: None,
                write_mask: wgpu::ColorWrites::empty(),
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
