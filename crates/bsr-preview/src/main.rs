//! Usage: `USAGE`. Prints one JSON line; exit codes: 0 done, 1 failed, 2 bad arguments, 3 a preset
//! it can't show (an unknown root type, or not a Saber for `--swing`).

mod animation;
mod framing;
mod options;
mod preset;
mod readback;
mod scene;
mod swing;

use bsr_engine::backdrop::Backdrop;
use bsr_engine::objects::colors::ObjectColors;
use bsr_engine::{gpu, Camera, Gpu, Renderer};
use framing::{Sweep, View};
use options::{parse, Center, Options, USAGE};
use readback::{color_target, downsample, read_rgba, settle};
use scene::{Kind, Scene};
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

/// The same cover's background with the saber and its effects filled in from around them. The
/// website's preset cards subtract it as drawn (beatleader-website src/utils/presetGlow.js, a grid
/// measured from stills): changing it or how the backdrop is drawn needs that grid measured again.
const BACKGROUND: &[u8] = include_bytes!("../assets/background.png");
const LIGHT_LAYERS: [[f32; 4]; 4] = [[1.0, 1.0, 1.0, 0.0]; 4];
const STILL_SECONDS: f32 = 0.3;
const FIRST_COVERAGE: f32 = 6.0;
const TURN_PROBES: u32 = 6;

enum Failure {
    Unsupported(String),
    Other(String),
}

