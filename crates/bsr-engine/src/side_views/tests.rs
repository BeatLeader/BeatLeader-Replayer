use super::*;

fn ndc(c: &ViewCamera, p: Vec3) -> Vec3 {
    let v = c.proj * c.view * p.extend(1.0);
    v.truncate() / v.w
}

#[test]
fn views_sit_where_master_puts_them() {
    let mut s = SideViews::default();
    for (i, v) in [SideView::BACK, SideView::RIGHT, SideView::TOP]
        .into_iter()
        .enumerate()
    {
        s.set(i, SideView { enabled: true, ..v });
    }
    // 1920 x 1080: width / 4 = 480, height 480 / 1.333 = 360
    assert_eq!(s.camera(0, 1920, 1080).unwrap().rect, [1440, 720, 480, 360]);
    assert_eq!(s.camera(1, 1920, 1080).unwrap().rect, [1440, 0, 480, 360]);
    assert_eq!(s.camera(2, 1920, 1080).unwrap().rect, [0, 720, 480, 360]);
    let back = s.camera(0, 1920, 1080).unwrap();
    let head = ndc(&back, Vec3::new(0.0, 1.4, 0.0));
    assert!(head.x.abs() < 1e-5 && head.y.abs() < 1e-5 && head.z > 0.0 && head.z < 1.0);
    assert!(ndc(&back, Vec3::new(0.5, 1.4, 0.0)).x > 0.0);
    assert!((ndc(&back, Vec3::new(1.4, 1.4, 0.0)).x - 1.0).abs() < 1e-5);
    assert!(ndc(&back, Vec3::new(0.0, 1.4, 21.0)).z.abs() < 1e-4);
    let right = s.camera(1, 1920, 1080).unwrap();
    assert!(ndc(&right, Vec3::new(0.0, 1.4, 1.0)).x > 0.0);
    let top = s.camera(2, 1920, 1080).unwrap();
    assert!(ndc(&top, Vec3::new(0.0, 0.0, 1.0)).y > 0.0);
    assert!(ndc(&top, Vec3::new(1.0, 0.0, 0.0)).x > 0.0);
    // 1080 x 1.333 = 1439.6 wide, centred
    s.fullscreen = Some(0);
    assert_eq!(s.main_rect(1920, 1080), Some([0, 0, 480, 270]));
    let full = s.camera(0, 1920, 1080).unwrap();
    assert_eq!(full.rect, [240, 0, 1440, 1080]);
    assert!((ndc(&full, Vec3::new(1.4, 1.4, 0.0)).x - 1.0).abs() < 1e-3);
    assert_eq!(s.order(), [0, 1, 2]);
    let tall = s.camera(0, 1000, 1600).unwrap();
    assert_eq!(tall.rect, [0, 425, 1000, 750]);
    let cut = s.camera(0, 1000, 900).unwrap();
    assert_eq!((cut.rect[0], cut.rect[2]), (0, 1000));
    // the canvas width shows 1000 / 1199.7 of the frustum
    assert!((ndc(&cut, Vec3::new(1.4 * 1000.0 / 1199.7, 1.4, 0.0)).x - 1.0).abs() < 1e-3);
    s.fullscreen = Some(2);
    assert_eq!(s.camera(0, 1920, 1080).unwrap().rect, [1440, 720, 480, 360]);
    assert_eq!(s.order(), [2, 0, 1]);
    s.set(2, SideView::TOP);
    assert!(s.main_rect(1920, 1080).is_none() && s.fullscreen_view().is_none());
    s.set(1, SideView::RIGHT);
    assert!(s.camera(1, 1920, 1080).is_none() && !s.views[1].is_some());
}

#[test]
fn pan_moves_each_view_along_its_screen() {
    let mut s = SideViews::default();
    for (i, v) in [SideView::BACK, SideView::RIGHT, SideView::TOP]
        .into_iter()
        .enumerate()
    {
        s.set(i, SideView { enabled: true, ..v });
    }
    let still: Vec<Mat4> = (0..3)
        .map(|i| s.camera(i, 1920, 1080).unwrap().view)
        .collect();
    for (i, v) in [SideView::BACK, SideView::RIGHT, SideView::TOP]
        .into_iter()
        .enumerate()
    {
        s.set(
            i,
            SideView {
                enabled: true,
                pan: [0.0, 0.0],
                ..v
            },
        );
        assert_eq!(s.camera(i, 1920, 1080).unwrap().view, still[i]);
    }
    s.set(
        0,
        SideView {
            enabled: true,
            pan: [0.5, 0.3],
            ..SideView::BACK
        },
    );
    let c = ndc(&s.camera(0, 1920, 1080).unwrap(), Vec3::new(0.5, 1.7, 0.0));
    assert!(c.x.abs() < 1e-5 && c.y.abs() < 1e-5);
    s.set(
        1,
        SideView {
            enabled: true,
            pan: [1.0, -0.4],
            ..SideView::RIGHT
        },
    );
    let c = ndc(&s.camera(1, 1920, 1080).unwrap(), Vec3::new(0.0, 1.0, 1.0));
    assert!(c.x.abs() < 1e-5 && c.y.abs() < 1e-5);
    s.set(
        2,
        SideView {
            enabled: true,
            pan: [-0.6, 2.0],
            ..SideView::TOP
        },
    );
    let top = s.camera(2, 1920, 1080).unwrap();
    let c = ndc(&top, Vec3::new(-0.6, 0.0, 2.0));
    assert!(c.x.abs() < 1e-5 && c.y.abs() < 1e-5);
    assert_eq!(top.rect, [0, 720, 480, 360]);
}

