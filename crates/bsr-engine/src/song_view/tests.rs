use super::*;
use bsr_game::song_view::SongLayout;
use glam::{Vec3, Vec4};

mod label_quads;
mod lines;
mod spectrogram;

const SIZE: u32 = 256;

/// Top down: world (x, y, z) to view (x, z, y); screen right = x, up = z.
fn view() -> Mat4 {
    Mat4::from_cols(
        Vec4::new(1.0, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0, 0.0),
        Vec4::new(0.0, 1.0, 0.0, 0.0),
        Vec4::W,
    )
}

/// x -10..10 left to right, z 0..20 bottom to top: 12.8 pixels a metre.
fn proj() -> Mat4 {
    Mat4::from_cols(
        Vec4::new(0.1, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 0.1, 0.0, 0.0),
        Vec4::ZERO,
        Vec4::new(0.0, -1.0, 0.5, 1.0),
    )
}

const PX_PER_M: f32 = SIZE as f32 / 20.0;

fn pixel(p: Vec3) -> (f32, f32) {
    let c = proj() * view() * p.extend(1.0);
    (
        (c.x + 1.0) * 0.5 * SIZE as f32,
        (1.0 - c.y) * 0.5 * SIZE as f32,
    )
}

fn linear(v: u8) -> f32 {
    let c = v as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn draw_with(view: &mut SongView, samples: u32) -> Option<Vec<[u8; 4]>> {
    let gpu = pollster::block_on(crate::Gpu::with_limits(
        crate::gpu::instance(),
        None,
        crate::gpu::LimitsChoice::SpecDefault,
    ))
    .ok()?;
    let (device, queue) = (&gpu.device, &gpu.queue);
    let formats = (
        crate::renderer::SCENE_FORMAT,
        wgpu::TextureFormat::Depth32Float,
        samples,
    );
    view.prepare(
        device,
        queue,
        formats,
        self::view(),
        proj(),
        [SIZE, SIZE],
        None,
    );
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
    let resolved = texture(
        "resolved",
        formats.0,
        1,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    let resolved_view = resolved.create_view(&Default::default());
    let msaa = (samples > 1).then(|| {
        texture(
            "msaa",
            formats.0,
            samples,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        )
        .create_view(&Default::default())
    });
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
        let (target, resolve_target, store) = match &msaa {
            Some(m) => (m, Some(&resolved_view), wgpu::StoreOp::Discard),
            None => (&resolved_view, None, wgpu::StoreOp::Store),
        };
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("song view test"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store,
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
        view.encode(&mut pass);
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
    Some(data.as_chunks::<4>().0.to_vec())
}

fn draw(view: &mut SongView) -> Option<Vec<[u8; 4]>> {
    draw_with(view, 4)
}

/// Of the lit pixels (red), as (column, row).
fn centre(px: &[[u8; 4]]) -> Option<(f32, f32)> {
    let (mut sx, mut sy, mut sw) = (0.0, 0.0, 0.0);
    for (i, p) in px.iter().enumerate() {
        let w = p[0] as f32;
        sx += w * ((i as u32 % SIZE) as f32 + 0.5);
        sy += w * ((i as u32 / SIZE) as f32 + 0.5);
        sw += w;
    }
    (sw > 0.0).then(|| (sx / sw, sy / sw))
}

/// The editor's track: a tempo change in the middle, the window turned by 30 degrees after t = 2.
fn track() -> SongLayout {
    SongLayout {
        knots: vec![
            Knot {
                time: 1.0,
                z: 2.0,
                yaw: 0.0,
            },
            Knot {
                time: 2.0,
                z: 8.0,
                yaw: 30.0,
            },
            Knot {
                time: 3.0,
                z: 18.0,
                yaw: 30.0,
            },
        ],
    }
}

/// The game's jump: one slope (15 m/s) from behind the cut plane to the half jump distance.
fn game() -> SongLayout {
    SongLayout {
        knots: vec![
            Knot {
                time: 1.0,
                z: 1.0,
                yaw: 0.0,
            },
            Knot {
                time: 2.2,
                z: 19.0,
                yaw: 0.0,
            },
        ],
    }
}

fn frame(layout: &SongLayout, layers: [bool; LAYERS]) -> SongViewFrame {
    SongViewFrame {
        knots: layout.knots.clone(),
        layers,
        spectrogram: None,
        grid_x: [-1.0, 1.0],
        lanes: 1.0,
        side_alpha: 1.0,
        fade: [0.01, 0.01],
        spectrogram_x: [-1.0, 1.0],
        spectrogram_height: 1.0,
        spectrogram_tilt: 0.0,
        numbers_x: None,
        icons_at: None,
        floor_y: 0.0,
    }
}

fn line(t: f32, x: [f32; 2], width: [f32; 2]) -> SongLine {
    SongLine {
        t0: t,
        t1: t,
        x0: x[0],
        x1: x[1],
        color: [1.0; 4],
        width,
        ..Default::default()
    }
}
