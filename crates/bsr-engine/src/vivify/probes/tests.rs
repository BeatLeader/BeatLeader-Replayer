use super::*;

#[test]
fn cube_faces_follow_the_cube_addressing() {
    let n = 8;
    for face in 0..6 {
        let inv = cube_face_view(face, Vec3::new(3.0, -2.0, 7.0)).inverse();
        for row in 0..n {
            for col in 0..n {
                let (x, y) = (
                    (col as f32 + 0.5) / n as f32 * 2.0 - 1.0,
                    1.0 - (row as f32 + 0.5) / n as f32 * 2.0,
                );
                let d = inv.transform_vector3(Vec3::new(x, y, 1.0));
                let a = d.abs();
                let (f, sc, tc, ma) = if a.x >= a.y && a.x >= a.z {
                    if d.x > 0.0 {
                        (0, -d.z, -d.y, a.x)
                    } else {
                        (1, d.z, -d.y, a.x)
                    }
                } else if a.y >= a.z {
                    if d.y > 0.0 {
                        (2, d.x, d.z, a.y)
                    } else {
                        (3, d.x, -d.z, a.y)
                    }
                } else if d.z > 0.0 {
                    (4, d.x, -d.y, a.z)
                } else {
                    (5, -d.x, -d.y, a.z)
                };
                let (s, t) = ((sc / ma + 1.0) * 0.5, (tc / ma + 1.0) * 0.5);
                assert_eq!(f, face, "face {face} pixel {col},{row}: {d}");
                assert!(
                    (s - (col as f32 + 0.5) / n as f32).abs() < 1e-5
                        && (t - (row as f32 + 0.5) / n as f32).abs() < 1e-5,
                    "face {face} pixel {col},{row}: s {s} t {t}"
                );
            }
        }
    }
}

#[test]
fn probe_choice() {
    let b = |k: usize, c: f32, h: f32, imp: i64| {
        (
            k,
            Vec3::splat(c - h),
            Vec3::splat(c + h),
            imp,
            8.0 * h * h * h,
        )
    };
    let live = [
        b(0, 0.0, 250.0, 32767),
        b(1, 0.0, 50.0, 32767),
        b(2, 100.0, 20.0, 1),
    ];
    assert_eq!(
        pick_probe(Vec3::ZERO, &live),
        Some(1),
        "nested, equal importance: the inner box"
    );
    assert_eq!(
        pick_probe(Vec3::splat(100.0), &live),
        Some(0),
        "the higher importance wins over a smaller box"
    );
    assert_eq!(pick_probe(Vec3::splat(240.0), &live), Some(0));
    assert_eq!(
        pick_probe(Vec3::splat(300.0), &live),
        None,
        "outside every box: the default reflection"
    );
    assert_eq!(
        pick_probe(Vec3::splat(100.0), &[b(2, 100.0, 20.0, 1)]),
        Some(2)
    );
}

/// The cube addressing (D3D / WebGPU): face, column and row coordinates in 0..1.
fn cube_address(d: Vec3) -> (usize, f32, f32) {
    let a = d.abs();
    let (f, sc, tc, ma) = if a.x >= a.y && a.x >= a.z {
        if d.x > 0.0 {
            (0, -d.z, -d.y, a.x)
        } else {
            (1, d.z, -d.y, a.x)
        }
    } else if a.y >= a.z {
        if d.y > 0.0 {
            (2, d.x, d.z, a.y)
        } else {
            (3, d.x, -d.z, a.y)
        }
    } else if d.z > 0.0 {
        (4, d.x, -d.y, a.z)
    } else {
        (5, -d.x, -d.y, a.z)
    };
    (f, (sc / ma + 1.0) * 0.5, (tc / ma + 1.0) * 0.5)
}

#[test]
fn convolution_wgsl_validates() {
    let src = convolve::CONVOLVE_WGSL;
    let module =
        naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
}

