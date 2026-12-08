use super::*;

/// BloomPrePassLine _MainTex (32² linear, 6 mips, trilinear, clamp): level 0 alpha =
/// MASK_X[x]·maskY(y)/255 (within ±1 of the asset's dithered texels); Unity border mip maps (box
/// average, outer ring 0). Row 0 = v 0 = the FillMeshData from-point.
pub fn line_mask(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    const MASK_X: [u32; 32] = [
        0, 0, 11, 27, 44, 65, 87, 109, 134, 156, 180, 201, 219, 236, 250, 255, 255, 255, 250, 236,
        220, 201, 180, 157, 134, 110, 87, 64, 44, 27, 11, 0,
    ];
    let mask_y = |y: usize| match y {
        0 | 31 => 0u32,
        1 => 186,
        30 => 134,
        _ => 255,
    };
    let mut alpha0 = [0u32; 32 * 32];
    for y in 0..32 {
        for x in 0..32 {
            alpha0[y * 32 + x] = ((MASK_X[x] * mask_y(y)) as f64 / 255.0).round() as u32;
        }
    }
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("BloomPrePassLine"),
        size: wgpu::Extent3d {
            width: 32,
            height: 32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 6,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut size = 32usize;
    let mut k = 1usize;
    for mip in 0..6 {
        let mut data = vec![0u8; size * size * 4];
        for y in 0..size {
            for x in 0..size {
                let a = if k == 1 {
                    alpha0[y * 32 + x]
                } else if x > 0 && y > 0 && x < size - 1 && y < size - 1 {
                    let mut s = 0;
                    for yy in y * k..(y + 1) * k {
                        for xx in x * k..(x + 1) * k {
                            s += alpha0[yy * 32 + xx];
                        }
                    }
                    (s as f64 / (k * k) as f64).round() as u32
                } else {
                    0
                };
                let i = (y * size + x) * 4;
                data[i] = 255;
                data[i + 1] = 255;
                data[i + 2] = 255;
                data[i + 3] = a as u8;
            }
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: mip,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size as u32 * 4),
                rows_per_image: Some(size as u32),
            },
            wgpu::Extent3d {
                width: size as u32,
                height: size as u32,
                depth_or_array_layers: 1,
            },
        );
        size >>= 1;
        k <<= 1;
    }
    tex.create_view(&Default::default())
}

/// _GlobalBlueNoiseTex (128² R8 linear, point, repeat).
pub fn blue_noise(device: &wgpu::Device, queue: &wgpu::Queue) -> (wgpu::TextureView, u32) {
    let data = include_bytes!("../shaders/blue_noise.r8");
    let tex = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("BlueNoise"),
            size: wgpu::Extent3d {
                width: 128,
                height: 128,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        data,
    );
    (tex.create_view(&Default::default()), 128)
}

/// BloomPrePassBackgroundColorsGradient.EvaluateColor into its 128x1 sRGB texture (linear: false:
/// the sampler decodes).
pub fn gradient_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    elements: &[([f32; 4], f32, f32)],
) -> wgpu::TextureView {
    const W: usize = 128;
    let eval = |t: f32| -> [f32; 3] {
        if elements.is_empty() {
            return [0.0; 3];
        }
        for n in (0..elements.len().saturating_sub(1)).rev() {
            let (a, start, exp) = elements[n];
            if t >= start {
                let (b, start2, _) = elements[n + 1];
                let span = start2 - start;
                let f = if span > 0.0 {
                    ((t - start) / span).powf(exp)
                } else {
                    0.0
                };
                return [
                    a[0] + (b[0] - a[0]) * f,
                    a[1] + (b[1] - a[1]) * f,
                    a[2] + (b[2] - a[2]) * f,
                ];
            }
        }
        let l = elements[elements.len() - 1].0;
        [l[0], l[1], l[2]]
    };
    let mut data = vec![0u8; W * 4];
    for i in 0..W {
        let c = eval(i as f32 / (W - 1) as f32);
        for k in 0..3 {
            data[i * 4 + k] = (c[k] * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        data[i * 4 + 3] = 255;
    }
    device
        .create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("sky gradient"),
                size: wgpu::Extent3d {
                    width: W as u32,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &data,
        )
        .create_view(&Default::default())
}
