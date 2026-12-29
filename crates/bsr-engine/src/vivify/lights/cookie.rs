use super::*;

const SOFT_SIZE: usize = 128;

fn smootherstep(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn zero_border(level: &mut [f32], n: usize) {
    for i in 0..n {
        for k in [i, (n - 1) * n + i, i * n, i * n + n - 1] {
            level[k] = 0.0;
        }
    }
}

/// Unity's spot cookie "Soft" (128², Alpha8): each mip a 2 x 2 box of the one above, edge texels 0.
fn soft_cookie_levels() -> Vec<Vec<f32>> {
    let n = SOFT_SIZE;
    let mut top: Vec<f32> = (0..n * n)
        .map(|i| {
            let (x, y) = ((i % n) as f32 + 0.5, (i / n) as f32 + 0.5);
            let half = n as f32 * 0.5;
            let r = (x - half).hypot(y - half) / half;
            1.0 - smootherstep(0.59, 1.02, r).powf(1.3)
        })
        .collect();
    zero_border(&mut top, n);
    let mut levels = vec![top];
    let mut size = n;
    while size > 1 {
        let (src, half) = (levels.last().unwrap(), size / 2);
        let mut next: Vec<f32> = (0..half * half)
            .map(|i| {
                let (x, y) = (2 * (i % half), 2 * (i / half));
                let at = |dx: usize, dy: usize| src[(y + dy) * size + x + dx];
                (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) * 0.25
            })
            .collect();
        zero_border(&mut next, half);
        levels.push(next);
        size = half;
    }
    levels
}

/// A8_UNORM samples (0, 0, 0, a).
pub(in crate::vivify) fn make_soft_cookie(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::Sampler) {
    let levels = soft_cookie_levels();
    let texels: Vec<u8> = levels
        .iter()
        .flatten()
        .flat_map(|&a| [0, 0, 0, (a * 255.0 + 0.5) as u8])
        .collect();
    let t = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("vivify Soft cookie"),
            size: wgpu::Extent3d {
                width: SOFT_SIZE as u32,
                height: SOFT_SIZE as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &texels,
    );
    let v = t.create_view(&Default::default());
    let s = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("vivify Soft cookie"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    (t, v, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_cookie_shape() {
        let levels = soft_cookie_levels();
        assert_eq!(levels.len(), 8);
        assert_eq!(levels.last().unwrap(), &vec![0.0]);
        let top = &levels[0];
        assert_eq!(top[64 * 128 + 64], 1.0);
        assert_eq!(top[64 * 128], 0.0);
        let at = |x: usize| top[64 * 128 + x];
        assert!(at(64 + 38) > 0.99 && at(64 + 56) < 0.5 && at(64 + 63) == 0.0);
        assert_eq!(levels[6], vec![0.0; 4]);
        assert!(levels[5][4 + 1] > 0.9 && levels[5][0] == 0.0);
    }
}