#[test]
fn convolution_corners_are_the_cube_addressing() {
    let src = convolve::CONVOLVE_WGSL;
    let body = src
        .split("array<vec3<f32>, 18>(")
        .nth(1)
        .and_then(|s| s.split(");").next())
        .unwrap()
        .replace("vec3<f32>", "");
    let nums: Vec<f32> = body
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap())
        .collect();
    assert_eq!(nums.len(), 54, "{nums:?}");
    let c = |k: usize| Vec3::new(nums[k * 3], nums[k * 3 + 1], nums[k * 3 + 2]);
    let n = 8;
    for face in 0..6 {
        let (c0, c1, c3) = (c(face * 3), c(face * 3 + 1), c(face * 3 + 2));
        for row in 0..n {
            for col in 0..n {
                let (x, y) = ((col as f32 + 0.5) / n as f32, (row as f32 + 0.5) / n as f32);
                let d = c0 + (c1 - c0) * x + (c3 - c0) * y;
                let (f, s, t) = cube_address(d);
                assert_eq!(f, face, "face {face} pixel {col},{row}: {d}");
                assert!(
                    (s - x).abs() < 1e-6 && (t - y).abs() < 1e-6,
                    "face {face} pixel {col},{row}: s {s} t {t}"
                );
            }
        }
    }
}

#[test]
fn convolution_steps_follow_the_game() {
    use convolve::{convolution_steps, remap_level, ConvStep, Source};
    let steps = convolution_steps(128);
    let draws = |blur: bool| {
        steps
            .iter()
            .filter(|s| matches!(s, ConvStep::Draw { blur: b, .. } if *b == blur))
            .count()
    };
    assert_eq!(draws(true), 6 * 7, "mips 1 - 7 blurred from the one above");
    assert_eq!(draws(false), 6 * 7, "mips 1 - 7 remapped");
    let copies: Vec<(usize, u32)> = steps
        .iter()
        .filter_map(|s| match *s {
            ConvStep::Copy { from, mip } => Some((from, mip)),
            _ => None,
        })
        .collect();
    assert_eq!(
        copies,
        vec![(1, 1), (0, 0), (0, 1), (0, 2), (0, 4), (0, 6)],
        "BlurProbeFaces' mip 1 back, then the chain's even mips into the temp"
    );
    for s in &steps {
        if let ConvStep::Draw {
            blur: true,
            target,
            mip,
            source,
            level,
            texel,
            ..
        } = *s
        {
            assert_eq!(level, mip as f32 - 1.0);
            assert_eq!(texel, (1u32 << mip) as f32 / 128.0);
            let odd = mip & 1 == 1;
            assert_eq!(
                (target, source),
                if odd {
                    (1, Source::Probe)
                } else {
                    (0, Source::TempPoint)
                }
            );
        }
    }
    let game = [
        2.0633168, 3.984219, 5.0717735, 5.8513417, 6.414444, 7.0, 7.0,
    ];
    let sixth = f32::from_bits(0x3e2a_aaab);
    let mut at = sixth;
    for (m, want) in game.iter().enumerate() {
        let got = remap_level(128, at, 128 >> (m + 1));
        assert!((got - want).abs() < 2e-6, "mip {}: {got} vs {want}", m + 1);
        at += sixth;
    }
    assert!((remap_level(16, sixth, 8) + 0.9366833).abs() < 2e-6);
    assert_eq!(
        remap_level(256, sixth * 8.0, 1),
        7.0,
        "a 1 x 1 mip takes level 7"
    );
}

fn f16_to_f32(h: u16) -> f32 {
    let (sign, exp, frac) = ((h >> 15) as u32, ((h >> 10) & 31) as u32, (h & 1023) as u32);
    let v = match exp {
        0 => frac as f32 / 1024.0 * 2f32.powi(-14),
        31 => f32::INFINITY,
        e => (1.0 + frac as f32 / 1024.0) * 2f32.powi(e as i32 - 15),
    };
    if sign == 1 {
        -v
    } else {
        v
    }
}

