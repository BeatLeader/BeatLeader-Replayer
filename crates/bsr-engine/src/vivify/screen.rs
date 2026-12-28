use super::*;

/// Rows bottom-up, as Unity's D3D render textures store them.
pub(super) struct ScreenTextures {
    pub(super) size: [u32; 2],
    pub(super) tex: Vec<(String, wgpu::Texture, wgpu::TextureView)>,
    pub(super) depth: Option<(wgpu::Texture, wgpu::TextureView)>,
    pub(super) shadow: Option<(wgpu::Texture, wgpu::TextureView)>,
}

pub(super) fn screen_texture_format(
    s: &bsr_game::vivify::ScreenTextureEvent,
    out: wgpu::TextureFormat,
) -> wgpu::TextureFormat {
    match s.format.as_deref() {
        Some("R8") => wgpu::TextureFormat::R8Unorm,
        // 32-bit floats are not filterable in WebGPU core: their half forms
        Some("RHalf") | Some("RFloat") => wgpu::TextureFormat::R16Float,
        Some("RGHalf") | Some("RGFloat") => wgpu::TextureFormat::Rg16Float,
        Some("ARGBHalf") | Some("DefaultHDR") | Some("ARGBFloat") => {
            wgpu::TextureFormat::Rgba16Float
        }
        _ => out,
    }
}

pub(super) fn grab_texture_name(name: &str) -> &str {
    if name.is_empty() {
        "_GrabTexture"
    } else {
        name
    }
}

impl VivifyRenderer {
    pub(super) fn uses_screen(&self, program: usize) -> bool {
        self.pack.tables.programs[program]
            .reflection
            .textures
            .iter()
            .flat_map(|t| t.names())
            .any(|n| is_depth_texture(n) || self.screen_input(n))
    }

    pub(super) fn screen_only_depth(&self, program: usize) -> bool {
        self.pack.tables.programs[program]
            .reflection
            .textures
            .iter()
            .flat_map(|t| t.names())
            .all(|n| is_depth_texture(n) || !self.screen_input(n))
    }

    fn screen_input(&self, n: &str) -> bool {
        self.screen_names.iter().any(|s| s == n)
            || (n == SHADOW_MASK_NAME && self.shadows_used)
            || self.show.screen_textures.iter().any(|s| s.id == n)
            || self
                .show
                .cameras
                .iter()
                .any(|c| c.texture.as_deref() == Some(n) || c.depth_texture.as_deref() == Some(n))
    }

    pub(super) fn ensure_screen(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if (self.screen_names.is_empty() && !self.depth_used)
            || self
                .screen
                .as_ref()
                .is_some_and(|s| s.size == [width, height])
        {
            return;
        }
        let tex = self
            .screen_names
            .iter()
            .map(|n| {
                let t = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("vivify grab"),
                    size: wgpu::Extent3d {
                        width: width.max(1),
                        height: height.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.scene_format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                });
                let v = t.create_view(&Default::default());
                (n.clone(), t, v)
            })
            .collect();
        let depth = self.depth_used.then(|| {
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vivify _CameraDepthTexture"),
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let v = t.create_view(&Default::default());
            (t, v)
        });
        if self.depth_used && self.depth_copy.is_none() {
            self.depth_copy = Some(depth_copy_pipeline(
                device,
                "vivify depth copy",
                "fs",
                wgpu::TextureFormat::R32Float,
            ));
        }
        let shadow = self.shadows_used.then(|| {
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vivify _ShadowMapTexture"),
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: shadows::MASK_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let v = t.create_view(&Default::default());
            (t, v)
        });
        self.screen = Some(ScreenTextures {
            size: [width, height],
            tex,
            depth,
            shadow,
        });
        if self.scene_flip.is_none() {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("vivify grab flip"),
                source: wgpu::ShaderSource::Wgsl(FLIP_WGSL.into()),
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("vivify grab flip"),
                bind_group_layouts: &[Some(&self.flip_bgl)],
                ..Default::default()
            });
            self.scene_flip = Some(device.create_render_pipeline(
                &wgpu::RenderPipelineDescriptor {
                    label: Some("vivify grab flip"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs"),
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
                        targets: &[Some(self.scene_format.into())],
                    }),
                    multiview_mask: None,
                    cache: None,
                },
            ));
        }
        for i in 0..self.draws.len() {
            if !self.draws[i].screen {
                continue;
            }
            self.regroup(device, i);
        }
    }

    /// Unity grabs a named texture once per frame (for the first object using it), `_GrabTexture`
    /// for every object.
    pub(super) fn plan_grabs(&mut self) {
        self.grabs.clear();
        if self.screen_names.is_empty() {
            return;
        }
        let mut done = vec![false; self.screen_names.len()];
        for (pos, &i) in self.order.iter().enumerate() {
            if !self.visible.get(i).copied().unwrap_or(false) || self.draws[i].pipe.is_none() {
                continue;
            }
            let d = &self.draws[i];
            for g in self.pack.tables.materials[d.material]
                .grabs
                .iter()
                .filter(|g| g.before == d.pass)
            {
                let Some(k) = self
                    .screen_names
                    .iter()
                    .position(|n| n == grab_texture_name(&g.name))
                else {
                    continue;
                };
                if g.name.is_empty() || !std::mem::replace(&mut done[k], true) {
                    self.grabs.push((pos, k));
                }
            }
        }
    }

    pub fn queue_end(&self, queue: i32) -> usize {
        self.order
            .partition_point(|&i| self.encode_queue(i) <= queue)
    }

    pub fn grab_points(&self) -> Vec<(i32, usize, usize)> {
        self.grabs
            .iter()
            .map(|&(pos, k)| (self.encode_queue(self.order[pos]), pos, k))
            .collect()
    }

    pub fn grab(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        slot: usize,
        scene: &wgpu::TextureView,
    ) {
        let (Some(screen), Some(pipeline)) = (self.screen.as_ref(), self.scene_flip.as_ref())
        else {
            return;
        };
        let Some((_, _, dst)) = screen.tex.get(slot) else {
            return;
        };
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vivify grab"),
            layout: &self.flip_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(scene),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.clamp_sampler),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vivify grab"),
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
}
