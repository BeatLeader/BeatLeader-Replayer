//! bsr-native --out frame.png [--w 1280 --h 720 --time 0.5] [--pack env.bsenv(.gz)] [--replay
//! <bsor> --map <zip> [--objects <bsobj(.gz)>] [--pose x,y,z,yawDeg,pitchDeg] [--fov <deg>]
//! [--freeze-frames N]] [--default-limits]

mod bench;
mod scene;

use bsr_engine::{gpu, Gpu, Renderer};
use glam::{EulerRot, Quat, Vec3};
use scene::{load_replay, object_colors};
use std::path::{Path, PathBuf};

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn read_maybe_gz(path: &Path) -> Vec<u8> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut raw = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw)
            .unwrap_or_else(|e| panic!("gunzip {}: {e}", path.display()));
        return raw;
    }
    bytes
}

fn empty_pack() -> Vec<u8> {
    use bsr_pack::tag;
    let mut w = bsr_pack::Writer::default();
    w.json(tag::META, &serde_json::json!({"env": "empty", "scene": null, "source": "bsr-native --no-env", "vertex_count": 1, "index_count": 2}));
    w.json(tag::NODES, &serde_json::json!([]));
    w.json(tag::MESHES, &serde_json::json!([]));
    w.json(tag::MATERIALS, &serde_json::json!([]));
    w.json(tag::TEXTURES, &serde_json::json!([]));
    w.json(tag::ENV_DATA, &serde_json::json!({}));
    // one vertex and two indices: the renderer binds the buffers even without draws
    w.raw(tag::VERTICES, vec![0; bsr_pack::VERTEX_STRIDE]);
    w.raw(tag::INDICES, vec![0; 4]);
    w.raw(tag::TEXELS, vec![0; 4]);
    w.finish()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = arg(&args, "--out").unwrap_or_else(|| "frame.png".into());
    let width: u32 = arg(&args, "--w").map_or(1280, |v| v.parse().expect("--w"));
    let height: u32 = arg(&args, "--h").map_or(720, |v| v.parse().expect("--h"));
    let time: f32 = arg(&args, "--time").map_or(0.5, |v| v.parse().expect("--time"));
    let freeze_frames: Option<u32> =
        arg(&args, "--freeze-frames").map(|v| v.parse().expect("--freeze-frames"));

    let scene = match (arg(&args, "--replay"), arg(&args, "--map")) {
        (Some(r), Some(m)) => Some(load_replay(
            Path::new(&r),
            Path::new(&m),
            freeze_frames.map(|n| (time, n)),
        )),
        (None, None) => None,
        _ => panic!("--replay and --map go together"),
    };

    let limits = if flag(&args, "--default-limits") {
        gpu::LimitsChoice::SpecDefault
    } else {
        gpu::LimitsChoice::Adapter
    };
    let gpu = pollster::block_on(Gpu::with_limits(gpu::instance(), None, limits)).expect("gpu");
    println!("adapter: {:?}, limits {limits:?}", gpu.adapter.get_info());
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = Renderer::new(&gpu.device, &gpu.queue, format);
    renderer.debug_probe_bake =
        arg(&args, "--probe-bake").map(|v| v.parse().expect("--probe-bake"));
    let no_env = flag(&args, "--no-env");
    let pack_path = arg(&args, "--pack").map(PathBuf::from).or_else(|| {
        if no_env {
            return Some(PathBuf::from("<empty>"));
        }
        let scene = scene.as_ref()?;
        let scenes: serde_json::Value =
            serde_json::from_slice(&std::fs::read("web/envs/scenes.json").ok()?).ok()?;
        let stem = scenes[&scene.environment].as_str()?;
        Some(PathBuf::from(format!("web/envs/{stem}.bsenv.gz")))
    });
    if let Some(pack) = &pack_path {
        let bytes = if no_env {
            empty_pack()
        } else {
            read_maybe_gz(pack)
        };
        let t0 = std::time::Instant::now();
        let stats = renderer
            .load_env(&gpu.device, &gpu.queue, &bytes)
            .expect("load pack");
        println!(
            "loaded {} in {:.1} ms: {stats:?}",
            pack.display(),
            t0.elapsed().as_secs_f64() * 1000.0
        );
        println!("frame group binds per frame: {:?}", renderer.frame_binds());
        if let Some(scene) = &scene {
            let p = bsr_pack::Pack::read(&bytes).expect("pack");
            let colors = object_colors(&p, &scene.map);
            println!("object colors {colors:?}");
            renderer.objects.set_colors(colors);
            // EnvironmentSceneSetup: _TrackLaneYPosition -100 for
            // EnvironmentSizeData.TrackLaneType.None, else 0
            let lane = &p.env_data["lighting"]["environmentSizeData"]["trackLaneType"];
            renderer.objects.track_lane_y = if lane.as_i64() == Some(0) {
                -100.0
            } else {
                0.0
            };
        }
    }

    if let Some(mut scene) = scene {
        let objects =
            PathBuf::from(arg(&args, "--objects").unwrap_or_else(|| "web/objects.bsobj.gz".into()));
        let t0 = std::time::Instant::now();
        let stats = renderer
            .objects
            .load_assets(&gpu.device, &gpu.queue, &read_maybe_gz(&objects))
            .expect("objects asset");
        println!(
            "loaded {} in {:.1} ms: {stats:?}",
            objects.display(),
            t0.elapsed().as_secs_f64() * 1000.0
        );
        let t0 = std::time::Instant::now();
        renderer.objects.set_level(scene.game.level());
        let level_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let t0 = std::time::Instant::now();
        if !flag(&args, "--no-debris") {
            renderer
                .objects
                .set_cut_infos(scene.game.level(), &scene.notes);
        }
        renderer.objects.show_trails = !flag(&args, "--no-trails");
        if !flag(&args, "--no-vivify") {
            let zip = std::fs::read(arg(&args, "--map").unwrap()).expect("map zip");
            let files =
                bsr_format::MapFiles::from_entries(bsr_format::zip::read_zip(&zip).expect("zip"));
            let t0 = std::time::Instant::now();
            let prime_all = flag(&args, "--vivify-prime-all");
            if let Some(v) = bsr_engine::vivify::attach(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &files,
                &scene.map,
                arg(&args, "--vivify-shaders").as_deref(),
                Some(scene.game_version.as_str()).filter(|v: &&str| !v.is_empty()),
                prime_all,
            ) {
                println!(
                    "vivify: {} ({:.0} ms, load {})",
                    v.report,
                    t0.elapsed().as_secs_f64() * 1000.0,
                    v.load_report
                );
                for l in v.log.iter().take(30) {
                    println!("  vivify: {l}");
                }
                renderer.set_vivify(Some(v));
            }
        }
        println!("objects set_level {level_ms:.1} ms (spawn flashes + trails), set_cut_infos {:.1} ms (debris)", t0.elapsed().as_secs_f64() * 1000.0);
        let mut frame = bsr_game::FrameState::default();
        if let Some(fps) =
            arg(&args, "--effects-bench").map(|v| v.parse::<f64>().expect("--effects-bench <fps>"))
        {
            bench::effects(&scene, fps);
        }
        if let Some(fps) =
            arg(&args, "--vivify-bench").map(|v| v.parse::<f64>().expect("--vivify-bench <fps>"))
        {
            let sweeps: usize =
                arg(&args, "--sweeps").map_or(2, |v| v.parse().expect("--sweeps <n>"));
            bench::vivify(
                &mut scene,
                &mut renderer,
                &gpu,
                format,
                &mut frame,
                fps,
                sweeps,
            );
        }
        if let Some(fps) = arg(&args, "--bench").map(|v| v.parse::<f64>().expect("--bench <fps>")) {
            bench::frames(&mut scene, &mut renderer, &gpu, &mut frame, fps);
        }
        let t0 = std::time::Instant::now();
        scene.game.frame(time as f64, &mut frame);
        let game_us = t0.elapsed().as_secs_f64() * 1e6;
        let t0 = std::time::Instant::now();
        renderer
            .objects
            .update(&gpu.device, &gpu.queue, scene.game.level(), &frame);
        let update_us = t0.elapsed().as_secs_f64() * 1e6;
        if let Some(v) = renderer.vivify.as_mut() {
            v.set_tracks(scene.game.level(), scene.game.track_frame(), time as f32);
        }
        println!(
            "song time {time}: game.frame {game_us:.0} us, objects.update {update_us:.0} us, {:?}",
            renderer.objects.stats
        );
        println!("head {:?}", frame.head);
        match arg(&args, "--pose") {
            Some(p) => {
                let v: Vec<f32> = p
                    .split(',')
                    .map(|x| x.trim().parse().expect("--pose x,y,z,yaw,pitch"))
                    .collect();
                renderer.camera.position = Vec3::new(v[0], v[1], v[2]);
                // Unity Euler(pitch, yaw, 0): Ry · Rx
                renderer.camera.rotation =
                    Quat::from_euler(EulerRot::YXZ, v[3].to_radians(), v[4].to_radians(), 0.0);
            }
            None => {
                renderer.camera.position = frame.head.position;
                renderer.camera.rotation = frame.head.rotation;
            }
        }
    }
    if let Some(fov) = arg(&args, "--fov") {
        renderer.camera.fov_y = fov.parse().expect("--fov");
    }

    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    renderer.render(&gpu.device, &gpu.queue, &view, width, height, time);

    let row = (width * 4).div_ceil(256) * 256;
    let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(height),
            },
        },
        texture.size(),
    );
    gpu.queue.submit(Some(encoder.finish()));
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
    let data = slice.get_mapped_range().expect("mapped range");
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let start = (y * row) as usize;
        pixels.extend_from_slice(&data[start..start + (width * 4) as usize]);
    }
    if flag(&args, "--alpha-out") {
        let mask: Vec<u8> = pixels
            .chunks_exact(4)
            .flat_map(|p| [p[3], p[3], p[3], 255])
            .collect();
        let path = out.replace(".png", ".alpha.png");
        image::save_buffer(&path, &mask, width, height, image::ExtendedColorType::Rgba8)
            .expect("png");
        println!("wrote {path}");
    }
    // the frame's alpha is the game's bloom mask, not coverage: shots are opaque
    for a in pixels.iter_mut().skip(3).step_by(4) {
        *a = 255;
    }
    image::save_buffer(
        &out,
        &pixels,
        width,
        height,
        image::ExtendedColorType::Rgba8,
    )
    .expect("png");
    println!("wrote {out}");
}
