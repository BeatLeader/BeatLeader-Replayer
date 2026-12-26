use super::*;

/// Every finite RGB111110Float channel value: 6-bit (R, G) or 5-bit (B) mantissas, 5-bit exponent
/// with bias 15 (0: denormals).
fn small_float_values(mbits: u32) -> Vec<f32> {
    (0..31u32 << mbits)
        .map(|bits| {
            let v = if mbits == 6 { bits } else { bits << 22 };
            decode_r11g11b10(v)[if mbits == 6 { 0 } else { 2 }]
        })
        .collect()
}

/// The compute levels store rz11's output as rgba16float: f16 has the same exponent range (bias 15,
/// denormals below 2^-14) and 10 mantissa bits, so every RGB111110Float value is an f16 value.
#[test]
fn rz11_values_are_f16_values() {
    let f16: std::collections::HashSet<u32> = (0..=u16::MAX)
        .filter(|h| (h >> 10) & 0x1f != 31)
        .map(|h| bloom_readback::half_to_f32(h).to_bits())
        .collect();
    for mbits in [6, 5] {
        let values = small_float_values(mbits);
        assert_eq!(values.len(), 31 << mbits);
        for v in &values {
            assert!(f16.contains(&v.to_bits()), "{v:e} ({mbits}-bit mantissa)");
        }
        let max = values.iter().copied().fold(0.0f32, f32::max);
        let min = values
            .iter()
            .copied()
            .filter(|&v| v > 0.0)
            .fold(1.0f32, f32::min);
        assert_eq!(max, if mbits == 6 { 65024.0 } else { 64512.0 });
        assert_eq!(min, 2f32.powi(-14 - mbits as i32));
    }
    // post.wgsl rz11 in f32 (exact here: powers of two, floor) lands on those values
    let rz11 = |v: f32, mbits: i32| {
        let v = v.clamp(0.0, 65024.0);
        let e = if v > 0.0 { v.log2().floor() } else { -24.0 };
        let e = if 2f32.powf(e) > v {
            e - 1.0
        } else if 2f32.powf(e + 1.0) <= v {
            e + 1.0
        } else {
            e
        }
        .max(-14.0);
        let ulp = 2f32.powf(e - mbits as f32);
        (v / ulp).floor() * ulp
    };
    let mut x = 1.0e-9f32;
    while x < 1.0e5 {
        for mbits in [6, 5] {
            assert!(f16.contains(&rz11(x, mbits).to_bits()), "rz11({x:e})");
        }
        x *= 1.0007;
    }
}

/// xorshift; rz11-representable texels over the whole range, a quarter of them zero.
fn texels(n: usize, seed: u32, spread: u32) -> Vec<u32> {
    let mut s = seed | 1;
    let mut next = move || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        s
    };
    (0..n)
        .map(|_| {
            if next() % 4 == 0 {
                return 0;
            }
            let mut channel = |mbits: u32| {
                // exponents 0 (denormals) .. 30 (up to 65024), most below 15 + spread
                let e = (next() % (16 + spread)).min(30);
                (e << mbits) | (next() & ((1 << mbits) - 1))
            };
            channel(6) | (channel(6) << 11) | (channel(5) << 22)
        })
        .collect()
}

fn light_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
    size: u32,
    packed: &[u32],
) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test light"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let (bytes, bpp): (Vec<u8>, u32) = if format == wgpu::TextureFormat::Rg11b10Ufloat {
        (bytemuck::cast_slice(packed).to_vec(), 4)
    } else {
        let half = |v: f32| -> u16 {
            let b = v.to_bits();
            if v == 0.0 {
                0
            } else if v < 2f32.powi(-14) {
                (v / 2f32.powi(-24)) as u16
            } else {
                ((((b >> 23) & 0xff) - 112) << 10 | ((b >> 13) & 0x3ff)) as u16
            }
        };
        let mut out = Vec::with_capacity(packed.len() * 8);
        for &p in packed {
            let [r, g, b] = decode_r11g11b10(p);
            for h in [half(r), half(g), half(b), 0x3c00] {
                assert!(bloom_readback::half_to_f32(h) == [r, g, b, 1.0][out.len() / 2 % 4]);
                out.extend_from_slice(&h.to_le_bytes());
            }
        }
        (out, 8)
    };
    queue.write_texture(
        tex.as_image_copy(),
        &bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size * bpp),
            rows_per_image: Some(size),
        },
        tex.size(),
    );
    tex.create_view(&Default::default())
}

