//! A finished frame as NV12 for a video encoder: BT.709 limited range from the encoded (sRGB) values, converted on the
//! GPU and copied into a buffer.

use crate::gpu::Gpu;
use crate::scene_pass::{self, ScenePass};

const NV12_WGSL: &str = "
const KR = 0.2126;
const KB = 0.0722;
fn rgb(p: vec2i) -> vec3f { return textureLoad(scene, p, 0).rgb; }
fn luma(c: vec3f) -> f32 { return dot(c, vec3f(KR, 1.0 - KR - KB, KB)); }
@fragment fn fs_y(@builtin(position) p: vec4f) -> @location(0) vec4f {
    return vec4f((16.0 + 219.0 * luma(rgb(vec2i(p.xy)))) / 255.0, 0.0, 0.0, 1.0);
}
@fragment fn fs_uv(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let q = vec2i(p.xy) * 2;
    let c = (rgb(q) + rgb(q + vec2i(1, 0)) + rgb(q + vec2i(0, 1)) + rgb(q + vec2i(1, 1))) * 0.25;
    let y = luma(c);
    let cb = (c.b - y) / (2.0 * (1.0 - KB));
    let cr = (c.r - y) / (2.0 * (1.0 - KR));
    return vec4f((128.0 + 224.0 * cb) / 255.0, (128.0 + 224.0 * cr) / 255.0, 0.0, 1.0);
}
";

pub struct Nv12 {
    height: u32,
    row: u32,
    scene_pass: ScenePass,
    luma: wgpu::RenderPipeline,
    chroma: wgpu::RenderPipeline,
    luma_plane: wgpu::Texture,
    chroma_plane: wgpu::Texture,
}

impl Nv12 {
    /// `width` and `height` even.
    pub fn new(gpu: &Gpu, width: u32, height: u32) -> Nv12 {
        let device = &gpu.device;
        let scene_pass = ScenePass::new(device, "nv12", NV12_WGSL);
        let alignment = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        Nv12 {
            height,
            row: width.div_ceil(alignment) * alignment,
            luma: scene_pass.pipeline(device, "fs_y", wgpu::TextureFormat::R8Unorm),
            chroma: scene_pass.pipeline(device, "fs_uv", wgpu::TextureFormat::Rg8Unorm),
            scene_pass,
            luma_plane: scene_pass::target(
                gpu,
                "nv12 luma",
                width,
                height,
                wgpu::TextureFormat::R8Unorm,
            ),
            chroma_plane: scene_pass::target(
                gpu,
                "nv12 chroma",
                width / 2,
                height / 2,
                wgpu::TextureFormat::Rg8Unorm,
            ),
        }
    }

    /// Bytes per row in a frame's buffer: the luma rows, then the interleaved chroma rows.
    pub fn row(&self) -> u32 {
        self.row
    }

    /// Bytes of a frame's buffer.
    pub fn buffer_size(&self) -> u64 {
        self.row as u64 * (self.height + self.height / 2) as u64
    }

    /// Converts `scene` (a view whose loads give the encoded values) and copies the planes into `buffer`.
    pub fn record(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        scene: &wgpu::TextureView,
        buffer: &wgpu::Buffer,
    ) {
        let group = self.scene_pass.scene_group(device, scene);
        let height = self.height;
        let planes = [
            (&self.luma, &self.luma_plane, 0, height),
            (
                &self.chroma,
                &self.chroma_plane,
                (self.row * height) as u64,
                height / 2,
            ),
        ];
        for (pipeline, target, _, _) in planes {
            scene_pass::draw(encoder, "nv12", pipeline, &group, target);
        }
        for (_, target, offset, rows) in planes {
            encoder.copy_texture_to_buffer(
                target.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset,
                        bytes_per_row: Some(self.row),
                        rows_per_image: Some(rows),
                    },
                },
                target.size(),
            );
        }
    }
}
