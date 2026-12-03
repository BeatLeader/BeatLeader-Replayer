//! Headless render: `bsr-native --out frame.png [--w 1280 --h 720 --time 0.5] [--pack env.bsenv(.gz)]`.
//!
//! Replay frames: `bsr-native --replay <bsor> --map <zip> --time <song s> [--pack <env>] [--objects <bsobj(.gz)>]
//! [--pose x,y,z,yawDeg,pitchDeg] [--fov <vertical deg>] [--freeze-frames N] --out shot.png` draws the replay at a song
//! time in the map's own environment (BeatLeader's replayer's choice) from the replay's head pose, unless `--pose` pins
//! one (the pcref harness' capturePose). `--freeze-frames N` emulates a pcref capture freeze, not normal viewing.
//! `--default-limits`: the WebGPU specification's default limits instead of the adapter's.

use bsr_engine::objects::colors::ObjectColors;
use bsr_engine::{gpu, Gpu, Renderer};
use glam::{EulerRot, Quat, Vec3};
use std::path::{Path, PathBuf};

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

/// Sorts `v`: (mean, p99, max).
fn summary(v: &mut [f64]) -> (f64, f64, f64) {
    v.sort_by(f64::total_cmp);
    (v.iter().sum::<f64>() / v.len().max(1) as f64, v[v.len() * 99 / 100], *v.last().unwrap())
}

fn read_maybe_gz(path: &Path) -> Vec<u8> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut raw = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw).unwrap_or_else(|e| panic!("gunzip {}: {e}", path.display()));
        return raw;
    }
    bytes
}

struct ReplayScene {
    game: bsr_game::Game,
    /// EnvironmentInfoSO name.
    environment: String,
    map: bsr_format::LoadedMap,
    /// The cut debris reads the recorded cut infos.
    notes: Vec<bsr_format::bsor::NoteEvent>,
    /// For Vivify's version-dependent behaviours.
    game_version: String,
}

fn load_replay(replay_path: &Path, map_path: &Path, freeze: Option<(f32, u32)>) -> ReplayScene {
    let replay = bsr_format::bsor::decode(&std::fs::read(replay_path).expect("replay")).expect("bsor");
    let files = bsr_format::MapFiles::from_entries(bsr_format::zip::read_zip(&std::fs::read(map_path).expect("map zip")).expect("zip"));
    let map = files.load(&replay.info.mode, &replay.info.difficulty).expect("map").expect("complete map");
    let options = bsr_game::Options {
        harness_freeze: freeze.map(|(time, frames)| bsr_game::HarnessFreeze { time, frames, rewound: false }),
        ..bsr_game::Options::default()
    };
    let level = bsr_game::Level::new(&map, &replay, &options);
    // the difficulty's environment, else the info's
    let environment = map
        .difficulty
        .environment_name_idx
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| map.info.environment_names.get(i).cloned())
        .unwrap_or_else(|| map.info.environment_name.clone());
    println!(
        "replay {} ({} {} {}), {} notes, {} walls, {} arcs, environment {environment}",
        replay.info.song_name,
        replay.info.mode,
        replay.info.difficulty,
        replay.info.modifiers,
        level.notes.len(),
        level.obstacles.len(),
        level.arcs.len()
    );
    ReplayScene { game: bsr_game::Game::new(level), environment, map, notes: replay.notes, game_version: replay.info.game_version }
}

/// The environment's scheme, the beatmap's own when it overrides notes, SongCore's per-difficulty colors.
fn object_colors(pack: &bsr_pack::Pack, map: &bsr_format::LoadedMap) -> ObjectColors {
    use bsr_game::lights::scheme::{beatmap_scheme, songcore_colors};
    // CustomJSONData ReadAsColor: an absent component is 0
    let game = |c: &bsr_format::info::SchemeColor| [c.r, c.g, c.b, c.a.unwrap_or(0.0)];
    let beatmap = beatmap_scheme(&map.info, &map.difficulty).filter(|b| b.override_notes).map(|b| [game(&b.saber_a), game(&b.saber_b), game(&b.obstacles)]);
    let sc = songcore_colors(&map.info, &map.difficulty);
    ObjectColors::from_environment(&pack.env_data["lighting"]["colorScheme"]).with_overrides(beatmap, [sc.color_left, sc.color_right, sc.obstacle])
}

