//! `--swing`: a Saber preset swung down and up before a fixed side camera, a swing cycle per loop;
//! the camera fits the saber probed still and turned through the swing.

use crate::frames::{
    advance, print_module_notes, render_frames, step, write_frames, write_rgb_png, FrameTarget,
};
use crate::framing::{self, View, MAX_COVERAGE, PADDING, PROBE_SIZE};
use crate::options::Options;
use crate::preset::{self, PresetFile};
use crate::readback::{color_target, read_rgba, settle};
use crate::scene::{Scene, Swing};
use crate::{animation, backdrop, draw_step, module_failure, ms, Failure, STILL_SECONDS};
use bsr_engine::backdrop::Backdrop;
use bsr_engine::{Camera, Gpu, Renderer};
use glam::{Quat, Vec3};
use std::time::Instant;

const ELEVATION: f32 = 6.0;
const ROUNDS: usize = 4;
/// Half the swept volume's thickness across the swing plane.
const DEPTH: f32 = 0.1;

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
    let step_dt = frame_dt / substeps as f32;
    let period = o.frames * substeps;
    let cycle = frame_dt * o.frames as f32;
    let cycles = 1 + ((o.warmup / cycle).ceil() as u32).max(1);
    let hold = ((STILL_SECONDS / step_dt).round() as u32).max(1);
    let first = hold + cycles * period;
    let swing = scene.set_swing(period, first, hold);
    let warm = first - substeps;
    let cuts = scene.cut_steps(first + period - substeps);
    renderer.objects.ext_events = cuts.iter().map(|&k| cut(k, step_dt, o.hand)).collect();

    let (w, h) = (o.width * o.supersample, o.height * o.supersample);
    let aspect = o.width as f32 / o.height as f32;
    let elevation = o.elevation.unwrap_or(ELEVATION);
    let yaw_sign = if o.hand == 0 { 1.0 } else { -1.0 };
    let rotation = Quat::from_rotation_y(yaw_sign * std::f32::consts::FRAC_PI_2)
        * Quat::from_rotation_x(elevation.to_radians());
    let place = |(z, y): ([f32; 2], [f32; 2])| fit(swing.pivot.x, z, y, rotation, o, aspect);
    let rest = swing.angle(hold);
    // the blade's line from the handle's end to the tip, in the pivot's frame at angle 0
    let guess = swept(&[[0.1, 0.0], [swing.reach, 0.0]], swing.pivot);

    let t = Instant::now();
    let probe = color_target(device, PROBE_SIZE, PROBE_SIZE, format);
    renderer.set_backdrop(Some(Backdrop::new(device, queue, &[0, 0, 0, 255], 1, 1)));
    let mut camera = place(guess);
    let (mut bounds, mut probes, mut probe_ms) = (None, 0, 0);
    for k in 0..=warm {
        renderer.camera = camera;
        advance(renderer, gpu, scene, k, w, h);
        if k != hold {
            continue;
        }
        let tp = Instant::now();
        let center = swing.pivot + Quat::from_rotation_x(rest) * Vec3::Z * (swing.reach * 0.5);
        let still = framing::close_in(
            center,
            swing.reach * PADDING,
            MAX_COVERAGE,
            ROUNDS,
            |_, center, coverage| {
                probes += 1;
                let points = probe_side(renderer, gpu, scene, k, &probe, center, coverage);
                let (z, y) = (framing::range(&points, 0)?, framing::range(&points, 1)?);
                Some((points, [None, Some(y), Some(z)]))
            },
        );
        let back = Quat::from_rotation_x(-rest);
        bounds = still.map(|points| {
            let shape: Vec<[f32; 2]> = points
                .iter()
                .map(|p| back * Vec3::new(0.0, p[1] - swing.pivot.y, p[0] - swing.pivot.z))
                .map(|v| [v.z, v.y])
                .collect();
            swept(&shape, swing.pivot)
        });
        camera = place(bounds.unwrap_or(guess));
        probe_ms = ms(tp);
    }
    settle(gpu);
    module_failure(renderer)?;
    let warmup_ms = ms(t);
    let empty = bounds.is_none();
    if empty {
        eprintln!("bsr-preview: warning: nothing drawn at rest");
    }
    let (z, y) = bounds.unwrap_or(guess);

    renderer.set_backdrop(Some(backdrop(o, gpu)?));
    let target = FrameTarget::new(device, o, format);
    let t = Instant::now();
    renderer.camera = camera;
    let (frames, frame_ms) = render_frames(o, warm, gpu, &target, |k, draw| {
        step(renderer, gpu, scene, false, k, &target, draw)
    });
    module_failure(renderer)?;
    print_module_notes(renderer, o.hand, true);
    let frames_ms = ms(t);

    let t = Instant::now();
    let png_bytes = match &o.png_dir {
        Some(dir) => write_frames(dir, &frames, o.width, o.height, write_rgb_png)?,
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
        "swing": { "seconds": round(cycle), "module_hz": round(1.0 / step_dt), "warmup_cycles": cycles - 1, "cuts_per_cycle": 2 },
        "bounds": { "z": z.map(round), "y": y.map(round), "probes": probes, "rest_degrees": round(rest.to_degrees()) },
        "camera": { "position": camera.position.to_array().map(round), "elevation": elevation, "fov": o.fov },
        "ms": { "init": init_ms, "module": module_ms, "warmup": warmup_ms, "probe": probe_ms, "frames": frames_ms, "encode": encode_ms, "total": ms(start) },
        "frame_ms": frame_ms,
    });
    println!("{report}");
    Ok(())
}

/// ReeSabers' editor: a perfect cut by the swinging hand.
fn cut(k: u32, step_dt: f32, hand: usize) -> bsr_engine::ext::ExtEvent {
    let at = k as f32 * step_dt;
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

/// The bounds (z, y) of a shape given (z, y) in the pivot's frame at angle 0, turned about x
/// through the swing's amplitude both ways.
fn swept(shape: &[[f32; 2]], pivot: Vec3) -> ([f32; 2], [f32; 2]) {
    const STEPS: u32 = 120;
    let (mut z, mut y) = ([f32::MAX, f32::MIN], [f32::MAX, f32::MIN]);
    for i in 0..=STEPS {
        let q = Quat::from_rotation_x(Swing::AMPLITUDE * (i as f32 / STEPS as f32 * 2.0 - 1.0));
        let turned: Vec<[f32; 2]> = shape
            .iter()
            .map(|p| q * Vec3::new(0.0, p[1], p[0]))
            .map(|v| [v.z + pivot.z, v.y + pivot.y])
            .collect();
        if let (Some(tz), Some(ty)) = (framing::range(&turned, 0), framing::range(&turned, 1)) {
            (z, y) = (
                [z[0].min(tz[0]), z[1].max(tz[1])],
                [y[0].min(ty[0]), y[1].max(ty[1])],
            );
        }
    }
    (z, y)
}

fn fit(x: f32, z: [f32; 2], y: [f32; 2], rotation: Quat, o: &Options, aspect: f32) -> Camera {
    let corners: Vec<Vec3> = [x - DEPTH, x + DEPTH]
        .into_iter()
        .flat_map(|x| z.map(|z| y.map(|y| Vec3::new(x, y, z))))
        .flatten()
        .collect();
    let target = Vec3::new(x, (y[0] + y[1]) * 0.5, (z[0] + z[1]) * 0.5);
    let radius = (z[1] - z[0]).max(y[1] - y[0]).max(0.02) * 0.5;
    framing::fit_points(&corners, target, radius, rotation, o.fov, aspect, o.margin)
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
