//! The scene as NV12 frames for the encoder: BT.709 limited range from the encoded (sRGB) values, converted on the GPU.

use bsr_engine::gpu::Gpu;

use super::pass::{self, ScenePass};
use super::readback::Ring;
use crate::gpu::Scene;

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

pub(crate) struct Nv12Reader {
    height: u32,
    scene_pass: ScenePass,
    luma: wgpu::RenderPipeline,
    chroma: wgpu::RenderPipeline,
    luma_plane: wgpu::Texture,
    chroma_plane: wgpu::Texture,
    /// The luma rows, then the chroma rows: `width` bytes each.
    ring: Ring,
}

impl Nv12Reader {
    /// `width` and `height` even.
    pub(crate) fn new(gpu: &Gpu, width: u32, height: u32) -> Nv12Reader {
        let device = &gpu.device;
        let scene_pass = ScenePass::new(device, "nv12", NV12_WGSL);
        Nv12Reader {
            height,
            luma: scene_pass.pipeline(device, "fs_y", wgpu::TextureFormat::R8Unorm),
            chroma: scene_pass.pipeline(device, "fs_uv", wgpu::TextureFormat::Rg8Unorm),
            scene_pass,
            luma_plane: pass::target(
                gpu,
                "nv12 luma",
                width,
                height,
                wgpu::TextureFormat::R8Unorm,
            ),
            chroma_plane: pass::target(
                gpu,
                "nv12 chroma",
                width / 2,
                height / 2,
                wgpu::TextureFormat::Rg8Unorm,
            ),
            ring: Ring::new(device, "nv12 readback", width, height + height / 2),
        }
    }

    /// Converts the scene and starts its readback; returns the frames whose readback finished, oldest first (tight
    /// NV12: the luma rows, then the interleaved chroma rows).
    pub(crate) fn push(&mut self, gpu: &Gpu, scene: &Scene) -> Vec<Vec<u8>> {
        let group = self.scene_pass.scene_group(gpu, scene);
        let (row, height) = (self.ring.row, self.height);
        let planes = [
            (&self.luma, &self.luma_plane, 0, height),
            (
                &self.chroma,
                &self.chroma_plane,
                (row * height) as u64,
                height / 2,
            ),
        ];
        self.ring.push(gpu, "nv12", |encoder, buffer| {
            for (pipeline, target, _, _) in planes {
                pass::draw(encoder, "nv12", pipeline, &group, target);
            }
            for (_, target, offset, rows) in planes {
                encoder.copy_texture_to_buffer(
                    target.as_image_copy(),
                    wgpu::TexelCopyBufferInfo {
                        buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset,
                            bytes_per_row: Some(row),
                            rows_per_image: Some(rows),
                        },
                    },
                    target.size(),
                );
            }
        })
    }

    /// The frames still on their way.
    pub(crate) fn finish(&mut self, gpu: &Gpu) -> Vec<Vec<u8>> {
        self.ring.finish(gpu)
    }
}