impl From<String> for Failure {
    fn from(e: String) -> Failure {
        Failure::Other(e)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let options = match parse(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("bsr-preview: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Unsupported(e)) => {
            eprintln!("bsr-preview: {e}");
            ExitCode::from(3)
        }
        Err(Failure::Other(e)) => {
            eprintln!("bsr-preview: {e}");
            ExitCode::from(1)
        }
    }
}

fn run(o: &Options) -> Result<(), Failure> {
    let start = Instant::now();
    let bytes = std::fs::read(&o.preset).map_err(|e| format!("{}: {e}", o.preset.display()))?;
    let file = preset::read(bytes).map_err(Failure::Unsupported)?;
    if o.swing && file.main != preset::SABER {
        return Err(Failure::Unsupported(format!(
            "--swing: a Saber preset only, not {}",
            preset::root_name(file.main)
        )));
    }
    let kind = Kind::of(&file);
    // the module draws no controller or menu pointer: the preset on the saber's anchor stands in
    let equipped = if kind == Kind::Hand && file.main != preset::SABER {
        preset::on_saber_anchor(&file)?
    } else {
        file.bytes.clone()
    };

    let gpu = pollster::block_on(Gpu::new(gpu::instance(), None)).map_err(|e| e.to_string())?;
    let adapter = gpu.adapter.get_info();
    let (device, queue) = (&gpu.device, &gpu.queue);
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = Renderer::new(device, queue, format);
    renderer.load_env(device, queue, &empty_pack())?;
    // the frame's blue-noise dither offset: fixed, so the still background stays the same pixels
    // from frame to frame
    renderer.random_value = Some(0.25);
    renderer.set_samples(device, o.samples);
    let objects = match &o.objects {
        Some(p) => {
            let raw = read_maybe_gz(p)?;
            renderer
                .objects
                .load_assets(device, queue, &raw)
                .map_err(|e| format!("{}: {e}", p.display()))?;
            true
        }
        None => false,
    };
    renderer.objects.hidden_objects =
        bsr_engine::objects::hidden::SABERS | bsr_engine::objects::hidden::HEADSET;
    let colors = ObjectColors::default();
    let scheme = [colors.saber_a, colors.saber_b];
    let frame_dt = o.delay as f32 / 100.0;
    let step = frame_dt / o.substeps as f32;
    let mut scene = Scene::new(kind, o.hand, scheme, step)?;
    match (&scene.level, objects) {
        (Some(level), true) => renderer.objects.set_level(level),
        (Some(_), false) => eprintln!("bsr-preview: warning: no --objects: the game's note parts don't show beside the preset's"),
        _ => {}
    }
    let init_ms = ms(start);

    let t = Instant::now();
    let bridge = bsr_engine::ext::LibraryBridge::open(&o.module)
        .map_err(|e| format!("{}: {e}", o.module.display()))?;
    renderer
        .set_ext(device, queue, Some(Box::new(bridge)))
        .map_err(|e| format!("{}: {e}", o.module.display()))?;
    if let Some(x) = renderer.ext.as_mut() {
        x.sync_pipelines = true;
        // PresetRenderer: TargetFps = RoundToInt(1 / Time.captureDeltaTime)
        x.target_fps = (1.0 / step).round_ties_even() as i32;
    }
    renderer.ext_eye = bsr_ext::Eye::Desktop;
    renderer.ext_game = bsr_ext::GameState {
        multiplier: 1,
        energy: 0.5,
        ..Default::default()
    };
    let info = bsr_ext::ReplayInfo {
        blobs: Vec::new(),
        bpm: vec![[0.0, 120.0]],
        note_jump_duration: 1.0,
        song_duration: 600.0,
        last_note_time: 0.0,
        modifiers: "",
        scheme,
        fpfc: false,
    };
    renderer.ext_send(device, queue, &bsr_ext::Message::Replay(info));
    let name = o
        .preset
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
    renderer.ext_send(
        device,
        queue,
        &bsr_ext::Message::Asset {
            key: 1,
            name: &name,
            data: &equipped,
        },
    );
    let slot = kind.slot(o.hand as u8);
    renderer.ext_send(
        device,
        queue,
        &bsr_ext::Message::Equip {
            slot,
            asset: 1,
            settings: bsr_ext::GroupSettings::default(),
        },
    );
    module_failure(&renderer)?;
    let module_ms = ms(t);
    if o.swing {
        return swing::run(
            o,
            swing::Ready {
                gpu: &gpu,
                renderer: &mut renderer,
                scene: &mut scene,
                file: &file,
                start,
                init_ms,
                module_ms,
            },
        );
    }

    let (w, h) = (o.width * o.supersample, o.height * o.supersample);
    let target = color_target(device, w, h, format);
    let view = target.create_view(&Default::default());
    let substeps = o.substeps;

    let t = Instant::now();
    let still = (STILL_SECONDS / frame_dt).round().max(1.0) as u32 * substeps;
    for k in (0..=still).step_by(substeps as usize) {
        renderer.objects.ext_frame = Some(scene.input(k, LIGHT_LAYERS));
        renderer.ext_advance(device, queue, w, h);
    }
    settle(&gpu);
    module_failure(&renderer)?;
    let still_ms = ms(t);
    let t = Instant::now();

    let probe = color_target(device, framing::PROBE_SIZE, framing::PROBE_SIZE, format);
    renderer.set_backdrop(Some(Backdrop::new(device, queue, &[0, 0, 0, 255], 1, 1)));
    let mut probes = 0;
    let mut pair_ms = Vec::new();
    let sweep = framing::measure(
        scene.reference_point(),
        FIRST_COVERAGE,
        |center, coverage| {
            probes += 2;
            let t = Instant::now();
            let pair = probe_pair(
                &mut renderer,
                &gpu,
                &scene,
                objects,
                still,
                &probe,
                center,
                coverage,
                framing::points,
            );
            pair_ms.push(ms(t));
            pair
        },
    );
    let (sweep, rest_top) = sweep.unzip();
    let empty = sweep.is_none();
    if empty {
        eprintln!("bsr-preview: warning: nothing drawn at frame 0's placement");
    }
    let reference = scene.reference_point();
    let rest = sweep.unwrap_or(Sweep {
        axis: reference,
        radius: 0.5,
        y: [reference.y - 0.25, reference.y + 0.25],
    });
    let elevation = o.elevation.unwrap_or(kind.elevation());
    let aspect = o.width as f32 / o.height as f32;
    let subject = match (o.center, empty) {
        (Center::Frame0, false) => {
            let near = framing::frame(&rest, None, elevation, o.fov, aspect, o.margin, o.zoom);
            let wide = Camera {
                fov_y: (2.0 * ((o.fov * 0.5).to_radians().tan() * o.zoom.max(1.0) * 1.5).atan())
                    .to_degrees()
                    .min(150.0),
                ..near
            };
            let (pw, ph) = (
                framing::PROBE_SIZE,
                (framing::PROBE_SIZE as f32 / aspect)
                    .round()
                    .clamp(16.0, 1024.0) as u32,
            );
            let target = color_target(device, pw, ph, format);
            renderer.camera = wide;
            draw_step(
                &mut renderer,
                &gpu,
                &scene,
                objects,
                still,
                &target.create_view(&Default::default()),
                pw,
                ph,
            );
            probes += 1;
            let depth = (rest.axis - near.position).dot(near.rotation * glam::Vec3::Z);
            let seen = read_rgba(&gpu, &target, pw, ph);
            framing::image_bounds(&seen, pw, ph)
                .map(|b| framing::Subject::seen(&wide, pw as f32 / ph as f32, b, depth))
        }
        _ => None,
    };
    let own = rest;
    let rest = match (&subject, &rest_top) {
        (Some(s), Some(top)) => rest.about(framing::pivot(&rest, s, elevation, top), top),
        _ => rest,
    };
    let place = |sweep: &Sweep| {
        framing::frame(
            sweep,
            subject.as_ref(),
            elevation,
            o.fov,
            aspect,
            o.margin,
            o.zoom,
        )
    };
    let mut camera = place(&own);
    let probe_ms = ms(t);

    let t = Instant::now();
    let loop_steps = o.frames * substeps;
    let loops = (o.warmup / (frame_dt * o.frames as f32)).round().max(1.0) as u32;
    let first = still + loops * loop_steps;
    scene.set_turn(
        rest.axis,
        std::f32::consts::TAU * o.turns / loop_steps as f32,
        still,
        first,
    );
    let turning: Vec<u32> = match kind {
        Kind::Platform => Vec::new(),
        _ if empty => Vec::new(),
        _ => (0..TURN_PROBES)
            .map(|m| first - loop_steps + (2 * m + 1) * o.frames / (2 * TURN_PROBES) * substeps)
            .filter(|&k| k > still)
            .collect(),
    };
    let mut sweep = rest;
    for k in (still + substeps..first).step_by(substeps as usize) {
        renderer.camera = scene.orbit(camera, k);
        renderer.objects.ext_frame = Some(scene.input(k, LIGHT_LAYERS));
        renderer.ext_advance(device, queue, w, h);
        if turning.contains(&k) {
            probes += 2 * sweep.widen(&rest, |center, coverage| {
                probe_pair(
                    &mut renderer,
                    &gpu,
                    &scene,
                    objects,
                    k,
                    &probe,
                    center,
                    coverage,
                    framing::solid_points,
                )
            });
        }
    }
    camera = place(&Sweep {
        radius: own.radius + (sweep.radius - rest.radius),
        y: sweep.y,
        ..own
    });
    settle(&gpu);
    module_failure(&renderer)?;
    let warmup_ms = ms(t);

    renderer.set_backdrop(Some(backdrop(o, &gpu)?));

    let t = Instant::now();
    let mut frames = Vec::with_capacity(o.frames as usize);
    let mut frame_ms = Vec::with_capacity(o.frames as usize);
    if o.still {
        // frame 0's placement at rest again: the jump back in time starts the module's trails,
        // particles and physics over
        for k in (0..still).step_by(substeps as usize) {
            renderer.objects.ext_frame = Some(scene.input(k, LIGHT_LAYERS));
            renderer.ext_advance(device, queue, w, h);
        }
        renderer.camera = scene.orbit(camera, still);
        draw_step(&mut renderer, &gpu, &scene, objects, still, &view, w, h);
        let rgba = read_rgba(&gpu, &target, w, h);
        frames.push(if o.supersample > 1 {
            downsample(&rgba, w, h, o.supersample)
        } else {
            rgba
        });
        frame_ms.push(ms(t));
    }
    for i in (0..o.frames).filter(|_| !o.still) {
        let tf = Instant::now();
        for s in 1..=substeps {
            let k = first - substeps + i * substeps + s;
            renderer.camera = scene.orbit(camera, k);
            if s < substeps {
                renderer.objects.ext_frame = Some(scene.input(k, LIGHT_LAYERS));
                renderer.ext_advance(device, queue, w, h);
            } else {
                draw_step(&mut renderer, &gpu, &scene, objects, k, &view, w, h);
            }
        }
        let rgba = read_rgba(&gpu, &target, w, h);
        frames.push(if o.supersample > 1 {
            downsample(&rgba, w, h, o.supersample)
        } else {
            rgba
        });
        frame_ms.push(ms(tf));
    }
    module_failure(&renderer)?;
    if kind == Kind::Hand && !renderer.objects.ext_hide.sabers[o.hand] {
        eprintln!(
            "bsr-preview: warning: the module draws nothing on the saber's anchor for this preset"
        );
    }
    if let Some(x) = &renderer.ext {
        for e in &x.errors {
            eprintln!("bsr-preview: module: {e}");
        }
    }
    let frames_ms = ms(t);

    let t = Instant::now();
    if let Some(dir) = &o.png_dir {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for (i, f) in frames.iter().enumerate() {
            let p = dir.join(format!("frame-{i:03}.png"));
            image::save_buffer(&p, f, o.width, o.height, image::ExtendedColorType::Rgba8)
                .map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    let bytes = if o.still {
        write_png(&o.out, &frames[0], o.width, o.height)?
    } else {
        animation::encode(&o.out, &frames, o.width, o.height, o.delay, o.dither)?
    };
    let encode_ms = ms(t);
    let round = |v: f32| (v * 1000.0).round() / 1000.0;
    let report = serde_json::json!({
        "kind": kind.name(),
        "root": preset::root_name(file.main),
        "filled": file.filled.iter().map(|&r| preset::root_name(r)).collect::<Vec<_>>(),
        "empty": empty,
        "adapter": adapter.name,
        "backend": format!("{:?}", adapter.backend),
        "still": o.still,
        "frames": frames.len(),
        "bytes": bytes,
        "sweep": { "axis": sweep.axis.to_array().map(round), "radius": round(sweep.radius), "y": sweep.y.map(round), "rest": { "radius": round(rest.radius), "y": rest.y.map(round) }, "probes": probes },
        "camera": { "position": camera.position.to_array().map(round), "elevation": elevation, "fov": o.fov, "zoom": o.zoom, "center": if subject.is_some() { "frame0" } else { "sweep" } },
        "ms": { "init": init_ms, "module": module_ms, "still": still_ms, "probe": probe_ms, "probe_pairs": pair_ms, "warmup": warmup_ms, "frames": frames_ms, "encode": encode_ms, "total": ms(start) },
        "frame_ms": frame_ms,
    });
    println!("{report}");
    Ok(())
}

fn backdrop(o: &Options, gpu: &Gpu) -> Result<Backdrop, String> {
    let background = match &o.background {
        Some(p) => image::open(p).map_err(|e| format!("{}: {e}", p.display()))?,
        None => image::load_from_memory(BACKGROUND).map_err(|e| format!("background: {e}"))?,
    };
    let background = image::imageops::resize(
        &background.to_rgba8(),
        o.width,
        o.height,
        image::imageops::FilterType::CatmullRom,
    );
    Ok(Backdrop::new(
        &gpu.device,
        &gpu.queue,
        background.as_raw(),
        o.width,
        o.height,
    ))
}

#[allow(clippy::too_many_arguments)]
fn draw_step(
    renderer: &mut Renderer,
    gpu: &Gpu,
    scene: &Scene,
    objects: bool,
    k: u32,
    view: &wgpu::TextureView,
    w: u32,
    h: u32,
) {
    if let (Some(level), true) = (&scene.level, objects) {
        renderer
            .objects
            .update(&gpu.device, &gpu.queue, level, &scene.frame_state(k));
    }
    renderer.objects.ext_frame = Some(scene.input(k, LIGHT_LAYERS));
    let t = renderer
        .objects
        .ext_frame
        .as_ref()
        .map_or(0.0, |f| f.song_time);
    renderer.render(&gpu.device, &gpu.queue, view, w, h, t);
}

#[allow(clippy::too_many_arguments)]
fn probe_pair(
    renderer: &mut Renderer,
    gpu: &Gpu,
    scene: &Scene,
    objects: bool,
    k: u32,
    probe: &wgpu::Texture,
    center: glam::Vec3,
    coverage: f32,
    pick: framing::Pick,
) -> (Vec<[f32; 2]>, Vec<[f32; 2]>) {
    let size = framing::PROBE_SIZE;
    let view = probe.create_view(&Default::default());
    let mut shoot = |v: View| {
        renderer.camera = framing::probe_camera(center, v, coverage);
        draw_step(renderer, gpu, scene, objects, k, &view, size, size);
        pick(&read_rgba(gpu, probe, size, size), center, v, coverage)
    };
    (shoot(View::Top), shoot(View::Front))
}

fn write_png(path: &Path, rgba: &[u8], w: u32, h: u32) -> Result<u64, String> {
    let rgb: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    image::save_buffer(path, &rgb, w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    std::fs::metadata(path)
        .map(|m| m.len())
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn ms(t: Instant) -> u64 {
    t.elapsed().as_millis() as u64
}

fn module_failure(renderer: &Renderer) -> Result<(), String> {
    match renderer.ext.as_ref().and_then(|x| x.failed.clone()) {
        Some(e) => Err(format!("module failed: {e}")),
        None => Ok(()),
    }
}

fn read_maybe_gz(path: &Path) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Ok(bytes);
    }
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(raw)
}

fn empty_pack() -> Vec<u8> {
    use bsr_pack::tag;
    let mut w = bsr_pack::Writer::default();
    w.json(tag::META, &serde_json::json!({"env": "empty", "scene": null, "source": "bsr-preview", "vertex_count": 1, "index_count": 2}));
    w.json(tag::NODES, &serde_json::json!([]));
    w.json(tag::MESHES, &serde_json::json!([]));
    w.json(tag::MATERIALS, &serde_json::json!([]));
    w.json(tag::TEXTURES, &serde_json::json!([]));
    w.json(tag::ENV_DATA, &serde_json::json!({}));
    w.raw(tag::VERTICES, vec![0; bsr_pack::VERTEX_STRIDE]);
    w.raw(tag::INDICES, vec![0; 4]);
    w.raw(tag::TEXELS, vec![0; 4]);
    w.finish()
}
