use std::sync::OnceLock;

use bsr_engine::gpu::Gpu;

use super::blit::{Blit, BLIT};
use super::readback::read_bgra_texture;
use super::{SCENE_FORMAT, SCENE_VIEW};

/// The app's scene texture (the engine's frame).
pub(crate) struct Scene {
    pub(crate) texture: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) encoded_view: wgpu::TextureView,
    blit_group: OnceLock<wgpu::BindGroup>,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl Scene {
    pub(crate) fn new(gpu: &Gpu, width: u32, height: u32) -> Scene {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("app scene"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[SCENE_VIEW],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(SCENE_VIEW),
            ..Default::default()
        });
        let encoded_view = texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(SCENE_FORMAT),
            ..Default::default()
        });
        Scene {
            texture,
            view,
            encoded_view,
            blit_group: OnceLock::new(),
            width: width.max(1),
            height: height.max(1),
        }
    }

    /// The texture in its non-sRGB format: loads give the encoded values.
    pub(crate) fn encoded_view(&self) -> wgpu::TextureView {
        self.encoded_view.clone()
    }

    /// Encodes the scene into a swapchain image: the bytes as they are at the same size, else scaled with linear
    /// filtering on the encoded bytes (as a browser scales the page's canvas).
    pub(crate) fn encode_copy_to(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::Texture,
    ) {
        if self.width == target.width()
            && self.height == target.height()
            && target.usage().contains(wgpu::TextureUsages::COPY_DST)
        {
            let size = wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            };
            encoder.copy_texture_to_texture(
                self.texture.as_image_copy(),
                target.as_image_copy(),
                size,
            );
        } else {
            self.scaled_copy(gpu, encoder, target);
        }
    }

    fn scaled_copy(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, target: &wgpu::Texture) {
        let blit = BLIT.get_or_init(|| Blit::new(&gpu.device));
        let group = self.blit_group.get_or_init(|| {
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("scene blit"),
                layout: &blit.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&self.encoded_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&blit.sampler),
                    },
                ],
            })
        });
        let destination = target.create_view(&wgpu::TextureViewDescriptor {
            format: Some(SCENE_FORMAT),
            ..Default::default()
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene blit"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &destination,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&blit.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// The scene read back as tight RGBA rows (the alpha as it is: the bloom mask).
    pub(crate) fn read_rgba(&self, gpu: &Gpu) -> Vec<u8> {
        read_bgra_texture(gpu, &self.texture)
    }
}
