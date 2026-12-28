use super::*;

/// The AudioLink mod's global texture.
pub(super) const AUDIO_LINK_TEXTURE: &str = "_AudioTexture";

const AUDIO_LINK_SIZE: (u32, u32) = (128, 64);

/// ALPASS_THEME_COLOR0..3 at x 0..3.
const AUDIO_LINK_THEME_ROW: u32 = 23;

/// ALPASS_GLOBAL_STRINGS: string 0 (the local player) at x 40..47 of row 28.
const AUDIO_LINK_STRING: (u32, u32) = (40, 28);

pub(super) const UNKNOWN_USER: &str = "Unknown user";

/// AudioLink.UpdateGlobalString: the first 32 UTF-16 units' code points, 4 per texel, each a float's
/// bits (IntToFloatBits24Bit), zeros after.
pub fn audio_link_string(name: &str) -> [[f32; 4]; 8] {
    let mut out = [[0.0; 4]; 8];
    let mut units = 0;
    let points = name.chars().take_while(|c| {
        units += c.len_utf16();
        units <= 32
    });
    for (i, c) in points.enumerate() {
        out[i / 4][i % 4] = f32::from_bits(c as u32 & 0x7f_ffff);
    }
    out
}

/// Silence: no audio analysis, only the theme colours.
pub(super) fn make_audio_link(
    device: &wgpu::Device,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::Sampler) {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vivify AudioLink"),
        size: wgpu::Extent3d {
            width: AUDIO_LINK_SIZE.0,
            height: AUDIO_LINK_SIZE.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let v = t.create_view(&Default::default());
    let s = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("vivify AudioLink"),
        ..Default::default()
    });
    (t, v, s)
}

/// As the Beat Saber AudioLink mod fills them: environmentColor0 / 1 and their boost colours (else
/// the normal ones).
pub fn audio_link_theme(scheme: &bsr_game::lights::LightColorScheme) -> [[f32; 4]; 4] {
    let lin = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let slot = |n: &str| scheme.slot(n).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    ["color0", "color1", "color0Boost", "color1Boost"].map(|n| {
        let c = slot(n);
        [lin(c[0]), lin(c[1]), lin(c[2]), 1.0]
    })
}

impl VivifyRenderer {
    pub fn set_audio_link_scheme(&mut self, scheme: &bsr_game::lights::LightColorScheme) {
        let theme = audio_link_theme(scheme);
        if theme != self.audio_theme || self.audio_theme == [[0.0; 4]; 4] {
            self.audio_theme = theme;
            self.audio_theme_dirty = true;
        }
    }

    pub fn set_audio_link_player(&mut self, name: Option<&str>) {
        let packed = audio_link_string(name.unwrap_or(UNKNOWN_USER));
        if packed != self.audio_string {
            self.audio_string = packed;
            self.audio_theme_dirty = true;
        }
    }

    pub fn set_audio_link_texels(&mut self, queue: &wgpu::Queue, texels: Option<&[f32]>) {
        let Some((t, _, _)) = &self.audio_link else {
            return;
        };
        let (w, h) = AUDIO_LINK_SIZE;
        let n = (w * h * 4) as usize;
        let mut px: Vec<f32> = match texels {
            Some(px) if px.len() >= n => px[..n].to_vec(),
            _ => vec![0.0; n],
        };
        let (x, y) = AUDIO_LINK_STRING;
        let at = ((y * w + x) * 4) as usize;
        px[at..at + 32].copy_from_slice(self.audio_string.as_flattened());
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: t,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&px),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 16),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.audio_theme_dirty = !texels.is_some_and(|px| px.len() >= n);
    }

    pub fn reads_audio_link(&self) -> bool {
        self.audio_link.is_some()
    }

    pub fn set_audio_link_analysis(&mut self, queue: &wgpu::Queue, texels: &[f32]) {
        if self.audio_link.is_none()
            || texels.len() < (AUDIO_LINK_SIZE.0 * AUDIO_LINK_SIZE.1 * 4) as usize
        {
            return;
        }
        self.set_audio_link_texels(queue, Some(texels));
        self.audio_theme_dirty = true;
    }

    pub fn audio_link_read_start(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        let Some((t, _, _)) = &self.audio_link else {
            return false;
        };
        let (w, h) = AUDIO_LINK_SIZE;
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vivify AudioLink readback"),
            size: (w * h * 16) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vivify AudioLink readback"),
        });
        enc.copy_texture_to_buffer(
            t.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 16),
                    rows_per_image: Some(h),
                },
            },
            t.size(),
        );
        queue.submit([enc.finish()]);
        self.audio_link_read = Some(Readback::start(buf));
        true
    }

    pub fn audio_link_read(&mut self) -> Option<Vec<f32>> {
        let state = self.audio_link_read.as_ref()?.poll();
        if let ReadState::Pending = state {
            return None;
        }
        self.audio_link_read = None;
        Some(match state {
            ReadState::Done(w) => w.iter().map(|&v| f32::from_bits(v)).collect(),
            _ => Vec::new(),
        })
    }

    pub(super) fn upload_audio_theme(&mut self, queue: &wgpu::Queue) {
        if let (true, Some((t, _, _))) = (self.audio_theme_dirty, &self.audio_link) {
            let (x, y) = AUDIO_LINK_STRING;
            for (texels, x, y) in [
                (self.audio_theme.as_flattened(), 0, AUDIO_LINK_THEME_ROW),
                (self.audio_string.as_flattened(), x, y),
            ] {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: t,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x, y, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytemuck::cast_slice(texels),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(texels.len() as u32 * 4),
                        rows_per_image: Some(1),
                    },
                    wgpu::Extent3d {
                        width: texels.len() as u32 / 4,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                );
            }
            self.audio_theme_dirty = false;
        }
    }
}
