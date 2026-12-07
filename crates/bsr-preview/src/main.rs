//! Renders a preset of an extension module (ReeSabers) as a looping GIF for the presets portal: what the preset draws
//! turning on a turntable in front of a fixed camera, on a fixed background. A saber turns in the hand, so its trails
//! and particles follow the motion; notes and bombs show as the mod's note previews, with the game's own note parts
//! where the preset doesn't replace them (`--objects`); a platform stays put and the camera circles it. The camera is
//! fitted to the space the preset sweeps, `--zoom` times closer, looking at what frame 0 shows (`--center frame0`) or
//! at the middle of the sweep (`--center sweep`); frame 0's subject always stays in the frame.
//!
//!   bsr-preview --module <library> --preset <file> --out <file.gif> [--objects <objects.bsobj(.gz)>] [--size 480x270]
//!       [--frames 30] [--delay 3] [--turns 1] [--warmup 1] [--substeps 3] [--samples 4] [--supersample 1]
//!       [--hand right|left] [--elevation deg] [--fov 40] [--margin 0.08] [--zoom 1.3] [--center frame0|sweep]
//!       [--background <png>] [--png-dir <dir>] [--dither ordered|none] [--still]
//!
//! `--delay` is in hundredths of a second, as GIF frame delays; `--warmup` seconds of turning before the first frame,
//! rounded to whole loops. `--still` writes `--out` as a PNG of frame 0's placement at rest instead (no motion: no
//! trails, no particles from moving), through the same camera as the GIF of the same arguments.
//! Prints one JSON line with the timings and the framing.
//! Exit codes: 0 done, 1 failed, 2 bad arguments, 3 a preset it can't show (an unknown root type).

mod animation;
mod framing;
mod preset;
mod scene;

use animation::Dither;
use bsr_engine::backdrop::Backdrop;
use bsr_engine::objects::colors::ObjectColors;
use bsr_engine::{gpu, Camera, Gpu, Renderer};
use framing::{Sweep, View};
use scene::{Kind, Scene};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

const USAGE: &str = "usage: bsr-preview --module <library> --preset <file> --out <file.gif> [--objects <objects.bsobj(.gz)>] [--size WxH] [--frames N] [--delay cs] [--turns N] [--warmup s] [--substeps N] [--samples 1|4] [--supersample N] [--hand right|left] [--elevation deg] [--fov deg] [--margin f] [--zoom f] [--center frame0|sweep] [--background <png>] [--png-dir <dir>] [--dither ordered|none] [--still]";

/// The same cover's background with the saber and its effects filled in from around them. The website's preset cards
/// subtract it as drawn (beatleader-website src/utils/presetGlow.js, a grid measured from stills): changing it or how
/// the backdrop is drawn needs that grid measured again.
const BACKGROUND: &[u8] = include_bytes!("../assets/background.png");
/// The module's environment-map light layers (rgb premultiplied, a 0): its baked reflections in neutral light.
const LIGHT_LAYERS: [[f32; 4]; 4] = [[1.0, 1.0, 1.0, 0.0]; 4];
/// The subject at rest before the probes: the module's first frames build its pipelines and start its particles.
const STILL_SECONDS: f32 = 0.3;
/// The first probes' span, metres: a platform fits.
const FIRST_COVERAGE: f32 = 6.0;
/// Probe pairs spread over the last warm-up turn.
const TURN_PROBES: u32 = 6;

