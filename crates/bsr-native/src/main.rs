//! bsr-native --out frame.png [--w 1280 --h 720 --time 0.5] [--pack env.bsenv(.gz)] [--replay
//! <bsor> --map <zip> [--objects <bsobj(.gz)>] [--pose x,y,z,yawDeg,pitchDeg] [--fov <deg>]
//! [--freeze-frames N]] [--default-limits]

mod bench;
mod cli;
mod scene;

use bsr_engine::{gpu, Gpu, Renderer};
use cli::Options;
use glam::{EulerRot, Quat, Vec3};
use scene::{load_replay, object_colors};
use std::path::{Path, PathBuf};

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
    let options = Options::from_args(std::env::args());
    let (out, width, height, time) = (&options.out, options.width, options.height, options.time);

    let scene = match (&options.replay, &options.map) {
        (Some(replay), Some(map)) => Some(load_replay(
            replay,
            map,
            options.freeze_frames.map(|n| (time, n)),
        )),
        _ => None,
    };

    let limits = if options.default_limits {
        gpu::LimitsChoice::SpecDefault
    } else {
        gpu::LimitsChoice::Adapter
    };
    let gpu = pollster::block_on(Gpu::with_limits(gpu::instance(), None, limits)).expect("gpu");
    println!("adapter: {:?}, limits {limits:?}", gpu.adapter.get_info());
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = Renderer::new(&gpu.device, &gpu.queue, format);
    renderer.debug_probe_bake = options.probe_bake;
    let no_env = options.no_env;
    let pack_path = options.pack.clone().or_else(|| {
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
        let objects = &options.objects;
        let t0 = std::time::Instant::now();
        let stats = renderer
            .objects
            .load_assets(&gpu.device, &gpu.queue, &read_maybe_gz(objects))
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
        if !options.no_debris {
            renderer
                .objects
                .set_cut_infos(scene.game.level(), &scene.notes);
        }
        renderer.objects.viewer.trails = [if options.no_trails {
            bsr_engine::viewer::HandTrail::None
        } else {
            bsr_engine::viewer::HandTrail::Bright
        }; 2];
        if !options.no_vivify {
            let zip = std::fs::read(options.map.as_ref().unwrap()).expect("map zip");
            let files =
                bsr_format::MapFiles::from_entries(bsr_format::zip::read_zip(&zip).expect("zip"));
            let t0 = std::time::Instant::now();
            if let Some(v) = bsr_engine::vivify::attach(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &files,
                &scene.map,
                options.vivify_shaders.as_deref(),
                Some(scene.game_version.as_str()).filter(|v: &&str| !v.is_empty()),
                options.vivify_prime_all,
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
        if let Some(fps) = options.effects_bench {
            bench::effects(&scene, fps);
        }
        if let Some(fps) = options.vivify_bench {
            bench::vivify(
                &mut scene,
                &mut renderer,
                &gpu,
                format,
                &mut frame,
                fps,
                options.sweeps,
            );
        }
        if let Some(fps) = options.bench {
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
            v.set_tracks(scene.game.level(), scene.game.track_frame(), time);
        }
        println!(
            "song time {time}: game.frame {game_us:.0} us, objects.update {update_us:.0} us, {:?}",
            renderer.objects.stats
        );
        println!("head {:?}", frame.head);
        match options.pose {
            Some([x, y, z, yaw, pitch]) => {
                renderer.camera.position = Vec3::new(x, y, z);
                // Unity Euler(pitch, yaw, 0): Ry · Rx
                renderer.camera.rotation =
                    Quat::from_euler(EulerRot::YXZ, yaw.to_radians(), pitch.to_radians(), 0.0);
            }
            None => {
                renderer.camera.position = frame.head.position;
                renderer.camera.rotation = frame.head.rotation;
            }
        }
    }
    if let Some(fov) = options.fov {
        renderer.camera.fov_y = fov;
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
    if options.alpha_out {
        let mask: Vec<u8> = pixels
            .as_chunks::<4>()
            .0
            .iter()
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
    image::save_buffer(out, &pixels, width, height, image::ExtendedColorType::Rgba8).expect("png");
    println!("wrote {out}");
}