#[test]
fn backward_is_each_views_axis_toward_the_camera() {
    let mut s = SideViews::default();
    for (i, v) in [SideView::BACK, SideView::RIGHT, SideView::TOP]
        .into_iter()
        .enumerate()
    {
        s.set(
            i,
            SideView {
                enabled: true,
                pan: [0.3, -0.2],
                ..v
            },
        );
    }
    for (i, want) in [Vec3::NEG_Z, Vec3::X, Vec3::Y].into_iter().enumerate() {
        let c = s.camera(i, 1920, 1080).unwrap();
        assert!(
            (c.backward() - want).length() < 1e-5,
            "view {i}: {:?}",
            c.backward()
        );
        let p = Vec3::new(0.2, 1.1, 0.5);
        let (a, b) = (ndc(&c, p), ndc(&c, p + want * 0.7));
        assert!((a.x - b.x).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5 && b.z > a.z);
    }
}

fn packs() -> Option<(Vec<u8>, Vec<u8>)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let gz = |p: std::path::PathBuf| -> Option<Vec<u8>> {
        let bytes = std::fs::read(p).ok()?;
        let mut raw = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw).ok()?;
        Some(raw)
    };
    Some((
        gz(root.join("web/objects.bsobj.gz"))?,
        gz(root.join("web/envs/bigmirror.bsenv.gz"))?,
    ))
}

/// Skipped without an adapter or the packs (web/envs, web/objects.bsobj.gz).
#[test]
fn side_views_render_at_the_default_limits() {
    use std::sync::{Arc, Mutex};
    let Some((objects, pack)) = packs() else {
        eprintln!("no packs: skipped");
        return;
    };
    let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(
        crate::gpu::instance(),
        None,
        crate::gpu::LimitsChoice::SpecDefault,
    )) else {
        eprintln!("no adapter: skipped");
        return;
    };
    let errors: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = errors.clone();
    gpu.device
        .on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            sink.lock().unwrap().push(e.to_string())
        }));
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut r = crate::Renderer::new(&gpu.device, &gpu.queue, format);
    r.objects
        .load_assets(&gpu.device, &gpu.queue, &objects)
        .expect("objects");
    for (i, v) in [SideView::BACK, SideView::RIGHT, SideView::TOP]
        .into_iter()
        .enumerate()
    {
        r.side_views.set(i, SideView { enabled: true, ..v });
    }
    r.load_env(&gpu.device, &gpu.queue, &pack)
        .expect("bigmirror");
    let (w, h) = (192, 108);
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test target"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let mut frames = 0;
    for samples in [4, 1] {
        r.set_samples(&gpu.device, samples);
        for post in [true, false] {
            r.set_post_process(post);
            for full in [None, Some(0), Some(2)] {
                r.side_views.fullscreen = full;
                r.render(&gpu.device, &gpu.queue, &view, w, h, 10.0);
                let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
                frames += 1;
            }
        }
    }
    let errors = errors.lock().unwrap();
    assert!(
        errors.is_empty(),
        "{} validation errors, the first: {}",
        errors.len(),
        errors[0]
    );
    eprintln!("{frames} frames with the side views");
}

