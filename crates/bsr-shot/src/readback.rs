use bsr_engine::Gpu;
use glam::{Mat3, Mat4, Quat, Vec3, Vec4};

/// Unity's worldToCameraMatrix (camera space −Z forward) -> the camera pose (+Z forward).
pub fn camera_from_view(v: &[f64]) -> (Vec3, Quat) {
    let m = Mat4::from_cols(
        Vec4::new(v[0] as f32, v[4] as f32, v[8] as f32, v[12] as f32),
        Vec4::new(v[1] as f32, v[5] as f32, v[9] as f32, v[13] as f32),
        Vec4::new(v[2] as f32, v[6] as f32, v[10] as f32, v[14] as f32),
        Vec4::new(v[3] as f32, v[7] as f32, v[11] as f32, v[15] as f32),
    );
    let c = m.inverse();
    let pos = c.transform_point3(Vec3::ZERO);
    let right = c.transform_vector3(Vec3::X).normalize();
    let up = c.transform_vector3(Vec3::Y).normalize();
    let fwd = -c.transform_vector3(Vec3::Z).normalize();
    (
        pos,
        Quat::from_mat3(&Mat3::from_cols(right, up, fwd)).normalize(),
    )
}

pub fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
    let mut sum = 0u64;
    let mut n = 0u64;
    for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        for k in 0..3 {
            sum += (pa[k] as i32 - pb[k] as i32).unsigned_abs() as u64;
        }
        n += 3;
    }
    sum as f64 / n.max(1) as f64
}

pub fn mean_rgb(a: &[u8]) -> [f64; 3] {
    let mut s = [0f64; 3];
    let n = (a.len() / 4).max(1) as f64;
    for p in a.chunks_exact(4) {
        for k in 0..3 {
            s[k] += p[k] as f64;
        }
    }
    s.map(|x| x / n)
}

/// Alpha forced to 255: the frame alpha is the bloom mask.
pub fn read_rgba(gpu: &Gpu, texture: &wgpu::Texture, w: u32, h: u32) -> Vec<u8> {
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