fn convolve_on_gpu(size: u32, faces: [u16; 6]) -> Option<Vec<[Vec<f32>; 6]>> {
    let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(
        crate::gpu::instance(),
        None,
        crate::gpu::LimitsChoice::SpecDefault,
    )) else {
        eprintln!("no adapter: skipped");
        return None;
    };
    let (device, queue) = (&gpu.device, &gpu.queue);
    let format = wgpu::TextureFormat::Rgba16Float;
    let mips = convolve::probe_mips(size);
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("probe"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 6,
        },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (f, &v) in faces.iter().enumerate() {
        let texels: Vec<u16> = (0..size * size).flat_map(|_| [v, v, v, 0x3c00]).collect();
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: f as u32,
                },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&texels),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size * 8),
                rows_per_image: Some(size),
            },
            wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
        );
    }
    let cube = tex.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::Cube),
        ..Default::default()
    });
    let mut conv = convolve::Convolution::new(device);
    conv.ensure_pipelines(device, format);
    let chain = convolve::build_chain(device, queue, &conv, (&tex, &cube), size, format);
    let mut enc = device.create_command_encoder(&Default::default());
    convolve::encode_chain(&mut enc, &conv, &chain, &tex, size, format);
    let row = |m: u32| ((size >> m).max(1) * 8).div_ceil(256) * 256;
    let at: Vec<u64> = (0..mips)
        .scan(0u64, |o, m| {
            let here = *o;
            *o += (row(m) * (size >> m).max(1) * 6) as u64;
            Some(here)
        })
        .collect();
    let total = at[mips as usize - 1] + (row(mips - 1) * 6) as u64;
    let read = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: total,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    for m in 0..mips {
        let s = (size >> m).max(1);
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: m,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &read,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: at[m as usize],
                    bytes_per_row: Some(row(m)),
                    rows_per_image: Some(s),
                },
            },
            wgpu::Extent3d {
                width: s,
                height: s,
                depth_or_array_layers: 6,
            },
        );
    }
    queue.submit(Some(enc.finish()));
    read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = read.slice(..).get_mapped_range().unwrap().to_vec();
    let words: &[u16] = bytemuck::cast_slice(&data);
    let out = (0..mips)
        .map(|m| {
            let s = (size >> m).max(1) as usize;
            let r = row(m) as usize / 2;
            std::array::from_fn(|f| {
                let base = at[m as usize] as usize / 2 + f * r * s;
                (0..s * s)
                    .map(|k| f16_to_f32(words[base + (k / s) * r + (k % s) * 4]))
                    .collect()
            })
        })
        .collect();
    Some(out)
}

#[test]
fn convolution_keeps_a_constant_cube() {
    let Some(mips) = convolve_on_gpu(16, [0x3800; 6]) else {
        return;
    };
    assert_eq!(mips.len(), 5);
    for (m, faces) in mips.iter().enumerate() {
        for (f, texels) in faces.iter().enumerate() {
            for v in texels {
                assert!((v - 0.5).abs() < 1e-3, "mip {m} face {f}: {v}");
            }
        }
    }
}

#[test]
fn convolution_blurs_across_faces() {
    let Some(mips) = convolve_on_gpu(32, [0x3c00, 0, 0, 0, 0, 0]) else {
        return;
    };
    let mean = |m: usize, f: usize| mips[m][f].iter().sum::<f32>() / mips[m][f].len() as f32;
    for m in 1..mips.len() {
        let (px, nx, side) = (mean(m, 0), mean(m, 1), [2, 3, 4, 5].map(|f| mean(m, f)));
        assert!(
            px > side[0] && side[0] > nx,
            "mip {m}: +X {px} sides {side:?} -X {nx}"
        );
        for s in side {
            assert!(
                (s - side[0]).abs() < 2e-3,
                "mip {m}: the four sides alike {side:?}"
            );
        }
    }
    let centre = mips[1][0][8 * 16 + 8];
    assert!((centre - 1.0).abs() < 1e-3, "+X mip 1's centre: {centre}");
    let edge = mips[2][2][4 * 8 + 7];
    assert!(
        edge > 0.0,
        "+Y's column next to +X takes some of it: {edge}"
    );
}
