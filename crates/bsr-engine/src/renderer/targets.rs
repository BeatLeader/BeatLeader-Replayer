use super::*;

pub(super) struct Targets {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) samples: u32,
    /// None at 1 sample: the passes draw into `scene`.
    pub(super) scene_msaa: Option<wgpu::TextureView>,
    pub(super) scene: wgpu::TextureView,
    pub(super) scene_tex: wgpu::Texture,
    /// The resolved frame before queue 3003.
    pub(super) grab: wgpu::Texture,
    pub(super) depth: wgpu::TextureView,
    pub(super) screen: ScreenChain,
    pub(super) soft_depth: wgpu::TextureView,
    pub(super) camera_screen: Option<ScreenChain>,
    pub(super) ext_screen: Option<ExtScreen>,
}

/// Its composite's group 0: the grab, that texture, a bilinear clamp sampler.
pub(super) struct ExtScreen {
    pub(super) pass: wgpu::TextureView,
    pub(super) group: wgpu::BindGroup,
}

impl ExtScreen {
    pub(super) fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        grab: &wgpu::Texture,
        width: u32,
        height: u32,
        sampler: &wgpu::Sampler,
    ) -> ExtScreen {
        let pass = attachment(
            device,
            "ext screen pass",
            width,
            height,
            SCENE_FORMAT,
            1,
            true,
        );
        let grab = grab.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ext screen"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&grab),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&pass),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        ExtScreen { pass, group }
    }
}

/// MirrorRendererSO's mono reflection target; the game takes min(antiAliasing, 2) samples, drawn
/// here with the main pass's count (the reflected objects share its pipelines).
pub(super) struct MirrorTargets {
    pub(super) size: u32,
    pub(super) samples: u32,
    /// None at 1 sample: the pass draws into `resolved`.
    pub(super) color_msaa: Option<wgpu::TextureView>,
    pub(super) resolved: wgpu::TextureView,
    pub(super) depth: wgpu::TextureView,
}

impl MirrorTargets {
    pub(super) fn new(
        device: &wgpu::Device,
        size: u32,
        samples: u32,
        depth_format: wgpu::TextureFormat,
    ) -> MirrorTargets {
        MirrorTargets {
            size,
            samples,
            color_msaa: (samples > 1).then(|| {
                attachment(
                    device,
                    "mirror msaa",
                    size,
                    size,
                    SCENE_FORMAT,
                    samples,
                    false,
                )
            }),
            resolved: attachment(device, "mirror texture", size, size, SCENE_FORMAT, 1, true),
            depth: attachment(
                device,
                "mirror depth",
                size,
                size,
                depth_format,
                samples,
                false,
            ),
        }
    }
}

pub(super) fn color_attachment<'a>(
    msaa: Option<&'a wgpu::TextureView>,
    resolved: &'a wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
    store: wgpu::StoreOp,
) -> wgpu::RenderPassColorAttachment<'a> {
    match msaa {
        Some(view) => wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: Some(resolved),
            ops: wgpu::Operations { load, store },
        },
        None => wgpu::RenderPassColorAttachment {
            view: resolved,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        },
    }
}

pub(super) fn attachment(
    device: &wgpu::Device,
    label: &str,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
    samples: u32,
    sampled: bool,
) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: w.max(1),
                height: h.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: if sampled {
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING
            } else {
                wgpu::TextureUsages::RENDER_ATTACHMENT
            },
            view_formats: &[],
        })
        .create_view(&Default::default())
}

impl Renderer {
    /// A host rendering several perspectives of one player.
    pub fn set_target_pool_limit(&mut self, limit: usize) {
        self.target_pool_limit = limit.min(3);
        self.target_pool.truncate(self.target_pool_limit);
    }

    pub fn release_targets(&mut self) {
        self.targets = None;
        self.target_pool.clear();
    }

    pub(super) fn ensure_targets(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
    ) {
        let mirror_size = self.mirror_quality.mono_size();
        if self.mirror_targets.size != mirror_size || self.mirror_targets.samples != self.samples {
            self.mirror_targets =
                MirrorTargets::new(device, mirror_size, self.samples, self.depth_format);
            if self.env.is_some() {
                self.rebuild_frame_groups(device);
            }
        }
        if matches!(&self.targets, Some(t) if t.width == width && t.height == height && t.samples == self.samples)
        {
            return;
        }
        if let Some(index) = self
            .target_pool
            .iter()
            .position(|t| t.width == width && t.height == height && t.samples == self.samples)
        {
            let target = self.target_pool.swap_remove(index);
            if let Some(old) = self.targets.replace(target) {
                self.target_pool.push(old);
            }
            let target = self.targets.as_ref().unwrap();
            self.objects
                .set_grab_texture(device, Some(&target.grab.create_view(&Default::default())));
            if self.env.is_some() {
                self.rebuild_frame_groups(device);
            }
            return;
        }
        if let Some(old) = self.targets.take() {
            if self.target_pool_limit > 0 {
                if self.target_pool.len() == self.target_pool_limit {
                    self.target_pool.remove(0);
                }
                self.target_pool.push(old);
            }
        }
        let tex = |label: &str, usage: wgpu::TextureUsages| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: SCENE_FORMAT,
                usage,
                view_formats: &[],
            })
        };
        let scene_tex = tex(
            "scene",
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let grab = tex(
            "grab",
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let scene = scene_tex.create_view(&Default::default());
        self.objects
            .set_grab_texture(device, Some(&grab.create_view(&Default::default())));
        let screen = ScreenChain::new(
            device,
            queue,
            &self.post,
            &scene,
            width,
            height,
            &self.blue_noise,
            self.noise_size,
        );
        self.targets = Some(Targets {
            width,
            height,
            samples: self.samples,
            scene_msaa: (self.samples > 1).then(|| {
                attachment(
                    device,
                    "scene msaa",
                    width,
                    height,
                    SCENE_FORMAT,
                    self.samples,
                    false,
                )
            }),
            scene,
            scene_tex,
            grab,
            depth: attachment(
                device,
                "depth",
                width,
                height,
                self.depth_format,
                self.samples,
                false,
            ),
            screen,
            soft_depth: attachment(
                device,
                "soft depth",
                width,
                height,
                SOFT_DEPTH_FORMAT,
                1,
                true,
            ),
            camera_screen: None,
            ext_screen: None,
        });
        // the main view's frame group binds the new _CameraDepthTexture
        if self.env.is_some() {
            self.rebuild_frame_groups(device);
        }
    }
}
