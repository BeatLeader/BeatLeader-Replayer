//! `--swing`: a Saber preset swung down and up on a fixed camera from the side, one swing cycle per
//! loop. The warm-up runs whole cycles at the frames' pace, so frame 0 follows the last frame.

use crate::framing::{self, View, PROBE_SIZE};
use crate::options::Options;
use crate::preset::{self, PresetFile};
use crate::readback::{color_target, downsample, read_rgba, settle};
use crate::scene::Scene;
use crate::{animation, backdrop, draw_step, module_failure, ms, write_png, Failure, LIGHT_LAYERS};
use bsr_engine::backdrop::Backdrop;
use bsr_engine::{Camera, Gpu, Renderer};
use glam::{Quat, Vec3};
use std::path::Path;
use std::time::Instant;

/// Probes per cycle on black from the side: the blade up, level and down are among them.
const PROBES: u32 = 12;
const ELEVATION: f32 = 6.0;
/// Half the swept volume's thickness across the swing plane.
const DEPTH: f32 = 0.1;
const PADDING: f32 = 1.4;

pub(crate) struct Ready<'a> {
    pub gpu: &'a Gpu,
    pub renderer: &'a mut Renderer,
    pub scene: &'a mut Scene,
    pub file: &'a PresetFile,
    pub start: Instant,
    pub init_ms: u64,
    pub module_ms: u64,
}

