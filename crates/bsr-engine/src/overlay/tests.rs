use super::*;

const SIZE: u32 = 64;

fn draw(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    atlas: (u32, u32, Vec<u8>),
    quads: Vec<HudQuad>,
) -> Vec<[u8; 4]> {
    let mut overlay = Overlay::default();
    overlay.set_atlas(atlas.0, atlas.1, atlas.2);
    overlay.hud = quads;
    render(device, queue, overlay, false, Mat4::IDENTITY, Vec3::ZERO)
}

fn render(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mut overlay: Overlay,
    trails: bool,
    view_proj: Mat4,
    eye: Vec3,
) -> Vec<[u8; 4]> {
    let samples = 4;
    let formats = (
        crate::renderer::SCENE_FORMAT,
        wgpu::TextureFormat::Depth32Float,
        samples,
    );
    overlay.prepare(device, queue, formats, view_proj, eye, [SIZE, SIZE]);
    let texture = |label, format, samples, usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let msaa = texture(
        "msaa",
        formats.0,
        samples,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
    )
    .create_view(&Default::default());
    let resolved = texture(
        "resolved",
        formats.0,
        1,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    let resolved_view = resolved.create_view(&Default::default());
    let depth = texture(
        "depth",
        formats.1,
        samples,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
    )
    .create_view(&Default::default());
    let row = SIZE * 4;
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (row * SIZE) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("overlay test"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &msaa,
                depth_slice: None,
                resolve_target: Some(&resolved_view),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        if trails {
            overlay.encode_trails(&mut pass);
        } else {
            overlay.encode_hud(&mut pass);
        }
    }
    enc.copy_texture_to_buffer(
        resolved.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(SIZE),
            },
        },
        resolved.size(),
    );
    queue.submit(Some(enc.finish()));
    let slice = buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = slice.get_mapped_range().expect("mapped");
    data.chunks_exact(4)
        .map(|p| [p[0], p[1], p[2], p[3]])
        .collect()
}

fn quad(x0: f32, y0: f32, x1: f32, y1: f32, kind: f32, rect: [f32; 4]) -> HudQuad {
    HudQuad {
        origin: [x0, y0, 0.5, kind],
        u: [x1 - x0, 0.0, 0.0, 1.0],
        v: [0.0, y1 - y0, 0.0, 0.0],
        uv: rect.map(|t| t / 12.0),
        color: [1.0, 1.0, 1.0, 1.0],
        color2: [0.0; 4],
        params: [0.0; 4],
    }
}

#[test]
fn score_quads_draw_in_glowing_and_plain_runs() {
    let plain = quad(0.0, 0.0, 1.0, 1.0, 0.0, [0.0; 4]);
    let glowing = HudQuad {
        v: [0.0, 1.0, 0.0, 1.0],
        ..plain
    };
    assert_eq!(
        quad_runs(&[plain, glowing, glowing, plain]),
        [(0, 1, false), (1, 3, true), (3, 4, false)]
    );
    assert!(quad_runs(&[]).is_empty());
}

fn atlas(inner: [u8; 4], outer: [u8; 4]) -> (u32, u32, Vec<u8>) {
    let px = (0..144)
        .flat_map(|i| {
            if (4..8).contains(&(i % 12)) && (4..8).contains(&(i / 12)) {
                inner
            } else {
                outer
            }
        })
        .collect();
    (12, 12, px)
}