/// `--no-env`: nothing but the objects on black, in the game's default color scheme.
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
    let freeze_frames: Option<u32> = arg(&args, "--freeze-frames").map(|v| v.parse().expect("--freeze-frames"));

    let scene = match (arg(&args, "--replay"), arg(&args, "--map")) {
        (Some(r), Some(m)) => Some(load_replay(Path::new(&r), Path::new(&m), freeze_frames.map(|n| (time, n)))),
        (None, None) => None,
        _ => panic!("--replay and --map go together"),
    };

    let limits = if flag(&args, "--default-limits") { gpu::LimitsChoice::SpecDefault } else { gpu::LimitsChoice::Adapter };
    let gpu = pollster::block_on(Gpu::with_limits(gpu::instance(), None, limits)).expect("gpu");
    println!("adapter: {:?}, limits {limits:?}", gpu.adapter.get_info());
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = Renderer::new(&gpu.device, &gpu.queue, format);
    renderer.debug_probe_bake = arg(&args, "--probe-bake").map(|v| v.parse().expect("--probe-bake"));
    let no_env = flag(&args, "--no-env");
    let pack_path = arg(&args, "--pack").map(PathBuf::from).or_else(|| {
        if no_env {
            return Some(PathBuf::from("<empty>"));
        }
        let scene = scene.as_ref()?;
        let scenes: serde_json::Value = serde_json::from_slice(&std::fs::read("web/envs/scenes.json").ok()?).ok()?;
        let stem = scenes[&scene.environment].as_str()?;
        Some(PathBuf::from(format!("web/envs/{stem}.bsenv.gz")))
    });
    if let Some(pack) = &pack_path {
        let bytes = if no_env { empty_pack() } else { read_maybe_gz(pack) };
        let t0 = std::time::Instant::now();
        let stats = renderer.load_env(&gpu.device, &gpu.queue, &bytes).expect("load pack");
        println!("loaded {} in {:.1} ms: {stats:?}", pack.display(), t0.elapsed().as_secs_f64() * 1000.0);
        println!("frame group binds per frame: {:?}", renderer.frame_binds());
        if let Some(scene) = &scene {
            let p = bsr_pack::Pack::read(&bytes).expect("pack");
            let colors = object_colors(&p, &scene.map);
            println!("object colors {colors:?}");
            renderer.objects.set_colors(colors);
            // EnvironmentSceneSetup: _TrackLaneYPosition -100 for EnvironmentSizeData.TrackLaneType.None, else 0
            let lane = &p.env_data["lighting"]["environmentSizeData"]["trackLaneType"];
            renderer.objects.track_lane_y = if lane.as_i64() == Some(0) { -100.0 } else { 0.0 };
        }
    }

    if let Some(mut scene) = scene {
        let objects = PathBuf::from(arg(&args, "--objects").unwrap_or_else(|| "web/objects.bsobj.gz".into()));
        let t0 = std::time::Instant::now();
        let stats = renderer.objects.load_assets(&gpu.device, &gpu.queue, &read_maybe_gz(&objects)).expect("objects asset");
        println!("loaded {} in {:.1} ms: {stats:?}", objects.display(), t0.elapsed().as_secs_f64() * 1000.0);
        let t0 = std::time::Instant::now();
        renderer.objects.set_level(scene.game.level());
        let level_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let t0 = std::time::Instant::now();
        if !flag(&args, "--no-debris") {
            renderer.objects.set_cut_infos(scene.game.level(), &scene.notes);
        }
        renderer.objects.show_trails = !flag(&args, "--no-trails");
        if !flag(&args, "--no-vivify") {
            let zip = std::fs::read(arg(&args, "--map").unwrap()).expect("map zip");
            let files = bsr_format::MapFiles::from_entries(bsr_format::zip::read_zip(&zip).expect("zip"));
            let t0 = std::time::Instant::now();
            // every pipeline created during the load, else each at the first frame showing it
            let prime_all = flag(&args, "--vivify-prime-all");
            if let Some(v) = bsr_engine::vivify::attach(&gpu.device, &gpu.queue, &renderer, &files, &scene.map, arg(&args, "--vivify-shaders").as_deref(), Some(scene.game_version.as_str()).filter(|v: &&str| !v.is_empty()), prime_all) {
                println!("vivify: {} ({:.0} ms, load {})", v.report, t0.elapsed().as_secs_f64() * 1000.0, v.load_report);
                for l in v.log.iter().take(30) {
                    println!("  vivify: {l}");
                }
                renderer.set_vivify(Some(v));
            }
        }
        println!("objects set_level {level_ms:.1} ms (spawn flashes + trails), set_cut_infos {:.1} ms (debris)", t0.elapsed().as_secs_f64() * 1000.0);
        let mut fs = bsr_game::FrameState::default();
        if let Some(fps) = arg(&args, "--effects-bench").map(|v| v.parse::<f64>().expect("--effects-bench <fps>")) {
            // CPU cost of the cut debris and the saber trails alone, the fastest of three sweeps per frame
            let level = scene.game.level();
            let debris = bsr_game::debris::NoteDebrisSpawner::new(level, &scene.notes, None);
            let trails = bsr_game::saber_trail::SaberTrails::new(level);
            let end = level.replay.times.last().copied().unwrap_or(0.0) as f64;
            let n = (end * fps) as usize;
            let (mut d_us, mut t_us) = (vec![f64::INFINITY; n], vec![f64::INFINITY; n]);
            let (mut states, mut rows, mut live) = (Vec::new(), Vec::new(), 0usize);
            for _ in 0..3 {
                live = 0;
                for i in 0..n {
                    let t = i as f64 / fps;
                    let t0 = std::time::Instant::now();
                    debris.frame(t as f32, &mut states);
                    d_us[i] = d_us[i].min(t0.elapsed().as_secs_f64() * 1e6);
                    live += states.len();
                    let pose = level.replay.pose_at(t as f32, bsr_game::Tracked::Left).unwrap_or_default();
                    let t0 = std::time::Instant::now();
                    trails.frame(0, t as f32, pose, None, glam::Vec4::ONE, &mut rows);
                    let pose = level.replay.pose_at(t as f32, bsr_game::Tracked::Right).unwrap_or_default();
                    trails.frame(1, t as f32, pose, None, glam::Vec4::ONE, &mut rows);
                    t_us[i] = t_us[i].min(t0.elapsed().as_secs_f64() * 1e6);
                }
            }
            let (dm, d99, dmax) = summary(&mut d_us);
            let (tm, t99, tmax) = summary(&mut t_us);
            println!("effects bench {n} frames: debris {} cuts, {:.1} live halves/frame, frame mean {dm:.2} us p99 {d99:.2} max {dmax:.1}; trails (both) mean {tm:.2} us p99 {t99:.2} max {tmax:.1}", debris.cuts().count(), live as f64 / n as f64);
        }
        if let Some(fps) = arg(&args, "--vivify-bench").map(|v| v.parse::<f64>().expect("--vivify-bench <fps>")) {
            // the whole frame's CPU at 960 x 540 (the GPU waited for outside the timing), per frame the fastest of
            // `--sweeps` sweeps; the Vivify parts' means
            let sweeps: usize = arg(&args, "--sweeps").map_or(2, |v| v.parse().expect("--sweeps <n>"));
            let (bw, bh) = (960u32, 540u32);
            let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("bench"),
                size: wgpu::Extent3d { width: bw, height: bh, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let tv = tex.create_view(&Default::default());
            let end = scene.game.level().replay.times.last().copied().unwrap_or(0.0) as f64;
            let n = (end * fps) as usize;
            let mut cpu = vec![f64::INFINITY; n];
            let mut parts: Vec<(&'static str, f64)> = Vec::new();
            for s in 0..sweeps {
                for (i, c) in cpu.iter_mut().enumerate() {
                    let t = i as f64 / fps;
                    let t0 = std::time::Instant::now();
                    scene.game.frame(t, &mut fs);
                    renderer.objects.update(&gpu.device, &gpu.queue, scene.game.level(), &fs);
                    if let Some(v) = renderer.vivify.as_mut() {
                        v.set_tracks(scene.game.level(), scene.game.track_frame(), t as f32);
                    }
                    renderer.camera.position = fs.head.position;
                    renderer.camera.rotation = fs.head.rotation;
                    renderer.render(&gpu.device, &gpu.queue, &tv, bw, bh, t as f32);
                    let ms = t0.elapsed().as_secs_f64() * 1000.0;
                    *c = c.min(ms);
                    if s == 0 {
                        if let (true, Some(v)) = (ms > 40.0, &renderer.vivify) {
                            println!("  slow frame {t:.2} s: {ms:.1} ms; vivify {}", v.frame_cost_report());
                        }
                        if let Some(v) = &renderer.vivify {
                            for (name, ms) in &v.frame_cost {
                                match parts.iter_mut().find(|p| p.0 == *name) {
                                    Some(p) => p.1 += ms,
                                    None => parts.push((name, *ms)),
                                }
                            }
                        }
                    }
                    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
                }
            }
            let mut sorted = cpu.clone();
            sorted.sort_by(f64::total_cmp);
            let q = |p: f64| sorted[((p * n as f64) as usize).min(n.saturating_sub(1))];
            println!("vivify bench {n} frames at {fps} fps, the fastest of {sweeps} sweeps: mean {:.2} ms, p50 {:.2}, p95 {:.2}, p99 {:.2}, max {:.2}", cpu.iter().sum::<f64>() / n.max(1) as f64, q(0.5), q(0.95), q(0.99), q(1.0));
            let mut worst: Vec<(usize, f64)> = cpu.iter().copied().enumerate().collect();
            worst.sort_by(|a, b| b.1.total_cmp(&a.1));
            for (i, ms) in worst.iter().take(6) {
                println!("  worst: {:.2} s {ms:.2} ms", *i as f64 / fps);
            }
            let parts: Vec<String> = parts.iter().map(|(name, ms)| format!("{name} {:.3}", ms / n.max(1) as f64)).collect();
            println!("  vivify parts, mean ms per frame: {}", parts.join(", "));
        }
        if let Some(fps) = arg(&args, "--bench").map(|v| v.parse::<f64>().expect("--bench <fps>")) {
            // CPU cost of bsr-game's frame and the objects' update (submitted every frame to flush the staged writes)
            let end = scene.game.level().replay.times.last().copied().unwrap_or(0.0) as f64;
            let (mut game_us, mut update_us, mut bytes) = (Vec::new(), Vec::new(), 0usize);
            let mut t = 0.0;
            while t < end {
                let t0 = std::time::Instant::now();
                scene.game.frame(t, &mut fs);
                game_us.push(t0.elapsed().as_secs_f64() * 1e6);
                let t0 = std::time::Instant::now();
                renderer.objects.update(&gpu.device, &gpu.queue, scene.game.level(), &fs);
                update_us.push(t0.elapsed().as_secs_f64() * 1e6);
                bytes += renderer.objects.stats.upload_bytes;
                gpu.queue.submit(None);
                t += 1.0 / fps;
            }
            let n = game_us.len();
            let worst = update_us.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(i, v)| (i as f64 / fps, *v)).unwrap_or_default();
            println!("bench: slowest objects.update at song time {:.2} ({:.0} us)", worst.0, worst.1);
            let (gm, g99, gmax) = summary(&mut game_us);
            let (um, u99, umax) = summary(&mut update_us);
            println!("bench {n} frames: game.frame mean {gm:.1} us p99 {g99:.1} max {gmax:.0}; objects.update mean {um:.1} us p99 {u99:.1} max {umax:.0}; upload {:.1} KB/frame", bytes as f64 / n as f64 / 1024.0);
        }
        let t0 = std::time::Instant::now();
        scene.game.frame(time as f64, &mut fs);
        let game_us = t0.elapsed().as_secs_f64() * 1e6;
        let t0 = std::time::Instant::now();
        renderer.objects.update(&gpu.device, &gpu.queue, scene.game.level(), &fs);
        let update_us = t0.elapsed().as_secs_f64() * 1e6;
        if let Some(v) = renderer.vivify.as_mut() {
            v.set_tracks(scene.game.level(), scene.game.track_frame(), time as f32);
        }
        println!("song time {time}: game.frame {game_us:.0} us, objects.update {update_us:.0} us, {:?}", renderer.objects.stats);
        println!("head {:?}", fs.head);
        match arg(&args, "--pose") {
            Some(p) => {
                let v: Vec<f32> = p.split(',').map(|x| x.trim().parse().expect("--pose x,y,z,yaw,pitch")).collect();
                renderer.camera.position = Vec3::new(v[0], v[1], v[2]);
                // Unity Euler(pitch, yaw, 0): Ry · Rx
                renderer.camera.rotation = Quat::from_euler(EulerRot::YXZ, v[3].to_radians(), v[4].to_radians(), 0.0);
            }
            None => {
                renderer.camera.position = fs.head.position;
                renderer.camera.rotation = fs.head.rotation;
            }
        }
    }
    if let Some(fov) = arg(&args, "--fov") {
        renderer.camera.fov_y = fov.parse().expect("--fov");
    }

    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    renderer.render(&gpu.device, &gpu.queue, &view, width, height, time);

    // rows padded to 256 bytes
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
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(height) },
        },
        texture.size(),
    );
    gpu.queue.submit(Some(encoder.finish()));
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
    let data = slice.get_mapped_range().expect("mapped range");
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let start = (y * row) as usize;
        pixels.extend_from_slice(&data[start..start + (width * 4) as usize]);
    }
    if flag(&args, "--alpha-out") {
        // the bloom mask as a grey image next to the shot
        let mask: Vec<u8> = pixels.chunks_exact(4).flat_map(|p| [p[3], p[3], p[3], 255]).collect();
        let path = out.replace(".png", ".alpha.png");
        image::save_buffer(&path, &mask, width, height, image::ExtendedColorType::Rgba8).expect("png");
        println!("wrote {path}");
    }
    // the frame's alpha is the game's bloom mask, not coverage: shots are opaque
    for a in pixels.iter_mut().skip(3).step_by(4) {
        *a = 255;
    }
    image::save_buffer(&out, &pixels, width, height, image::ExtendedColorType::Rgba8).expect("png");
    println!("wrote {out}");
}
