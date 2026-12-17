//! A rectangle of the scene as RGBA frames for a clip: its encoded (sRGB) values scaled to the clip's size on the GPU,
//! each pixel the mean of the scene's texels under it (a texel wide at least, so an enlargement is bilinear).

use bsr_engine::gpu::Gpu;
use bsr_engine::scene_pass::{self, ScenePass};

use super::readback::Ring;
use crate::gpu::Scene;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn crop_wgsl(origin: [f64; 2], scale: [f64; 2], size: [u32; 2]) -> String {
    format!(
        "
const ORIGIN = vec2f({:.6}, {:.6});
const SCALE = vec2f({:.6}, {:.6});
const LAST = vec2i({}, {});
@fragment fn fs(@builtin(position) p: vec4f) -> @location(0) vec4f {{
    let center = ORIGIN + p.xy * SCALE;
    let half = max(SCALE, vec2f(1.0)) * 0.5;
    let lo = center - half;
    let hi = center + half;
    let first = vec2i(floor(lo));
    let last = vec2i(ceil(hi)) - 1;
    var sum = vec3f(0.0);
    var weight = 0.0;
    for (var y = first.y; y <= last.y; y++) {{
        let wy = min(hi.y, f32(y + 1)) - max(lo.y, f32(y));
        for (var x = first.x; x <= last.x; x++) {{
            let w = (min(hi.x, f32(x + 1)) - max(lo.x, f32(x))) * wy;
            sum += textureLoad(scene, clamp(vec2i(x, y), vec2i(0), LAST), 0).rgb * w;
            weight += w;
        }}
    }}
    return vec4f(sum / max(weight, 1e-6), 1.0);
}}
",
        origin[0],
        origin[1],
        scale[0],
        scale[1],
        size[0] as i64 - 1,
        size[1] as i64 - 1,
    )
}

pub(crate) struct CropReader {
    scene_pass: ScenePass,
    pipeline: wgpu::RenderPipeline,
    target: wgpu::Texture,
    ring: Ring,
}

impl CropReader {
    /// `crop`: fractions of the scene's `scene_size` (x0, y0, x1, y1); `size`: the frames'.
    pub(crate) fn new(
        gpu: &Gpu,
        scene_size: (u32, u32),
        crop: [f64; 4],
        size: (u32, u32),
    ) -> CropReader {
        let device = &gpu.device;
        let (sw, sh) = (scene_size.0 as f64, scene_size.1 as f64);
        let origin = [crop[0] * sw, crop[1] * sh];
        let scale = [
            (crop[2] - crop[0]) * sw / size.0 as f64,
            (crop[3] - crop[1]) * sh / size.1 as f64,
        ];
        let scene_pass = ScenePass::new(
            device,
            "crop",
            &crop_wgsl(origin, scale, [scene_size.0, scene_size.1]),
        );
        CropReader {
            pipeline: scene_pass.pipeline(device, "fs", FORMAT),
            scene_pass,
            target: scene_pass::target(gpu, "crop", size.0, size.1, FORMAT),
            ring: Ring::new(device, "crop readback", size.0 * 4, size.1),
        }
    }

    /// Crops the scene and starts its readback; returns the frames whose readback finished, oldest first (tight
    /// RGBA rows).
    pub(crate) fn push(&mut self, gpu: &Gpu, scene: &Scene) -> Vec<Vec<u8>> {
        let group = self
            .scene_pass
            .scene_group(&gpu.device, &scene.encoded_view());
        let (row, target, pipeline) = (self.ring.row, &self.target, &self.pipeline);
        self.ring.push(gpu, "crop", |encoder, buffer| {
            scene_pass::draw(encoder, "crop", pipeline, &group, target);
            encoder.copy_texture_to_buffer(
                target.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: Some(target.height()),
                    },
                },
                target.size(),
            );
        })
    }

    /// The frames still on their way.
    pub(crate) fn finish(&mut self, gpu: &Gpu) -> Vec<Vec<u8>> {
        self.ring.finish(gpu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crop_shader_names_the_rectangle() {
        let wgsl = crop_wgsl([480.0, 0.0], [1.5, 2.0], [1920, 1080]);
        assert!(wgsl.contains("const ORIGIN = vec2f(480.000000, 0.000000);"));
        assert!(wgsl.contains("const SCALE = vec2f(1.500000, 2.000000);"));
        assert!(wgsl.contains("const LAST = vec2i(1919, 1079);"));
    }
}
