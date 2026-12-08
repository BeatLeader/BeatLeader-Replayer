/// RGB111110Float: 6/6/5 mantissa bits, 5-bit exponent with bias 15.
pub fn decode_r11g11b10(v: u32) -> [f32; 3] {
    let f = |bits: u32, mbits: u32| -> f32 {
        let m = bits & ((1 << mbits) - 1);
        let e = bits >> mbits;
        if e == 0 {
            m as f32 / (1u32 << mbits) as f32 * 2f32.powi(-14)
        } else if e == 31 {
            f32::INFINITY
        } else {
            2f32.powi(e as i32 - 15) * (1.0 + m as f32 / (1u32 << mbits) as f32)
        }
    };
    [f(v & 0x7ff, 6), f((v >> 11) & 0x7ff, 6), f(v >> 22, 5)]
}

/// Debugging; rows top first.
pub fn read_bloom(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    view: &wgpu::TextureView,
    format: wgpu::TextureFormat,
) -> (u32, u32, Vec<[f32; 3]>) {
    let tex = view.texture();
    let (w, h) = (tex.width(), tex.height());
    let bpp = if format == wgpu::TextureFormat::Rg11b10Ufloat {
        4
    } else {
        8
    };
    let row = (w * bpp).div_ceil(256) * 256;
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("bloom readback"),
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        tex.size(),
    );
    queue.submit(Some(enc.finish()));
    let slice = buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = slice.get_mapped_range().expect("mapped");
    let mut out = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let at = (y * row + x * bpp) as usize;
            if bpp == 4 {
                out.push(decode_r11g11b10(u32::from_le_bytes(
                    data[at..at + 4].try_into().unwrap(),
                )));
            } else {
                let hf = |i: usize| {
                    half_to_f32(u16::from_le_bytes(
                        data[at + i * 2..at + i * 2 + 2].try_into().unwrap(),
                    ))
                };
                out.push([hf(0), hf(1), hf(2)]);
            }
        }
    }
    (w, h, out)
}

pub(super) fn half_to_f32(h: u16) -> f32 {
    let s = if h >> 15 == 1 { -1.0 } else { 1.0 };
    let e = ((h >> 10) & 0x1f) as i32;
    let m = (h & 0x3ff) as f32;
    s * if e == 0 {
        m / 1024.0 * 2f32.powi(-14)
    } else if e == 31 {
        f32::INFINITY
    } else {
        2f32.powi(e - 15) * (1.0 + m / 1024.0)
    }
}
