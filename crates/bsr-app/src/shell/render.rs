use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use super::{apply_no_indirect_draws, limits};
use crate::app::{App, RenderLoad};
use crate::background::Task;
use crate::cli::Launch;
use crate::platform::EncoderSpec;
use crate::render::{part_path, ClipSpec, CropReader, Encoder, Nv12Reader, Progress, RenderSpec};
use crate::{gpu, platform};

const LOAD_SLEEP: Duration = Duration::from_millis(16);
const LONGEST_LOAD: Duration = Duration::from_secs(600);
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
/// Frames read back and waiting for the GIF's encoder.
const CLIP_QUEUE: usize = 4;

/// `--render`: the launch's replay into a video (or a clip into a GIF), then the process ends.
pub(crate) fn run_render(launch: Launch, spec: RenderSpec) -> Result<(), String> {
    let (width, height) = launch.size;
    let system_gpu = platform::SystemGpu::hold();
    let (gpu, _) = gpu::open(None, limits(&launch), launch.vulkan, launch.dxc.as_deref())?;
    apply_no_indirect_draws(&launch);
    system_gpu.offscreen_opened(&gpu);
    let mut app = App::new(gpu, width, height, launch.opts.clone())?;
    let part = part_path(&spec.out);
    let result = wait_for_playback(&mut app, width, height)
        .and_then(|()| match spec.clip {
            Some(clip) => render_clip(&mut app, &spec, clip, &part, (width, height)),
            None => render(&mut app, &spec, &part, width, height),
        })
        .and_then(|()| {
            std::fs::rename(&part, &spec.out).map_err(|e| format!("{}: {e}", spec.out.display()))
        });
    app.audio.finish();
    app.net.finish();
    match &result {
        Ok(()) => Progress::Done {
            path: spec.out.display().to_string(),
        }
        .print(),
        Err(error) => {
            let _ = std::fs::remove_file(&part);
            Progress::Failed {
                error: error.clone(),
            }
            .print();
        }
    }
    result
}

/// The first line of the frames: their size and rate.
fn first_progress(total: f64, hardware: Option<bool>, size: (u32, u32), fps: u32) -> Progress {
    Progress::Rendering {
        done: 0.0,
        total,
        speed: None,
        hardware,
        size: Some([size.0, size.1]),
        fps: Some(fps),
    }
}

/// `done` of `total` output seconds, `started` the first frame.
fn progress(done: f64, total: f64, started: Instant) -> Progress {
    Progress::Rendering {
        done: done.min(total),
        total,
        speed: Some(done / started.elapsed().as_secs_f64().max(1e-3)),
        hardware: None,
        size: None,
        fps: None,
    }
}

fn wait_for_playback(app: &mut App, width: u32, height: u32) -> Result<(), String> {
    let since = Instant::now();
    Progress::Loading.print();
    loop {
        app.frame(width, height);
        match app.render_load() {
            RenderLoad::Playing => return Ok(()),
            RenderLoad::Failed(e) => return Err(e),
            RenderLoad::Finished => return Err("the replay ended before it played".into()),
            RenderLoad::Loading => {}
        }
        if since.elapsed() > LONGEST_LOAD {
            return Err("the replay did not load in 10 minutes".into());
        }
        std::thread::sleep(LOAD_SLEEP);
    }
}