pub(crate) fn run(o: &Options, ready: Ready) -> Result<(), Failure> {
    let Ready {
        gpu,
        renderer,
        scene,
        file,
        start,
        init_ms,
        module_ms,
    } = ready;
    let (device, queue) = (&gpu.device, &gpu.queue);
    let adapter = gpu.adapter.get_info();
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let substeps = o.substeps;
    let frame_dt = o.delay as f32 / 100.0;
    let step = frame_dt / substeps as f32;
    let period = o.frames * substeps;
    let cycle = frame_dt * o.frames as f32;
    let cycles = 1 + ((o.warmup / cycle).ceil() as u32).max(1);
    let first = cycles * period;
    let swing = scene.set_swing(period, first);
    let warm = first - substeps;
    let cuts = scene.cut_steps(first + period - substeps);
    renderer.objects.ext_events = cuts.iter().map(|&k| cut(k, step, o.hand)).collect();

    let (w, h) = (o.width * o.supersample, o.height * o.supersample);
    let aspect = o.width as f32 / o.height as f32;
    let elevation = o.elevation.unwrap_or(ELEVATION);
    let side = if o.hand == 0 { 1.0 } else { -1.0 };
    let rotation = Quat::from_rotation_y(side * std::f32::consts::FRAC_PI_2)
        * Quat::from_rotation_x(elevation.to_radians());
    let place = |z: [f32; 2], y: [f32; 2]| fit(swing.pivot.x, z, y, rotation, o, aspect);
    let reach = swing.reach;
    let guess = (
        [swing.pivot.z - reach * 0.5, swing.pivot.z + reach],
        [swing.pivot.y - reach, swing.pivot.y + reach],
    );

    let t = Instant::now();
    let probe = color_target(device, PROBE_SIZE, PROBE_SIZE, format);
    renderer.set_backdrop(Some(Backdrop::new(device, queue, &[0, 0, 0, 255], 1, 1)));
    let measured: Vec<u32> = (0..PROBES)
        .map(|m| first - period + m * period / PROBES)
        .filter(|&k| k <= warm)
        .collect();
    let mut center = swing.pivot + Vec3::Z * (reach * 0.25);
    let mut coverage = reach * 2.0 * PADDING;
    let mut bounds: Option<([f32; 2], [f32; 2])> = None;
    let (mut probes, mut probe_ms) = (0, 0);
    let camera = place(guess.0, guess.1);
    for k in 0..=warm {
        renderer.camera = camera;
        renderer.objects.ext_frame = Some(scene.input(k, LIGHT_LAYERS));
        renderer.ext_advance(device, queue, w, h);
        if !measured.contains(&k) {
            continue;
        }
        let tp = Instant::now();
        for round in 1..=3 {
            probes += 1;
            let points = probe_side(renderer, gpu, scene, k, &probe, center, coverage);
            let (Some(z), Some(y)) = (framing::range(&points, 0), framing::range(&points, 1))
            else {
                break;
            };
            let inner = coverage * 0.5 - 2.0 * coverage / PROBE_SIZE as f32;
            let outside = |r: [f32; 2], c: f32| r[0] < c - inner || r[1] > c + inner;
            if round < 3 && (outside(z, center.z) || outside(y, center.y)) {
                (center, coverage) = (
                    Vec3::new(center.x, (y[0] + y[1]) * 0.5, (z[0] + z[1]) * 0.5),
                    coverage * 2.0,
                );
                continue;
            }
            bounds = Some(match bounds {
                Some((bz, by)) => (
                    [bz[0].min(z[0]), bz[1].max(z[1])],
                    [by[0].min(y[0]), by[1].max(y[1])],
                ),
                None => (z, y),
            });
            break;
        }
        probe_ms += ms(tp);
    }
    settle(gpu);
    module_failure(renderer)?;
    let warmup_ms = ms(t);
    let empty = bounds.is_none();
    if empty {
        eprintln!("bsr-preview: warning: nothing drawn through the swing");
    }
    let (z, y) = bounds.unwrap_or(guess);
    let camera = place(z, y);

    renderer.set_backdrop(Some(backdrop(o, gpu)?));
    let target = color_target(device, w, h, format);
    let view = target.create_view(&Default::default());
    let t = Instant::now();
    let mut frames = Vec::with_capacity(o.frames as usize);
    let mut frame_ms = Vec::with_capacity(o.frames as usize);
    renderer.camera = camera;
    for i in 0..o.frames {
        let tf = Instant::now();
        for s in 1..=substeps {
            let k = warm + i * substeps + s;
            if s < substeps {
                renderer.objects.ext_frame = Some(scene.input(k, LIGHT_LAYERS));
                renderer.ext_advance(device, queue, w, h);
            } else {
                draw_step(renderer, gpu, scene, false, k, &view, w, h);
            }
        }
        let rgba = read_rgba(gpu, &target, w, h);
        frames.push(if o.supersample > 1 {
            downsample(&rgba, w, h, o.supersample)
        } else {
            rgba
        });
        frame_ms.push(ms(tf));
    }
    module_failure(renderer)?;
    if !renderer.objects.ext_hide.sabers[o.hand] {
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
    let png_bytes = match &o.png_dir {
        Some(dir) => write_frames(dir, &frames, o.width, o.height)?,
        None => 0,
    };
    let gif_bytes = if o.out.as_os_str().is_empty() {
        0
    } else {
        animation::encode(&o.out, &frames, o.width, o.height, o.delay, o.dither)?
    };
    let encode_ms = ms(t);
    let round = |v: f32| (v * 1000.0).round() / 1000.0;
    let report = serde_json::json!({
        "kind": scene.kind.name(),
        "mode": "swing",
        "root": preset::root_name(file.main),
        "filled": file.filled.iter().map(|&r| preset::root_name(r)).collect::<Vec<_>>(),
        "empty": empty,
        "adapter": adapter.name,
        "backend": format!("{:?}", adapter.backend),
        "frames": frames.len(),
        "bytes": gif_bytes,
        "png_bytes": png_bytes,
        "swing": { "seconds": round(cycle), "module_hz": round(1.0 / step), "warmup_cycles": cycles - 1, "cuts_per_cycle": 2 },
        "bounds": { "z": z.map(round), "y": y.map(round), "probes": probes },
        "camera": { "position": camera.position.to_array().map(round), "elevation": elevation, "fov": o.fov },
        "ms": { "init": init_ms, "module": module_ms, "warmup": warmup_ms, "probe": probe_ms, "frames": frames_ms, "encode": encode_ms, "total": ms(start) },
        "frame_ms": frame_ms,
    });
    println!("{report}");
    Ok(())
}

/// ReeSabers' editor: a perfect cut by the swinging hand.
fn cut(k: u32, step: f32, hand: usize) -> bsr_engine::ext::ExtEvent {
    let at = k as f32 * step;
    bsr_engine::ext::ExtEvent {
        queue: at,
        at,
        after_crossing: false,
        event: bsr_ext::NoteEvent {
            kind: bsr_ext::NoteEventKind::Good,
            hand: hand as u8,
            song_time: at,
            scored: true,
            before: 70,
            after: 30,
            accuracy: 15,
            total: 115,
            center_distance: 0.0,
        },
    }
}

fn fit(x: f32, z: [f32; 2], y: [f32; 2], rotation: Quat, o: &Options, aspect: f32) -> Camera {
    let corners: Vec<Vec3> = [x - DEPTH, x + DEPTH]
        .into_iter()
        .flat_map(|x| z.map(|z| y.map(|y| Vec3::new(x, y, z))))
        .flatten()
        .collect();
    let target = Vec3::new(x, (y[0] + y[1]) * 0.5, (z[0] + z[1]) * 0.5);
    let size = (z[1] - z[0]).max(y[1] - y[0]).max(0.02) * 0.5;
    framing::fit_points(&corners, target, size, rotation, o.fov, aspect, o.margin)
}

fn probe_side(
    renderer: &mut Renderer,
    gpu: &Gpu,
    scene: &Scene,
    k: u32,
    probe: &wgpu::Texture,
    center: Vec3,
    coverage: f32,
) -> Vec<[f32; 2]> {
    let size = PROBE_SIZE;
    let view = probe.create_view(&Default::default());
    renderer.camera = framing::probe_camera(center, View::Side, coverage);
    draw_step(renderer, gpu, scene, false, k, &view, size, size);
    framing::points(
        &read_rgba(gpu, probe, size, size),
        center,
        View::Side,
        coverage,
    )
}

fn write_frames(dir: &Path, frames: &[Vec<u8>], w: u32, h: u32) -> Result<u64, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let per = frames.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let jobs: Vec<_> = frames
            .chunks(per)
            .enumerate()
            .map(|(c, chunk)| {
                scope.spawn(move || {
                    chunk.iter().enumerate().try_fold(0, |bytes, (j, f)| {
                        let p = dir.join(format!("frame-{:03}.png", c * per + j));
                        Ok::<u64, String>(bytes + write_png(&p, f, w, h)?)
                    })
                })
            })
            .collect();
        jobs.into_iter()
            .map(|j| j.join().expect("png writer"))
            .sum()
    })
}
