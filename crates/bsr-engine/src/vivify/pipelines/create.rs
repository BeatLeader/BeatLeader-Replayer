use super::*;

impl VivifyRenderer {
    pub(in crate::vivify) fn blit_formats(&self, bd: usize) -> Vec<wgpu::TextureFormat> {
        let mut formats = vec![self.out_format];
        let material = self.blit_draws[bd].material;
        for e in self.show.blits.iter().filter(|e| {
            e.asset
                .as_ref()
                .and_then(|a| self.pack.tables.material_names.get(a))
                == Some(&material)
        }) {
            for dst in &e.destinations {
                if let Some(s) = self.show.screen_textures.iter().find(|s| &s.id == dst) {
                    let f = screen_texture_format(s, self.out_format);
                    if !formats.contains(&f) {
                        formats.push(f);
                    }
                }
            }
        }
        formats
    }

    pub(super) fn pipeline_label(&mut self, key: &PipeKey) -> String {
        let next = self.pipeline_ids.len() as u32;
        let id = *self.pipeline_ids.entry(key.clone()).or_insert(next);
        let program = &self.pack.tables.programs[key.program];
        let source = self.pack.wgsl(program);
        let fingerprint = crate::shared_assets::hash(source);
        format!(
            "vivify {} {fingerprint:016x} {:?} x{} #{id}",
            program.shader, key.state, key.samples
        )
    }

