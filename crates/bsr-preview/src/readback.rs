use crate::scene;
use bsr_engine::Gpu;

/// Waits for the queue: lavapipe runs it on its own thread and compiles a shader at its first draw,
/// so without the wait a phase's timing carries the one before's.
pub(crate) fn settle(gpu: &Gpu) {
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
}

pub(crate) fn color_target(
    device: &wgpu::Device,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("preview"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

pub(crate) fn read_rgba(gpu: &Gpu, texture: &wgpu::Texture, w: u32, h: u32) -> Vec<u8> {
    let row = (w * 4).div_ceil(256) * 256;
    let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        texture.size(),
    );
    gpu.queue.submit(Some(enc.finish()));
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
    let data = slice.get_mapped_range().expect("mapped");
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let s = (y * row) as usize;
        pixels.extend_from_slice(&data[s..s + (w * 4) as usize]);
    }
    drop(data);
    readback.unmap();
    for a in pixels.iter_mut().skip(3).step_by(4) {
        *a = 255;
    }
    pixels
}

pub(crate) fn downsample(rgba: &[u8], w: u32, h: u32, s: u32) -> Vec<u8> {
    let to_linear: Vec<f32> = (0..256).map(|v| scene::linear(v as f32 / 255.0)).collect();
    let (ow, oh) = (w / s, h / s);
    let n = (s * s) as f32;
    let mut out = Vec::with_capacity((ow * oh * 4) as usize);
    for y in 0..oh {
        for x in 0..ow {
            let mut sum = [0.0f32; 3];
            for dy in 0..s {
                for dx in 0..s {
                    let p = (((y * s + dy) * w + x * s + dx) * 4) as usize;
                    for c in 0..3 {
                        sum[c] += to_linear[rgba[p + c] as usize];
                    }
                }
            }
            for c in sum {
                out.push((linear_to_srgb(c / n) * 255.0).round() as u8);
            }
            out.push(255);
        }
    }
    out
}

pub(crate) fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}
