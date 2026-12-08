use super::*;

pub(super) struct VideoTexture {
    pub(super) size: (u32, u32),
    pub(super) texture: wgpu::Texture,
    pub(super) group: wgpu::BindGroup,
}

impl Cinema {
    /// sRGB; its rgba8unorm view is the page's render target. None before the first prepared frame.
    pub fn video_texture(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> Option<&wgpu::Texture> {
        let g = self.gpu.as_ref()?;
        let size = (width.max(1), height.max(1));
        if self.video.as_ref().is_none_or(|v| v.size != size) {
            self.video = Some(Self::image_texture(
                device,
                g,
                "cinema video",
                size,
                &[wgpu::TextureFormat::Rgba8Unorm],
            ));
            self.video_ready = false;
        }
        self.video.as_ref().map(|v| &v.texture)
    }

    pub fn still_texture(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> Option<&wgpu::Texture> {
        let g = self.gpu.as_ref()?;
        let size = (width.max(1), height.max(1));
        if self.still.as_ref().is_none_or(|v| v.size != size) {
            self.still = Some(Self::image_texture(device, g, "cinema still", size, &[]));
            self.still_ready = false;
        }
        self.still.as_ref().map(|v| &v.texture)
    }

    pub fn clear_still(&mut self) {
        self.still_ready = false;
    }

    pub fn set_still_shown(&mut self, on: bool) {
        self.still_on = on;
    }

    /// copyExternalImageToTexture needs RENDER_ATTACHMENT too.
    pub(super) fn image_texture(
        device: &wgpu::Device,
        g: &Gpu,
        label: &str,
        size: (u32, u32),
        view_formats: &[wgpu::TextureFormat],
    ) -> VideoTexture {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            ..Default::default()
        });
        let group = texture_sampler_group(
            device,
            label,
            &g.video_layout,
            (1, 2),
            &view,
            &g.video_sampler,
        );
        VideoTexture {
            size,
            texture,
            group,
        }
    }

    pub fn clear_video(&mut self) {
        self.video_ready = false;
    }

    /// VideoPlayer.frameReady: the light's readback may start.
    pub fn video_frame(&mut self) {
        self.video_ready = true;
        self.new_frame = true;
    }

    pub(super) fn picture(&self) -> Option<&VideoTexture> {
        if self.still_on {
            self.still.as_ref().filter(|_| self.still_ready)
        } else {
            self.video.as_ref().filter(|_| self.video_ready)
        }
    }
}
