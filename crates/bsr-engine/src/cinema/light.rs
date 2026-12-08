use super::*;

/// LightManager sets the light's world euler to (pitch, 180, 0) at the menu placement's identity
/// rotation; it then turns with the screen.
pub fn light_direction(model: Mat4, pitch: f32) -> Vec3 {
    let (_, rot, _) = model.to_scale_rotation_translation();
    -(rot * bsr_game::unity_math::euler_deg(pitch, 180.0, 0.0) * Vec3::Z).normalize()
}

/// `color` = (color x intensity).linear
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TheaterLight {
    pub direction: Vec3,
    pub color: [f32; 3],
    pub position: Vec3,
    pub radius: f32,
}

/// LightManager.LIGHT_RADIUS and INITIAL_DOWNSCALING_SIZE.
pub(super) const LIGHT_RADIUS: f32 = 250.0;

pub(super) const LIGHT_DOWNSCALE: u32 = 128;

/// sRGB targets: ARGB32 RenderTextures in a linear project.
pub(super) struct LightGpu {
    pub(super) pipeline: wgpu::RenderPipeline,
    pub(super) layout: wgpu::BindGroupLayout,
    pub(super) sampler: wgpu::Sampler,
    pub(super) levels: Vec<wgpu::TextureView>,
    pub(super) groups: Vec<Option<wgpu::BindGroup>>,
    pub(super) readback: wgpu::Buffer,
    /// 0 idle, 1 mapping, 2 mapped.
    pub(super) state: std::sync::Arc<std::sync::atomic::AtomicU8>,
}

impl Cinema {
    /// The first slot the light show leaves free (the light registers after the environment's
    /// lights).
    pub fn light(&self) -> Option<TheaterLight> {
        self.light
    }

    /// LightManager.ProcessFrame: blitted to 128², halved to 1², one readback at a time.
    pub(super) fn read_light(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        use std::sync::atomic::Ordering;
        if self.light_gpu.is_none() {
            self.light_gpu = Some(Self::create_light(device));
        }
        let lg = self.light_gpu.as_mut().unwrap();
        if lg.state.load(Ordering::Acquire) == 2 {
            if let Ok(data) = lg.readback.slice(..).get_mapped_range() {
                self.light_rgb = Some([data[0], data[1], data[2]]);
            }
            lg.readback.unmap();
            lg.state.store(0, Ordering::Release);
        }
        let fresh = std::mem::take(&mut self.new_frame);
        if !fresh || lg.state.load(Ordering::Acquire) != 0 {
            return;
        }
        let Some(v) = self.video.as_ref() else { return };
        let view = v.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            ..Default::default()
        });
        let first = texture_sampler_group(
            device,
            "cinema light",
            &lg.layout,
            (6, 7),
            &view,
            &lg.sampler,
        );
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("cinema light"),
        });
        for (k, target) in lg.levels.iter().enumerate() {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cinema light downscale"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&lg.pipeline);
            pass.set_bind_group(
                0,
                if k == 0 {
                    &first
                } else {
                    lg.groups[k].as_ref().unwrap()
                },
                &[],
            );
            pass.draw(0..3, 0..1);
        }
        let last = lg.levels.last().unwrap().texture();
        enc.copy_texture_to_buffer(
            last.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &lg.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(enc.finish()));
        lg.state.store(1, Ordering::Release);
        let state = lg.state.clone();
        lg.readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| {
                state.store(if r.is_ok() { 2 } else { 0 }, Ordering::Release)
            });
    }

    pub(super) fn create_light(device: &wgpu::Device) -> LightGpu {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cinema light"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/cinema.wgsl").into()),
        });
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cinema light"),
            entries: &texture_sampler_entries(6, 7),
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cinema light"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cinema light downscale"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_blit_add"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("cinema light"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let mut levels = Vec::new();
        let mut size = LIGHT_DOWNSCALE;
        loop {
            levels.push(crate::post::target(
                device,
                "cinema light level",
                size,
                size,
                format,
            ));
            if size == 1 {
                break;
            }
            size >>= 1;
        }
        let groups = (0..levels.len())
            .map(|k| {
                (k > 0).then(|| {
                    texture_sampler_group(
                        device,
                        "cinema light level",
                        &layout,
                        (6, 7),
                        &levels[k - 1],
                        &sampler,
                    )
                })
            })
            .collect();
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cinema light readback"),
            size: 256,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        LightGpu {
            pipeline,
            layout,
            sampler,
            levels,
            groups,
            readback,
            state: Default::default(),
        }
    }
}