/// `cargo test --release -p bsr-engine composite_cost -- --ignored --nocapture`
#[test]
#[ignore]
fn composite_cost() {
    // its own device: crate::Gpu doesn't request timestamp queries
    let instance = crate::gpu::instance();
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    })) else {
        eprintln!("no adapter: skipped");
        return;
    };
    if !adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
        eprintln!("no timestamp queries: skipped");
        return;
    }
    let features = wgpu::Features::TIMESTAMP_QUERY
        | (adapter.features() & wgpu::Features::DEPTH32FLOAT_STENCIL8);
    let Ok((device, queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("composite cost"),
        required_features: features,
        ..Default::default()
    })) else {
        eprintln!("no device: skipped");
        return;
    };
    let (device, queue) = (&device, &queue);
    println!("{:?}", adapter.get_info());
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let depth = if device
        .features()
        .contains(wgpu::Features::DEPTH32FLOAT_STENCIL8)
    {
        wgpu::TextureFormat::Depth32FloatStencil8
    } else {
        wgpu::TextureFormat::Depth24PlusStencil8
    };
    let out = device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("canvas"),
            size: wgpu::Extent3d {
                width: 1920,
                height: 1080,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default());
    let n = 200u32;
    let bytes = 2 * n as u64 * 8;
    let qs = device.create_query_set(&wgpu::QuerySetDescriptor {
        label: Some("composite cost"),
        ty: wgpu::QueryType::Timestamp,
        count: 2 * n,
    });
    let resolve = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: bytes,
        usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let mut s = SideViews::default();
    for samples in [4, 1] {
        s.targets(
            device,
            0,
            [1440, 1080],
            samples,
            crate::renderer::SCENE_FORMAT,
            depth,
            format,
        );
        for (name, glow) in [
            ("plain", false),
            ("glow", true),
            ("plain", false),
            ("glow", true),
        ] {
            let read = device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: bytes,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut enc = device.create_command_encoder(&Default::default());
            let (c, t) = (
                s.composite.as_ref().unwrap(),
                s.targets[0].as_ref().unwrap(),
            );
            for k in 0..n {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("composite cost"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &out,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
                        query_set: &qs,
                        beginning_of_pass_write_index: Some(2 * k),
                        end_of_pass_write_index: Some(2 * k + 1),
                    }),
                    ..Default::default()
                });
                pass.set_viewport(240.0, 0.0, 1440.0, 1080.0, 0.0, 1.0);
                pass.set_pipeline(if glow { &c.glow } else { &c.pipeline });
                pass.set_bind_group(0, &t.group, &[]);
                pass.draw(0..3, 0..1);
            }
            enc.resolve_query_set(&qs, 0..2 * n, &resolve, 0);
            enc.copy_buffer_to_buffer(&resolve, 0, &read, 0, bytes);
            queue.submit(Some(enc.finish()));
            read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            let ticks: Vec<u64> =
                bytemuck::cast_slice(&read.slice(..).get_mapped_range().expect("mapped")).to_vec();
            let period = queue.get_timestamp_period() as f64;
            let mut ms: Vec<f64> = (0..n as usize)
                .map(|k| ticks[2 * k + 1].saturating_sub(ticks[2 * k]) as f64 * period / 1e6)
                .collect();
            ms.sort_by(|a, b| a.total_cmp(b));
            let q = |f: f64| ms[((ms.len() - 1) as f64 * f) as usize];
            println!(
                "{samples}x MSAA, {name}: median {:.4} ms, p10 {:.4}, p90 {:.4}",
                q(0.5),
                q(0.1),
                q(0.9)
            );
        }
    }
}

#[test]
fn the_free_view_covers_the_canvas_around_its_target() {
    let mut s = SideViews::default();
    s.set(
        0,
        SideView {
            enabled: true,
            ..SideView::BACK
        },
    );
    let front = FreeView {
        target: Vec3::new(0.3, 1.2, 1.0),
        yaw: 0.0,
        pitch: 0.0,
        half_height: 0.5,
        depth: 2.0,
        objects_only: true,
    };
    s.free = Some(front);
    assert_eq!(
        (s.order(), s.fullscreen_view()),
        (vec![FREE_VIEW], Some(FREE_VIEW))
    );
    let camera = s.camera(FREE_VIEW, 1920, 1080).unwrap();
    assert_eq!(camera.rect, [0, 0, 1920, 1080]);
    assert!(ndc(&camera, front.target).truncate().length() < 1e-5);
    assert!((ndc(&camera, front.target + Vec3::Y * 0.5).y - 1.0).abs() < 1e-5);
    assert!((ndc(&camera, front.target + Vec3::X * 0.25).x * 1920.0 / 1080.0 - 0.5).abs() < 1e-4);
    // reversed Z: the slab reaches as far behind the target as in front of it
    assert!(ndc(&camera, front.target - Vec3::Z * 1.99).z > 0.99);
    assert!(ndc(&camera, front.target + Vec3::Z * 1.99).z < 0.01);

    s.free = Some(FreeView {
        pitch: 90.0,
        ..front
    });
    let top = s.camera(FREE_VIEW, 1000, 1000).unwrap();
    assert!(
        ndc(&top, front.target + Vec3::Z * 0.1).y > 0.0
            && ndc(&top, front.target + Vec3::X * 0.1).x > 0.0
    );
    s.free = Some(FreeView { yaw: 90.0, ..front });
    let right = s.camera(FREE_VIEW, 1000, 1000).unwrap();
    assert!(ndc(&right, front.target - Vec3::Z * 0.1).x > 0.0);
    s.free = None;
    assert_eq!(s.order(), [0, 1, 2]);
}