struct Options {
    module: PathBuf,
    preset: PathBuf,
    out: PathBuf,
    objects: Option<PathBuf>,
    png_dir: Option<PathBuf>,
    background: Option<PathBuf>,
    width: u32,
    height: u32,
    frames: u32,
    delay: u16,
    turns: f32,
    warmup: f32,
    substeps: u32,
    samples: u32,
    supersample: u32,
    hand: usize,
    elevation: Option<f32>,
    fov: f32,
    margin: f32,
    zoom: f32,
    center: Center,
    dither: Dither,
    still: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Center {
    Frame0,
    Sweep,
}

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

fn parse(args: &[String]) -> Result<Options, String> {
    fn num<T: std::str::FromStr>(name: &str, v: &str) -> Result<T, String> {
        v.parse().map_err(|_| format!("{name}: not a number: {v}"))
    }
    let mut o = Options {
        module: PathBuf::new(),
        preset: PathBuf::new(),
        out: PathBuf::new(),
        objects: None,
        png_dir: None,
        background: None,
        width: 480,
        height: 270,
        frames: 30,
        delay: 3,
        turns: 1.0,
        warmup: 1.0,
        substeps: 3,
        samples: 4,
        supersample: 1,
        hand: 1,
        elevation: None,
        fov: 40.0,
        margin: 0.08,
        zoom: 1.3,
        center: Center::Frame0,
        dither: Dither::Ordered,
        still: false,
    };
    let mut it = args.iter().skip(1);
    while let Some(name) = it.next() {
        if name == "--still" {
            o.still = true;
            continue;
        }
        let v = it.next().ok_or_else(|| format!("{name} needs a value"))?;
        match name.as_str() {
            "--module" => o.module = v.into(),
            "--preset" => o.preset = v.into(),
            "--out" => o.out = v.into(),
            "--objects" => o.objects = Some(v.into()),
            "--png-dir" => o.png_dir = Some(v.into()),
            "--background" => o.background = Some(v.into()),
            "--size" => {
                let (w, h) = v.split_once('x').ok_or_else(|| format!("--size: WxH, not {v}"))?;
                (o.width, o.height) = (num(name, w)?, num(name, h)?);
            }
            "--dither" => {
                o.dither = match v.as_str() {
                    "ordered" => Dither::Ordered,
                    "none" => Dither::None,
                    _ => return Err(format!("--dither: ordered or none, not {v}")),
                }
            }
            "--center" => {
                o.center = match v.as_str() {
                    "frame0" => Center::Frame0,
                    "sweep" => Center::Sweep,
                    _ => return Err(format!("--center: frame0 or sweep, not {v}")),
                }
            }
            "--hand" => {
                o.hand = match v.as_str() {
                    "left" => 0,
                    "right" => 1,
                    _ => return Err(format!("--hand: right or left, not {v}")),
                }
            }
            "--frames" => o.frames = num(name, v)?,
            "--delay" => o.delay = num(name, v)?,
            "--turns" => o.turns = num(name, v)?,
            "--warmup" => o.warmup = num(name, v)?,
            "--substeps" => o.substeps = num(name, v)?,
            "--samples" => o.samples = num(name, v)?,
            "--supersample" => o.supersample = num(name, v)?,
            "--elevation" => o.elevation = Some(num(name, v)?),
            "--fov" => o.fov = num(name, v)?,
            "--margin" => o.margin = num(name, v)?,
            "--zoom" => o.zoom = num(name, v)?,
            _ => return Err(format!("unknown argument {name}")),
        }
    }
    for (name, p) in [("--module", &o.module), ("--preset", &o.preset), ("--out", &o.out)] {
        if p.as_os_str().is_empty() {
            return Err(format!("{name} is required"));
        }
    }
    let checks = [
        ("--size", (16..=4096).contains(&o.width) && (16..=4096).contains(&o.height)),
        ("--frames", (1..=1000).contains(&o.frames)),
        ("--delay", o.delay >= 1),
        ("--turns", o.turns.is_finite() && o.turns.abs() <= 16.0),
        ("--warmup", (0.0..=60.0).contains(&o.warmup)),
        ("--substeps", (1..=16).contains(&o.substeps)),
        ("--samples", o.samples == 1 || o.samples == 4),
        ("--supersample", (1..=4).contains(&o.supersample)),
        ("--elevation", o.elevation.is_none_or(|e| (-89.0..=89.0).contains(&e))),
        ("--fov", (5.0..=120.0).contains(&o.fov)),
        ("--margin", (0.0..0.9).contains(&o.margin)),
        ("--zoom", (0.25..=4.0).contains(&o.zoom)),
    ];
    if let Some((name, _)) = checks.iter().find(|c| !c.1) {
        return Err(format!("{name} out of range"));
    }
    Ok(o)
}

fn run(o: &Options) -> Result<(), Failure> {
    let start = Instant::now();
    let bytes = std::fs::read(&o.preset).map_err(|e| format!("{}: {e}", o.preset.display()))?;
    let file = preset::read(bytes).map_err(Failure::Unsupported)?;
    let kind = Kind::of(&file);
    // the module draws no controller or menu pointer: the preset on the saber's anchor stands in
    let equipped = if kind == Kind::Hand && file.main != preset::SABER { preset::on_saber_anchor(&file)? } else { file.bytes.clone() };

    let gpu = pollster::block_on(Gpu::new(gpu::instance(), None)).map_err(|e| e.to_string())?;
    let adapter = gpu.adapter.get_info();
    let (device, queue) = (&gpu.device, &gpu.queue);
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = Renderer::new(device, queue, format);
    renderer.load_env(device, queue, &empty_pack())?;
    // the frame's blue-noise dither offset: fixed, so the still background stays the same pixels from frame to frame
    renderer.random_value = Some(0.25);
    renderer.set_samples(device, o.samples);
    let objects = match &o.objects {
        Some(p) => {
            let raw = read_maybe_gz(p)?;
            renderer.objects.load_assets(device, queue, &raw).map_err(|e| format!("{}: {e}", p.display()))?;
            true
        }
        None => false,
    };
    renderer.objects.hidden_objects = bsr_engine::objects::hidden::SABERS | bsr_engine::objects::hidden::HEADSET;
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
    let bridge = bsr_engine::ext::LibraryBridge::open(&o.module).map_err(|e| format!("{}: {e}", o.module.display()))?;
    renderer.set_ext(device, queue, Some(Box::new(bridge))).map_err(|e| format!("{}: {e}", o.module.display()))?;
    if let Some(x) = renderer.ext.as_mut() {
        x.sync_pipelines = true;
    }
    renderer.ext_eye = bsr_ext::Eye::Desktop;
    renderer.ext_game = bsr_ext::GameState { multiplier: 1, energy: 0.5, ..Default::default() };
    let info = bsr_ext::ReplayInfo { blobs: Vec::new(), bpm: vec![[0.0, 120.0]], note_jump_duration: 1.0, song_duration: 600.0, last_note_time: 0.0, modifiers: "", scheme, fpfc: false };
    renderer.ext_send(device, queue, &bsr_ext::Message::Replay(info));
    let name = o.preset.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
    renderer.ext_send(device, queue, &bsr_ext::Message::Asset { key: 1, name: &name, data: &equipped });
    let slot = kind.slot(o.hand as u8);
    renderer.ext_send(device, queue, &bsr_ext::Message::Equip { slot, asset: 1, settings: bsr_ext::GroupSettings::default() });
    module_failure(&renderer)?;
    let module_ms = ms(t);

    let (w, h) = (o.width * o.supersample, o.height * o.supersample);
    let target = color_target(device, w, h, format);
    let view = target.create_view(&Default::default());
    let substeps = o.substeps;

    // at rest at frame 0's placement, at the GIF's frame steps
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

    // the probes redraw that last step, on black
    let probe = color_target(device, framing::PROBE_SIZE, framing::PROBE_SIZE, format);
    renderer.set_backdrop(Some(Backdrop::new(device, queue, &[0, 0, 0, 255], 1, 1)));
    let mut probes = 0;
    let mut pair_ms = Vec::new();
    let sweep = framing::measure(scene.reference_point(), FIRST_COVERAGE, |center, coverage| {
        probes += 2;
        let t = Instant::now();
        let pair = probe_pair(&mut renderer, &gpu, &scene, objects, still, &probe, center, coverage, framing::points);
        pair_ms.push(ms(t));
        pair
    });
    let (sweep, rest_top) = sweep.unzip();
    let empty = sweep.is_none();
    if empty {
        eprintln!("bsr-preview: warning: nothing drawn at frame 0's placement");
    }
    let reference = scene.reference_point();
    let rest = sweep.unwrap_or(Sweep { axis: reference, radius: 0.5, y: [reference.y - 0.25, reference.y + 0.25] });
    let elevation = o.elevation.unwrap_or(kind.elevation());
    let aspect = o.width as f32 / o.height as f32;
    // frame 0's subject, seen from about where the camera ends up through a view wide enough for all it sweeps
    let subject = match (o.center, empty) {
        (Center::Frame0, false) => {
            let near = framing::frame(&rest, None, elevation, o.fov, aspect, o.margin, o.zoom);
            let wide = Camera { fov_y: (2.0 * ((o.fov * 0.5).to_radians().tan() * o.zoom.max(1.0) * 1.5).atan()).to_degrees().min(150.0), ..near };
            let (pw, ph) = (framing::PROBE_SIZE, (framing::PROBE_SIZE as f32 / aspect).round().clamp(16.0, 1024.0) as u32);
            let target = color_target(device, pw, ph, format);
            renderer.camera = wide;
            draw_step(&mut renderer, &gpu, &scene, objects, still, &target.create_view(&Default::default()), pw, ph);
            probes += 1;
            let depth = (rest.axis - near.position).dot(near.rotation * glam::Vec3::Z);
            let seen = read_rgba(&gpu, &target, pw, ph);
            framing::image_bounds(&seen, pw, ph).map(|b| framing::Subject::seen(&wide, pw as f32 / ph as f32, b, depth))
        }
        _ => None,
    };
    // turning about itself in the middle of the image: about the vertical where it crosses the camera's line of sight;
    // the camera's distance stays the subject's own (its sweep about its middle), so the pivot doesn't move it back
    let own = rest;
    let rest = match (&subject, &rest_top) {
        (Some(s), Some(top)) => rest.about(framing::pivot(&rest, s, elevation, top), top),
        _ => rest,
    };
    let place = |sweep: &Sweep| framing::frame(sweep, subject.as_ref(), elevation, o.fov, aspect, o.margin, o.zoom);
    let mut camera = place(&own);
    let probe_ms = ms(t);

    // whole loops before the first frame, the turn through frame 0's placement there; probes during the last one take
    // in the solid parts that swing out of the rest pose's sweep (a platform doesn't turn)
    let t = Instant::now();
    let loop_steps = o.frames * substeps;
    let loops = (o.warmup / (frame_dt * o.frames as f32)).round().max(1.0) as u32;
    let first = still + loops * loop_steps;
    scene.set_turn(rest.axis, std::f32::consts::TAU * o.turns / loop_steps as f32, still, first);
    let turning: Vec<u32> = match kind {
        Kind::Platform => Vec::new(),
        _ if empty => Vec::new(),
        _ => (0..TURN_PROBES).map(|m| first - loop_steps + (2 * m + 1) * o.frames / (2 * TURN_PROBES) * substeps).filter(|&k| k > still).collect(),
    };
    let mut sweep = rest;
    for k in (still + substeps..first).step_by(substeps as usize) {
        renderer.camera = scene.orbit(camera, k);
        renderer.objects.ext_frame = Some(scene.input(k, LIGHT_LAYERS));
        renderer.ext_advance(device, queue, w, h);
        if turning.contains(&k) {
            probes += 2 * sweep.widen(&rest, |center, coverage| probe_pair(&mut renderer, &gpu, &scene, objects, k, &probe, center, coverage, framing::solid_points));
        }
    }
    // what swings out on the turn widens the subject's own sweep as much
    camera = place(&Sweep { radius: own.radius + (sweep.radius - rest.radius), y: sweep.y, ..own });
    settle(&gpu);
    module_failure(&renderer)?;
    let warmup_ms = ms(t);

    let background = match &o.background {
        Some(p) => image::open(p).map_err(|e| format!("{}: {e}", p.display()))?,
        None => image::load_from_memory(BACKGROUND).map_err(|e| format!("background: {e}"))?,
    };
    let background = image::imageops::resize(&background.to_rgba8(), o.width, o.height, image::imageops::FilterType::CatmullRom);
    renderer.set_backdrop(Some(Backdrop::new(device, queue, background.as_raw(), o.width, o.height)));

    let t = Instant::now();
    let mut frames = Vec::with_capacity(o.frames as usize);
    let mut frame_ms = Vec::with_capacity(o.frames as usize);
    if o.still {
        // frame 0's placement at rest again: the jump back in time starts the module's trails, particles and physics over
        for k in (0..still).step_by(substeps as usize) {
            renderer.objects.ext_frame = Some(scene.input(k, LIGHT_LAYERS));
            renderer.ext_advance(device, queue, w, h);
        }
        renderer.camera = scene.orbit(camera, still);
        draw_step(&mut renderer, &gpu, &scene, objects, still, &view, w, h);
        let rgba = read_rgba(&gpu, &target, w, h);
        frames.push(if o.supersample > 1 { downsample(&rgba, w, h, o.supersample) } else { rgba });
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
        frames.push(if o.supersample > 1 { downsample(&rgba, w, h, o.supersample) } else { rgba });
        frame_ms.push(ms(tf));
    }
    module_failure(&renderer)?;
    if kind == Kind::Hand && !renderer.objects.ext_hide.sabers[o.hand] {
        eprintln!("bsr-preview: warning: the module draws nothing on the saber's anchor for this preset");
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
            image::save_buffer(&p, f, o.width, o.height, image::ExtendedColorType::Rgba8).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    let bytes = if o.still { write_png(&o.out, &frames[0], o.width, o.height)? } else { animation::encode(&o.out, &frames, o.width, o.height, o.delay, o.dither)? };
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

/// Step `k` drawn into `view`: the game's note parts, then the module's frame.
#[allow(clippy::too_many_arguments)]
fn draw_step(renderer: &mut Renderer, gpu: &Gpu, scene: &Scene, objects: bool, k: u32, view: &wgpu::TextureView, w: u32, h: u32) {
    if let (Some(level), true) = (&scene.level, objects) {
        renderer.objects.update(&gpu.device, &gpu.queue, level, &scene.frame_state(k));
    }
    renderer.objects.ext_frame = Some(scene.input(k, LIGHT_LAYERS));
    let t = renderer.objects.ext_frame.as_ref().map_or(0.0, |f| f.song_time);
    renderer.render(&gpu.device, &gpu.queue, view, w, h, t);
}

/// The `pick`ed points of a top and a front probe of step `k` (a redraw of it) over `coverage` metres about `center`.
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

/// Waits for the queue: lavapipe runs it on its own thread and compiles a shader at its first draw, so without the
/// wait a phase's timing carries the one before's.
fn settle(gpu: &Gpu) {
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
}

/// `rgba` as an RGB PNG; its size.
fn write_png(path: &Path, rgba: &[u8], w: u32, h: u32) -> Result<u64, String> {
    let rgb: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    image::save_buffer(path, &rgb, w, h, image::ExtendedColorType::Rgb8).map_err(|e| format!("{}: {e}", path.display()))?;
    std::fs::metadata(path).map(|m| m.len()).map_err(|e| format!("{}: {e}", path.display()))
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
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(raw)
}

fn color_target(device: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("preview"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// No environment: the renderer binds its buffers even without draws.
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

/// Tight rgba8 rows, alpha 255 (the frame's alpha is the bloom mask).
fn read_rgba(gpu: &Gpu, texture: &wgpu::Texture, w: u32, h: u32) -> Vec<u8> {
    let row = (w * 4).div_ceil(256) * 256;
    let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("readback"), size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &readback, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } }, texture.size());
    gpu.queue.submit(Some(enc.finish()));
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
    let data = slice.get_mapped_range().expect("mapped");
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let s = (y * row) as usize;
        pixels.extend_from_slice(&data[s..s + (w * 4) as usize]);
    }
    drop(data);
    readback.unmap();
    for a in pixels.iter_mut().skip(3).step_by(4) {
        *a = 255;
    }
    pixels
}

/// A box filter over `s` x `s` blocks in linear light.
fn downsample(rgba: &[u8], w: u32, h: u32, s: u32) -> Vec<u8> {
    let to_linear: Vec<f32> = (0..256).map(|v| scene::linear(v as f32 / 255.0)).collect();
    let (ow, oh) = (w / s, h / s);
    let n = (s * s) as f32;
    let mut out = Vec::with_capacity((ow * oh * 4) as usize);
    for y in 0..oh {
        for x in 0..ow {
            let mut sum = [0.0f32; 3];
            for dy in 0..s {
                for dx in 0..s {
                    let p = (((y * s + dy) * w + x * s + dx) * 4) as usize;
                    for c in 0..3 {
                        sum[c] += to_linear[rgba[p + c] as usize];
                    }
                }
            }
            for c in sum {
                out.push((linear_to_srgb(c / n) * 255.0).round() as u8);
            }
            out.push(255);
        }
    }
    out
}

fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}