/// At a quad's edges the MSAA samples and derivative helpers interpolate a uv past the
/// rectangle, where bilinear filtering would read the neighbour.
#[test]
fn quads_sample_their_own_atlas_rectangle() {
    let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(
        crate::gpu::instance(),
        None,
        crate::gpu::LimitsChoice::SpecDefault,
    )) else {
        eprintln!("no adapter: skipped");
        return;
    };
    let (device, queue) = (&gpu.device, &gpu.queue);
    let rect = [4.0, 4.0, 8.0, 8.0];
    let placements: Vec<(f32, f32)> = (0..6)
        .map(|k| (-0.83 + k as f32 * 0.29, 0.79 - k as f32 * 0.27))
        .collect();
    let quads = |kind: f32, rect: [f32; 4]| {
        placements
            .iter()
            .map(|&(x, y)| quad(x, y, x + 0.3217, y - 0.3217, kind, rect))
            .collect::<Vec<_>>()
    };
    let lit = |px: &[[u8; 4]]| px.iter().filter(|p| p[0] > 0).count();
    let msdf = draw(
        device,
        queue,
        atlas([255; 4], [0, 0, 0, 0]),
        quads(0.0, rect),
    );
    assert_eq!(
        lit(&msdf),
        0,
        "MSDF glyph: pixels lit by the ring around its cell"
    );
    let sprite = draw(
        device,
        queue,
        atlas([0, 0, 0, 0], [255; 4]),
        quads(4.0, rect),
    );
    assert_eq!(
        lit(&sprite),
        0,
        "sprite: pixels lit by the ring around its rectangle"
    );
    let control = draw(
        device,
        queue,
        atlas([0, 0, 0, 255], [255; 4]),
        quads(0.0, rect),
    );
    let n = lit(&control);
    assert!(
        (6 * 100..=6 * 144).contains(&n),
        "the inside cells drew {n} pixels"
    );
}

fn strip() -> Vec<TrailVertex> {
    let rows = 16;
    let row = |i: usize, u: f32| TrailVertex {
        position: [-0.9, -0.8 + 1.6 * i as f32 / rows as f32, 0.5],
        data: [1.0, 0.0, 0.0, 0.0],
        uv: [u, 1.0],
    };
    (0..rows)
        .flat_map(|i| {
            [
                row(i, 0.0),
                row(i, 1.0),
                row(i + 1, 0.0),
                row(i, 1.0),
                row(i + 1, 1.0),
                row(i + 1, 0.0),
            ]
        })
        .collect()
}

#[test]
fn trails_follow_each_blade_length() {
    let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(
        crate::gpu::instance(),
        None,
        crate::gpu::LimitsChoice::SpecDefault,
    )) else {
        eprintln!("no adapter: skipped");
        return;
    };
    let (device, queue) = (&gpu.device, &gpu.queue);
    let tip_x = |length: f32| -0.9 + length;
    let draw = |kinds: [u32; 2], tip: bool, blades: [f32; 2], view_proj: Mat4| {
        let mut overlay = Overlay::default();
        overlay.trails = strip();
        overlay.trail_split = overlay.trails.len();
        overlay.trails.extend(strip());
        let style = TrailStyle {
            kinds,
            cover: 1.0,
            tip,
            blades,
        };
        overlay.trail_style = Some((style, [[1.0; 4]; 2], [0.0; 4], [0.0; 4]));
        let eye = Vec3::new(0.0, 0.0, -100.0);
        let px = render(device, queue, overlay, true, view_proj, eye);
        px[(SIZE / 2 * SIZE) as usize..][..SIZE as usize]
            .iter()
            .enumerate()
            .filter(|(_, p)| p[0] > 0)
            .map(|(x, _)| x)
            .collect::<Vec<_>>()
    };
    let column = |x: f32| ((x + 1.0) / 2.0 * SIZE as f32) as usize;
    const TIP: u32 = TrailStyle::TIP_ONLY;
    for length in [1.0, 1.5] {
        for (kinds, blades) in [([0, TIP], [length, 1.0]), ([TIP, 0], [1.0, length])] {
            let lit = draw(kinds, false, blades, Mat4::IDENTITY);
            let (reach, want) = (*lit.last().expect("lit"), column(tip_x(length)));
            assert!(
                reach + 2 >= want && reach <= want + 1,
                "{kinds:?} length {length}: lit to column {reach}, the tip at {want}"
            );
        }
        let zoom = Mat4::from_scale(Vec3::new(8.0, 1.0, 1.0))
            * Mat4::from_translation(Vec3::new(-tip_x(length), 0.0, 0.0));
        for blades in [[length, 1.0], [1.0, length]] {
            let lit = draw([TIP; 2], true, blades, zoom);
            assert!(
                !lit.is_empty() && lit.iter().all(|x| x.abs_diff(32) <= 5),
                "tip trail, blades {blades:?}: lit {lit:?}"
            );
        }
    }
    let zoom = Mat4::from_scale(Vec3::new(8.0, 1.0, 1.0))
        * Mat4::from_translation(Vec3::new(-tip_x(1.5), 0.0, 0.0));
    assert_eq!(draw([TIP; 2], true, [1.0; 2], zoom), Vec::<usize>::new());
}