/// Frame k shows the song at start + k / fps and the mix's sample n plays at start + n / rate: the playback started
/// at clock 0, and the clock only moves here.
fn render(
    app: &mut App,
    spec: &RenderSpec,
    part: &std::path::Path,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let encoder = Encoder::start(EncoderSpec {
        path: part.to_owned(),
        width,
        height,
        fps: spec.fps,
        bitrate: spec.bitrate,
        audio_rate: app.audio.rate as u32,
        channels: app.audio.channels as u32,
    })?;
    let (start, end) = app.render_span();
    let total = (end - start).max(0.0);
    first_progress(total, Some(encoder.hardware), (width, height), spec.fps).print();
    let mut reader = Nv12Reader::new(app.player.gpu(), width, height);
    let mut mix = Vec::new();
    let mut index = 0u64;
    let started = Instant::now();
    let mut reported = started;
    let mut alive = true;
    loop {
        mix.clear();
        app.audio
            .render_until(index as f64 / spec.fps as f64, &mut mix);
        alive &= encoder.audio(&mix);
        app.frame(width, height);
        for frame in reader.push(app.player.gpu(), &app.scene) {
            alive &= encoder.video(frame);
        }
        index += 1;
        let finished = matches!(app.render_load(), RenderLoad::Finished);
        if !alive || finished {
            break;
        }
        if reported.elapsed() >= PROGRESS_EVERY {
            reported = Instant::now();
            progress(index as f64 / spec.fps as f64, total, started).print();
        }
    }
    mix.clear();
    app.audio
        .render_until(index as f64 / spec.fps as f64, &mut mix);
    encoder.audio(&mix);
    for frame in reader.finish(app.player.gpu()) {
        encoder.video(frame);
    }
    encoder.finish()
}

/// Frame k shows the song at `from` + k / fps (at the replay's speed), up to `until`; frames read back go to the GIF's
/// encoder on a task of their own while the next ones draw. The mix is rendered only to move the clock.
fn render_clip(
    app: &mut App,
    spec: &RenderSpec,
    clip: ClipSpec,
    part: &Path,
    size: (u32, u32),
) -> Result<(), String> {
    let error = |e: &dyn std::fmt::Display| format!("{}: {e}", part.display());
    let file = File::create(part).map_err(|e| error(&e))?;
    let (gif_width, gif_height) = (clip.size.0 as u16, clip.size.1 as u16);
    let mut writer = bsr_gif::GifWriter::new(
        BufWriter::new(file),
        gif_width,
        gif_height,
        &bsr_gif::Options::default(),
    )
    .map_err(|e| error(&e))?;
    let fps = spec.fps as f64;
    let speed = app.base_speed().max(0.01);
    let total = (((clip.until - clip.from) / speed * fps - 1e-6).ceil() as u64).max(1);
    let total_seconds = total as f64 / fps;
    let (frames, received) = sync_channel::<Vec<u8>>(CLIP_QUEUE);
    let encoder = Task::spawn(move || -> Result<u64, String> {
        let mut count = 0;
        for rgba in received {
            writer
                .frame(&rgba, bsr_gif::delay(count, fps))
                .map_err(|e| e.to_string())?;
            count += 1;
        }
        let mut out = writer.finish().map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
        Ok(count)
    });
    first_progress(total_seconds, None, clip.size, spec.fps).print();
    let mut reader = CropReader::new(app.player.gpu(), size, clip.crop, clip.size);
    let mut mix = Vec::new();
    let mut index = 0u64;
    let mut sent = 0u64;
    let started = Instant::now();
    let mut reported = started;
    let mut alive = true;
    // past a speed change on the way, never past the song's end
    let most = total * 4 + spec.fps as u64;
    while alive && index < most {
        mix.clear();
        app.audio.render_until(index as f64 / fps, &mut mix);
        app.frame(size.0, size.1);
        let finished = matches!(app.render_load(), RenderLoad::Finished);
        if index > 0 && (finished || app.current_time() >= clip.until - 1e-6) {
            break;
        }
        for frame in reader.push(app.player.gpu(), &app.scene) {
            alive &= frames.send(frame).is_ok();
            sent += 1;
        }
        index += 1;
        if reported.elapsed() >= PROGRESS_EVERY {
            reported = Instant::now();
            progress(sent as f64 / fps, total_seconds, started).print();
        }
    }
    for frame in reader.finish(app.player.gpu()) {
        alive &= frames.send(frame).is_ok();
    }
    drop(frames);
    let count = encoder
        .wait()
        .ok_or("the GIF's encoder stopped")?
        .map_err(|e| error(&e))?;
    if !alive || count == 0 {
        return Err("the GIF has no frames".into());
    }
    Ok(())
}