    pub(in crate::vivify) fn create_pipeline(
        &mut self,
        device: &wgpu::Device,
        key: &PipeKey,
    ) -> Option<wgpu::RenderPipeline> {
        let label = self.pipeline_label(key);
        let p = self.programs.get(key.program)?.as_ref()?;
        let refl = &self.pack.tables.programs[key.program].reflection;
        let attrs = vertex_attributes(refl);
        let vertex_layout = [Some(wgpu::VertexBufferLayout {
            array_stride: STRIDE,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attrs,
        })];
        let buffers: &[Option<wgpu::VertexBufferLayout>] = if refl.geometry.is_some() {
            &[]
        } else {
            &vertex_layout
        };
        let s = key_render_state(&key.state);
        let stencil = self.key_stencil(&key.state);
        let blend = s.blend.map(|b| wgpu::BlendState {
            color: blend_component(b[0], b[1], b[4]),
            alpha: blend_component(b[2], b[3], b[5]),
        });
        let (format, depth) = self.target_formats(key.target, &s, stencil);
        let cull = match s.cull {
            1 => Some(wgpu::Face::Front),
            2 => Some(wgpu::Face::Back),
            _ => None,
        };
        // Unity's clockwise front faces; the GL-oriented targets render y-flipped, which reverses
        // the winding; a mirrored object reverses it again
        let gl = matches!(
            key.target,
            TargetKind::Blit(_) | TargetKind::Camera(..) | TargetKind::CameraDepth(_)
        );
        let front_face = if gl != (key.state[9] & MIRROR_BIT != 0) {
            wgpu::FrontFace::Ccw
        } else {
            wgpu::FrontFace::Cw
        };
        let targets = color_targets(refl, key.target, format, blend, s.color_mask);
        // natively a pipeline the backend's compiler rejects (FXC: "unable to unroll loop") is
        // caught here instead of panicking in wgpu's uncaptured handler; in the browser the
        // asynchronous compile reports it
        let (pipeline, err) = scoped(device, || {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(&label),
                layout: Some(&p.layout),
                vertex: wgpu::VertexState {
                    module: &p.vertex,
                    entry_point: Some("main"),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face,
                    cull_mode: cull,
                    ..Default::default()
                },
                depth_stencil: depth,
                multisample: wgpu::MultisampleState {
                    count: key.samples,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &p.fragment,
                    entry_point: Some("main"),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        });
        if let Some(e) = err {
            self.drop_pipeline(key, &e);
            return None;
        }
        Some(pipeline)
    }

    fn key_stencil(&self, b: &[i64; STATE_KEY]) -> wgpu::StencilState {
        // the main pass's stencil buffer is shared with the environment's, as in the game
        if b[12] != 0 && !self.stencil_off {
            wgpu::StencilState {
                front: stencil_face(&b[16..20]),
                back: stencil_face(&b[20..24]),
                read_mask: b[14] as u32 & 0xff,
                write_mask: b[15] as u32 & 0xff,
            }
        } else {
            wgpu::StencilState {
                front: wgpu::StencilFaceState::IGNORE,
                back: wgpu::StencilFaceState::IGNORE,
                read_mask: 0xff,
                write_mask: 0,
            }
        }
    }

    fn target_formats(
        &self,
        target: TargetKind,
        s: &RenderStateDesc,
        stencil: wgpu::StencilState,
    ) -> (wgpu::TextureFormat, Option<wgpu::DepthStencilState>) {
        // D3D11 SetupDeferredRasterState: (int)(units + global), factor + global slope, both
        // negated for reversed Z
        let biased =
            |format: wgpu::TextureFormat,
             stencil: wgpu::StencilState,
             (global, global_slope): (f32, f32)| wgpu::DepthStencilState {
                format,
                depth_write_enabled: Some(s.zwrite),
                depth_compare: Some(ztest(s.ztest)),
                stencil,
                bias: wgpu::DepthBiasState {
                    constant: -(((s.offset.1 as i32) as f32 + global) as i32),
                    slope_scale: -(s.offset.0 + global_slope),
                    clamp: 0.0,
                },
            };
        let depth_state = |format, stencil| biased(format, stencil, (0.0, 0.0));
        match target {
            TargetKind::Main => (
                self.scene_format,
                Some(depth_state(self.depth_format, stencil)),
            ),
            TargetKind::Blit(f) => (f, None),
            TargetKind::Depth => (
                self.scene_format,
                Some(depth_state(
                    crate::renderer::SOFT_DEPTH_FORMAT,
                    wgpu::StencilState::default(),
                )),
            ),
            // none: no depth test, as Unity's
            TargetKind::Camera(f, depth) => (
                f,
                depth.map(|df| {
                    depth_state(
                        df,
                        if df.has_stencil_aspect() {
                            stencil.clone()
                        } else {
                            wgpu::StencilState::default()
                        },
                    )
                }),
            ),
            TargetKind::CameraDepth(df) => (
                self.scene_format,
                Some(depth_state(df, wgpu::StencilState::default())),
            ),
            // RenderShadowMaps draws the casters under SetGlobalDepthBias(1, 1)
            TargetKind::Shadow => (
                self.scene_format,
                Some(biased(
                    shadows::SHADOW_FORMAT,
                    wgpu::StencilState::default(),
                    shadows::CASTER_DEPTH_BIAS,
                )),
            ),
            TargetKind::Probe(f) => (f, Some(depth_state(PROBE_DEPTH, stencil.clone()))),
        }
    }

    pub(super) fn drop_pipeline(&mut self, key: &PipeKey, error: &str) {
        if self.failed_pipelines.insert(key.clone()) {
            let shader = &self.pack.tables.programs[key.program].shader;
            let line = format!(
                "{shader}: pipeline not created, its draws are skipped: {}",
                one_line(error)
            );
            self.log.push(line);
        }
    }

    /// An invalid pipeline would invalidate the frame's command buffer.
    pub(in crate::vivify) fn fail_pipelines(&mut self, keys: &[PipeKey], failures: &str) {
        for k in keys {
            let label = format!("{}: ", self.pipeline_label(k));
            if let Some(line) = failures.lines().find(|l| l.starts_with(&label)) {
                let msg = line[label.len()..].to_string();
                self.drop_pipeline(k, &msg);
            }
        }
    }

    pub(in crate::vivify) fn pipeline_for(
        &mut self,
        device: &wgpu::Device,
        key: &PipeKey,
    ) -> Option<usize> {
        if let Some(&i) = self.pipelines.get(key) {
            return Some(i);
        }
        if self.failed_pipelines.contains(key) {
            return None;
        }
        let p = self.create_pipeline(device, key)?;
        self.pipeline_list.push(p);
        let i = self.pipeline_list.len() - 1;
        self.pipelines.insert(key.clone(), i);
        Some(i)
    }
}

fn vertex_attributes(refl: &pack::Reflection) -> Vec<wgpu::VertexAttribute> {
    refl.inputs
        .iter()
        .map(|i| {
            let format = match (i.kind, i.components) {
                ('i', _) => wgpu::VertexFormat::Sint32x4,
                ('u', _) => wgpu::VertexFormat::Uint32x4,
                (_, 1) => wgpu::VertexFormat::Float32,
                (_, 2) => wgpu::VertexFormat::Float32x2,
                (_, 3) => wgpu::VertexFormat::Float32x3,
                _ if i.location <= 1 => wgpu::VertexFormat::Float32x3,
                _ => wgpu::VertexFormat::Float32x4,
            };
            wgpu::VertexAttribute {
                format,
                offset: attr_offset(i.location),
                shader_location: i.location,
            }
        })
        .collect()
}

fn key_render_state(b: &[i64; STATE_KEY]) -> RenderStateDesc {
    RenderStateDesc {
        blend: if b[0] < 0 {
            None
        } else {
            Some([b[0], b[1], b[2], b[3], b[4], b[5]])
        },
        color_mask: b[6],
        zwrite: b[7] != 0,
        ztest: b[8],
        cull: b[9] & 0xff,
        offset: (f32::from_bits(b[10] as u32), f32::from_bits(b[11] as u32)),
        stencil: None,
    }
}

fn color_targets(
    refl: &pack::Reflection,
    target: TargetKind,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    color_mask: i64,
) -> Vec<Option<wgpu::ColorTargetState>> {
    let outputs_zero = refl.outputs.iter().any(|(l, _)| *l == 0) || refl.outputs.is_empty();
    let mut targets: Vec<Option<wgpu::ColorTargetState>> = vec![
        None;
        refl.outputs
            .iter()
            .map(|(l, _)| *l as usize + 1)
            .max()
            .unwrap_or(1)
    ];
    if matches!(
        target,
        TargetKind::Depth | TargetKind::CameraDepth(_) | TargetKind::Shadow
    ) {
        targets.clear();
    } else if outputs_zero {
        targets[0] = Some(wgpu::ColorTargetState {
            format,
            blend,
            write_mask: color_writes(color_mask),
        });
    }
    targets
}