/// The shaders wrap the noise's texels with a mask.
#[test]
fn the_noise_wraps_by_its_mask() {
    const SIZE: i32 = 128;
    assert_eq!(
        include_bytes!("../shaders/blue_noise.r8").len(),
        (SIZE * SIZE) as usize
    );
    for t in [
        i32::MIN,
        -SIZE - 1,
        -SIZE,
        -1,
        0,
        1,
        SIZE - 1,
        SIZE,
        1000,
        i32::MAX,
    ] {
        assert_eq!(t & (SIZE - 1), t.rem_euclid(SIZE), "{t}");
    }
}

/// The fog chains' small levels as compute dispatches publish the render passes' texels bit for
/// bit (RG11B10, and the rgba16float fallback), on every native backend with an adapter.
#[test]
fn fog_chain_compute_levels_match_render_passes() {
    let backends = [
        wgpu::Backends::DX12,
        wgpu::Backends::VULKAN,
        wgpu::Backends::METAL,
    ];
    for (backend, without) in backends.into_iter().flat_map(|b| {
        [
            (b, wgpu::Features::empty()),
            (b, wgpu::Features::RG11B10UFLOAT_RENDERABLE),
        ]
    }) {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = backend;
        let Ok(gpu) = pollster::block_on(crate::Gpu::with_features(
            wgpu::Instance::new(desc),
            None,
            crate::gpu::LimitsChoice::SpecDefault,
            without,
        )) else {
            eprintln!("{backend:?}: no adapter, skipped");
            continue;
        };
        let (device, queue) = (&gpu.device, &gpu.queue);
        let format = if device
            .features()
            .contains(wgpu::Features::RG11B10UFLOAT_RENDERABLE)
        {
            wgpu::TextureFormat::Rg11b10Ufloat
        } else {
            wgpu::TextureFormat::Rgba16Float
        };
        let info = gpu.adapter.get_info();
        println!(
            "{:?} {:?}: bloom format {format:?}",
            info.backend, info.name
        );
        let pp = PostPipelines::new(device, format, wgpu::TextureFormat::Rgba8UnormSrgb);
        let (noise, _) = blue_noise(device, queue);
        // the main chain (HD, tent), the mirror's (LD, box); per threshold (render, compute) passes
        let cases = [
            (512, false, [(15, 0), (4, 11), (1, 14)]),
            (256, true, [(13, 0), (2, 11), (1, 12)]),
        ];
        for (size, box_up, passes) in cases {
            for (seed, spread) in [(1, 15), (2, 4), (3, 0)] {
                let light = light_texture(
                    device,
                    queue,
                    format,
                    size,
                    &texels((size * size) as usize, seed * size, spread),
                );
                let mut outputs = Vec::new();
                for (max, (render, compute)) in
                    [0, fog::COMPUTE_MAX, size / 2].into_iter().zip(passes)
                {
                    let published = target(device, "test published", size, size, format);
                    for exposure in [(1000.0, false), (0.5, true)] {
                        let (chain, _) = fog::Blur {
                            light: &light,
                            published: &published,
                            size,
                            box_up,
                            exposure,
                        }
                        .chain(device, queue, &pp, &noise, max);
                        let computed = chain.steps.iter().filter(|s| s.compute).count();
                        assert_eq!(
                            (chain.steps.len() - computed, computed),
                            (render, compute),
                            "size {size} max {max}"
                        );
                        let mut enc = device.create_command_encoder(&Default::default());
                        chain.run(&mut enc, &pp, None);
                        queue.submit(Some(enc.finish()));
                        outputs.push((
                            max,
                            exposure,
                            read_bloom(device, queue, &published, format),
                        ));
                    }
                }
                let lit = outputs[0].2 .2.iter().filter(|t| t[0] > 0.0).count();
                assert!(lit > 0, "size {size} seed {seed}: a black output");
                for (max, exposure, out) in &outputs[2..] {
                    let base = &outputs[if exposure.1 { 1 } else { 0 }].2;
                    let differ = base.2.iter().zip(&out.2).filter(|(a, b)| a != b).count();
                    assert_eq!(
                        differ, 0,
                        "size {size} seed {seed} max {max} exposure {exposure:?}: {differ} texels differ ({lit} lit)"
                    );
                }
            }
        }
    }
}
