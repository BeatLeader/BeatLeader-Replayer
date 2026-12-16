use crate::cli::Options;
use crate::pcref::Pair;
use crate::readback::{mean_diff, read_rgba};
use crate::shots::{Capture, Shots};
use bsr_engine::vivify::VivifyRenderer;
use bsr_engine::{Gpu, Renderer};
use bsr_game::audio::audio_link::AudioLink;
use serde_json::Value;
use std::path::Path;

pub struct VivifyShots {
    pub log_seen: usize,
    pub ab_glsl: Option<VivifyRenderer>,
    pub audio_link: Option<AudioLink>,
}

pub fn attach(renderer: &mut Renderer, gpu: &Gpu, options: &Options, pair: &Pair) {
    if options.vivify.off {
        return;
    }
    let started = std::time::Instant::now();
    let loaded = bsr_engine::vivify::attach(
        &gpu.device,
        &gpu.queue,
        renderer,
        &pair.files,
        &pair.map,
        options.vivify.shaders.as_deref(),
        pair.game_version.as_deref(),
        options.vivify.prime_all,
    );
    renderer.set_vivify(loaded);
    if let Some(vivify) = &renderer.vivify {
        println!(
            "vivify: {} ({:.0} ms)",
            vivify.report,
            started.elapsed().as_secs_f64() * 1000.0
        );
        println!("vivify load: {}", vivify.load_report);
        for l in vivify.log.iter().take(40) {
            println!("  vivify: {l}");
        }
    }
}

pub fn ab_renderer(
    renderer: &Renderer,
    gpu: &Gpu,
    options: &Options,
    pair: &Pair,
) -> Option<VivifyRenderer> {
    if options.vivify.ab {
        bsr_engine::vivify::attach(
            &gpu.device,
            &gpu.queue,
            renderer,
            &pair.files,
            &pair.map,
            Some("glsl"),
            pair.game_version.as_deref(),
            false,
        )
    } else {
        None
    }
}

/// The game run's frames time the prefabs' spawn frames (without them, the replay's).
pub fn spawn_frames(frames: &bsr_particles::FrameTimes) -> Option<bsr_engine::vivify::SpawnFrames> {
    (!frames.times.is_empty()).then(|| bsr_engine::vivify::SpawnFrames {
        times: frames.times.iter().map(|&t| t as f32).collect(),
        delta_times: frames.delta_times.iter().map(|&d| d as f32).collect(),
    })
}

/// As the game stepped them (the page steps at 90 Hz).
pub fn set_particle_path_frame(options: &Options, frames64: &[f64], time_scale: f32) {
    let mut steps: Vec<f64> = frames64
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|d| *d > 1e-4 && *d < 0.1)
        .collect();
    steps.sort_by(f64::total_cmp);
    let dt = match options.vivify.path_hz {
        Some(hz) => Some(1.0 / hz),
        None => steps.get(steps.len() / 2).map(|d| *d / time_scale as f64),
    };
    bsr_particles::sim::set_path_frame(dt);
    if let Some(dt) = dt {
        println!(
            "vivify particle paths: {:.3} ms steps ({:.1} Hz)",
            dt * 1000.0,
            1.0 / dt
        );
    }
}

fn audio_dump(pair: &Path, t: f64) -> Option<(String, Vec<f32>)> {
    let suffix = format!("-t{t:.3}.AudioTexture.rgbaf32");
    let f = std::fs::read_dir(pair.join("probe"))
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().ends_with(&suffix))
        })?;
    let bytes = std::fs::read(&f).ok()?;
    let px: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    Some((f.file_name()?.to_string_lossy().to_string(), px))
}

fn audio_link_cmp(ours: &[f32], game: &[f32]) -> Vec<String> {
    let px = |t: &[f32], x: usize, y: usize, c: usize| {
        t.get((y * 128 + x) * 4 + c).copied().unwrap_or(0.0)
    };
    let group =
        |name: &str, xs: std::ops::Range<usize>, ys: std::ops::Range<usize>, cs: &[usize]| {
            let (mut sum, mut max, mut n) = (0.0f64, 0.0f32, 0usize);
            for y in ys.clone() {
                for x in xs.clone() {
                    for &c in cs {
                        let (a, b) = (px(ours, x, y, c), px(game, x, y, c));
                        if a.is_nan() || b.is_nan() {
                            continue;
                        }
                        let d = (a - b).abs();
                        sum += d as f64;
                        max = max.max(d);
                        n += 1;
                    }
                }
            }
            let mean_ours = ys
                .clone()
                .flat_map(|y| xs.clone().map(move |x| (x, y)))
                .map(|(x, y)| px(ours, x, y, cs[0]) as f64)
                .sum::<f64>()
                / (xs.len() * ys.len()).max(1) as f64;
            let mean_game = ys
                .clone()
                .flat_map(|y| xs.clone().map(move |x| (x, y)))
                .map(|(x, y)| px(game, x, y, cs[0]) as f64)
                .sum::<f64>()
                / (xs.len() * ys.len()).max(1) as f64;
            format!(
                "{name}: mean |d| {:.4} max {:.4} (means ours {mean_ours:.4} game {mean_game:.4})",
                sum / n.max(1) as f64,
                max
            )
        };
    let mut out = vec![
        group("4-band head (x 0)", 0..1, 0..4, &[0]),
        group("4-band history (x 1..127)", 1..128, 0..4, &[0]),
        group("DFT magEQ / filtered", 0..128, 4..6, &[1, 2]),
        group("VU RMS / peak (8, 22)", 8..9, 22..23, &[0, 1, 2, 3]),
        group("VU markers (9, 22)", 9..10, 22..23, &[0, 1, 2, 3]),
        group("autogain (11, 22)", 11..12, 22..23, &[0, 1]),
        group("history timing (4, 23)", 4..5, 23..24, &[0]),
        group("filtered bands", 0..16, 28..32, &[0]),
        group("filtered VU", 24..28, 28..32, &[0]),
    ];
    for b in 0..4 {
        out.push(group(&format!("history band {b}"), 1..128, b..b + 1, &[0]));
        out.push(group(
            &format!("filtered band {b}"),
            0..16,
            28 + b..29 + b,
            &[0],
        ));
    }
    let chrono = |t: &[f32], x: usize, y: usize| {
        (0..4)
            .map(|c| px(t, x, y, c) as u32 * (1u32 << (10 * c)))
            .fold(0u32, |a, v| a.wrapping_add(v)) as i64
            - (1i64 << 30)
    };
    let cells: Vec<String> = (0..4)
        .flat_map(|y| (16..24).map(move |x| (x, 28 + y)))
        .map(|(x, y)| format!("({x},{y}) {}/{}", chrono(ours, x, y), chrono(game, x, y)))
        .collect();
    out.push(format!(
        "chronotensity - 2^30 (ours/game): {}",
        cells.join(" ")
    ));
    out
}

fn particle_dumps(
    freezes: &[(f64, Value)],
    t: f64,
) -> Vec<(String, u32, Vec<bsr_particles::sim::DumpParticle>)> {
    let Some((_, dump)) = freezes.iter().find(|(s, _)| (s - t).abs() < 0.01) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for s in dump["components"]["ParticleSystem"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let path = s["path"].as_str().unwrap_or("");
        let Some((_, rest)) = path.split_once(':') else {
            continue;
        };
        let p = &s["particles"];
        if !rest.split('/').next().unwrap_or("").ends_with("(Clone)")
            || p["isPlaying"].as_bool() != Some(true)
        {
            continue;
        }
        let Some(seed) = p["randomSeed"].as_u64() else {
            continue;
        };
        let parts = p["list"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|q| {
                let r3 = q["rot3"]
                    .as_array()
                    .filter(|a| a.len() == 3)
                    .map(|a| [0, 1, 2].map(|i| a[i].as_f64().unwrap_or(0.0)));
                Some(bsr_particles::sim::DumpParticle {
                    age: q["age"].as_f64()?,
                    life: q["startLife"].as_f64().or(q["life"].as_f64())?,
                    random_seed: q["seed"].as_u64().map(|x| x as u32),
                    size: q["size"].as_f64(),
                    rotation_3d: r3,
                })
            })
            .collect();
        out.push((rest.to_string(), seed as u32, parts));
    }
    out
}

impl Shots<'_> {
    pub fn vivify_capture_state(&mut self, t_shot: f64, t: f64, pose_index: u32) {
        let options = &self.options.vivify;
        let Some(vivify) = self.renderer.vivify.as_mut() else {
            return;
        };
        let dumps = if self.options.no_particle_dump || options.no_game_seeds {
            Vec::new()
        } else {
            particle_dumps(&self.freezes, t_shot)
        };
        for l in vivify.anchor_particle_dumps(t as f32, &dumps) {
            println!("  vivify particles: {l}");
        }
        let audio = if options.no_audio_dump {
            None
        } else {
            audio_dump(&self.pair.dir, t_shot)
        };
        if let Some((name, _)) = &audio {
            println!("  vivify: AudioLink texture from the capture's {name}");
        }
        vivify.set_audio_link_texels(&self.gpu.queue, audio.as_ref().map(|(_, px)| px.as_slice()));
        let ours = options.audio_ours;
        let cmp = options.audio_link_cmp;
        if let (true, true, Some((l, r, rate))) =
            (vivify.reads_audio_link(), ours || cmp, &self.song.stereo)
        {
            let pcm = bsr_game::audio::audio_link::Pcm {
                left: l,
                right: r,
                rate: *rate,
            };
            let frames = &self.run_frames;
            let game = &self.game;
            let audio_link = self.vivify.audio_link.get_or_insert_with(|| {
                let mut a = AudioLink::new();
                a.newest_last = !options.audio_link_reversed;
                a.set_frames(if frames.is_empty() || options.audio_link_replay_frames {
                    &game.level().replay.times
                } else {
                    frames
                });
                a
            });
            let mut tex = Vec::new();
            let started = std::time::Instant::now();
            audio_link.prepare(pcm, t_shot as f32, &mut || true);
            if options.audio_link_dump {
                audio_link.texture(
                    pcm,
                    t_shot as f32,
                    None,
                    self.song.length,
                    &[[0.0; 4]; 4],
                    &mut tex,
                );
                let bytes: Vec<u8> = tex.iter().flat_map(|value| value.to_le_bytes()).collect();
                let file = self
                    .options
                    .out
                    .join(format!("audiolink-t{t_shot:.3}.rgbaf32"));
                std::fs::write(&file, bytes).expect("audio link dump");
                println!("  audio-link: ours (play) -> {}", file.display());
            }
            if cmp {
                audio_link.texture(
                    pcm,
                    t_shot as f32,
                    Some(20),
                    self.song.length,
                    &[[0.0; 4]; 4],
                    &mut tex,
                );
                if let Some((name, game_px)) = audio_dump(&self.pair.dir, t_shot) {
                    for l in audio_link_cmp(&tex, &game_px) {
                        println!("  audio-link vs {name}: {l}");
                    }
                }
            }
            if ours {
                audio_link.texture(
                    pcm,
                    t_shot as f32,
                    Some(61 * pose_index),
                    self.song.length,
                    &[[0.0; 4]; 4],
                    &mut tex,
                );
                vivify.set_audio_link_analysis(&self.gpu.queue, &tex);
                println!(
                    "  vivify: AudioLink analysis ({} frames, {:.1} ms)",
                    audio_link.frame_count(),
                    started.elapsed().as_secs_f64() * 1000.0
                );
            }
        }
    }

    pub fn vivify_earlier_frames(&mut self, capture: &Capture) {
        let (t, w, h) = (capture.t, capture.w, capture.h);
        for _ in 0..16 {
            let Some(tc) = self
                .renderer
                .vivify
                .as_mut()
                .and_then(|v| v.pending_capture(t as f32, 1.0 / 90.0))
            else {
                break;
            };
            let tc = tc as f64;
            self.advance_to(tc);
            self.renderer.render(
                &self.gpu.device,
                &self.gpu.queue,
                &capture.target,
                w,
                h,
                tc as f32,
            );
            println!("  vivify: the frame at {tc:.3} s drawn first (a screen texture's content)");
        }
        let options = &self.options.vivify;
        if let Some(vivify) = self.renderer.vivify.as_mut() {
            vivify.collisions_off = options.no_collisions;
            vivify.dump_before = options.dump_before.is_some();
            vivify.screen_base = options.harness_play.map(|(w, h, _)| [w, h]);
        }
        let Some(from) = self
            .renderer
            .vivify
            .as_ref()
            .and_then(|v| v.feedback_from(t as f32, 1.0 / 90.0))
            .filter(|_| !options.no_history)
        else {
            return;
        };
        let mut times: Vec<f64> = if self.run_frames.is_empty() {
            let n = ((t - from as f64) * 90.0).floor().max(0.0) as usize;
            (0..n).map(|k| from as f64 + k as f64 / 90.0).collect()
        } else {
            self.run_frames
                .iter()
                .map(|&f| f as f64)
                .filter(|&f| f >= from as f64 && f < t - 1e-4)
                .collect()
        };
        if times.len() > 1200 {
            times.drain(..times.len() - 1200);
        }
        let play = options.harness_play.map(|(pw, ph, fov)| {
            let tex = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("harness play"),
                size: wgpu::Extent3d {
                    width: pw,
                    height: ph,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            (tex.create_view(&Default::default()), pw, ph, fov)
        });
        let shot_fov = self.renderer.camera.fov_y;
        if let Some((_, _, _, fov)) = &play {
            self.renderer.camera.fov_y = *fov;
        }
        for &tc in &times {
            self.advance_to(tc);
            match &play {
                Some((view, pw, ph, _)) => self.renderer.render(
                    &self.gpu.device,
                    &self.gpu.queue,
                    view,
                    *pw,
                    *ph,
                    tc as f32,
                ),
                None => self.renderer.render(
                    &self.gpu.device,
                    &self.gpu.queue,
                    &capture.target,
                    w,
                    h,
                    tc as f32,
                ),
            }
        }
        self.renderer.camera.fov_y = shot_fov;
        // then the harness's freeze: its captureSettle 60 frames at the shot's camera and size, the
        // time stopped
        if play.is_some() {
            for _ in 0..60 {
                self.advance_to(t);
                self.renderer.render(
                    &self.gpu.device,
                    &self.gpu.queue,
                    &capture.target,
                    w,
                    h,
                    t as f32,
                );
            }
        }
        println!(
            "  vivify: {} feedback frames from {from:.3} s drawn first{}",
            times.len(),
            play.as_ref().map_or(String::new(), |p| format!(
                " (harness play {} x {}, fov {})",
                p.1, p.2, p.3
            ))
        );
    }

    pub fn vivify_render_dumps(&mut self, capture: &Capture) {
        let n = capture.n;
        let options = &self.options.vivify;
        let gpu = self.gpu;
        if let (true, Some(vivify)) = (options.frame_report, &self.renderer.vivify) {
            println!("vivify frame, shot {n}:\n{}", vivify.frame_report());
        }
        if let (true, Some(vivify)) = (options.digest, &self.renderer.vivify) {
            for l in vivify.state_digest() {
                println!("vivify digest, shot {n}: {l}");
            }
            for l in vivify.tess_headers(&gpu.device, &gpu.queue) {
                println!("vivify digest, shot {n}: {l}");
            }
            for l in vivify.log.iter().skip(self.vivify.log_seen) {
                println!("vivify log, shot {n}: {l}");
            }
            self.vivify.log_seen = vivify.log.len();
        }
        if let Some((_, lines)) = self
            .renderer
            .vivify
            .as_mut()
            .and_then(|v| v.particle_debug.take())
        {
            println!("vivify particles, shot {n}: {}", lines.len());
            for l in lines {
                println!("  vpsys {l}");
            }
        }
        if let (Some(dir), Some(vivify)) = (&options.probe_dump, &self.renderer.vivify) {
            for (k, size, faces) in vivify.probe_faces_rgba8(&gpu.device, &gpu.queue) {
                let mut img = image::RgbaImage::new(size * 6, size);
                for (f, px) in faces.iter().enumerate() {
                    let face =
                        image::RgbaImage::from_raw(size, size, px.clone()).expect("probe face");
                    image::imageops::replace(&mut img, &face, (f as u32 * size) as i64, 0);
                }
                let path = Path::new(dir).join(format!("probe{k}-shot{n}.png"));
                img.save(&path).expect("--vivify-probe-dump: write");
                println!("  vivify: probe {k} faces -> {}", path.display());
            }
        }
        if let (Some(names), Some(vivify)) = (&options.dump_render_textures, &self.renderer.vivify)
        {
            for name in names.split(',') {
                println!("vivify rt dump, shot {n}:");
                for l in vivify.render_texture_dump(&gpu.device, &gpu.queue, name) {
                    println!("{l}");
                }
                if let (Some(dir), Some((w, h, px))) = (
                    &options.dump_render_textures_raw,
                    vivify.render_texture_texels(&gpu.device, &gpu.queue, name),
                ) {
                    let path = Path::new(dir).join(format!("{name}-shot{n}.rgbaf32"));
                    let bytes: Vec<u8> = px
                        .iter()
                        .flat_map(|p| p.iter().flat_map(|c| c.to_le_bytes()))
                        .collect();
                    std::fs::write(&path, bytes).expect("--vivify-dump-rt-raw: write");
                    println!("  vivify: {name} {w} x {h} -> {}", path.display());
                }
            }
        }
        if let (Some(dir), Some(vivify)) = (&options.dump_before, &self.renderer.vivify) {
            if let Some((w, h, px)) = vivify.before_texels(&gpu.device, &gpu.queue) {
                let path = Path::new(dir).join(format!("before-shot{n}.rgbaf32"));
                let bytes: Vec<u8> = px
                    .iter()
                    .flat_map(|p| p.iter().flat_map(|c| c.to_le_bytes()))
                    .collect();
                std::fs::write(&path, bytes).expect("--vivify-dump-before: write");
                println!(
                    "  vivify: the MainEffect's source {w} x {h} -> {}",
                    path.display()
                );
            } else {
                println!("  vivify: no BeforeMainEffect image this frame");
            }
        }
        if let (true, Some(vivify)) = (options.cost, &self.renderer.vivify) {
            println!("vivify cost, shot {n}: {}", vivify.frame_cost_report());
        }
        if let (Some(names), Some(vivify)) = (&options.uniforms, &self.renderer.vivify) {
            for name in names.split(',') {
                for l in vivify.draw_uniforms(name) {
                    println!("vivify uniforms, shot {n}: {l}");
                }
            }
            for (key, val) in vivify.provider_values() {
                println!("vivify providers, shot {n}: {key} = {val:?}");
            }
        }
    }

    pub fn vivify_ab(&mut self, capture: &Capture) {
        let (n, t, w, h) = (capture.n, capture.t, capture.w, capture.h);
        let (Some(_), true) = (&self.vivify.ab_glsl, self.renderer.vivify.is_some()) else {
            return;
        };
        let mut names = self.renderer.vivify.as_ref().unwrap().shader_names();
        for s in self.vivify.ab_glsl.as_ref().unwrap().shader_names() {
            if !names.contains(&s) {
                names.push(s);
            }
        }
        names.sort();
        let offset = self.renderer.vivify.as_ref().unwrap().time_helper_offset;
        let (gpu, game, frame) = (self.gpu, &self.game, &self.frame);
        let render_with = |renderer: &mut Renderer,
                           glsl: &mut Option<VivifyRenderer>,
                           use_glsl: bool,
                           only: Option<&str>|
         -> Vec<u8> {
            if use_glsl {
                let dx = renderer.vivify.take();
                renderer.set_vivify(glsl.take());
                *glsl = dx;
            }
            if let Some(vivify) = renderer.vivify.as_mut() {
                vivify.time_helper_offset = offset;
                vivify.only_shader = only.map(str::to_string);
                vivify.set_tracks(game.level(), game.track_frame(), t as f32);
            }
            renderer
                .objects
                .update(&gpu.device, &gpu.queue, game.level(), frame);
            renderer.render(&gpu.device, &gpu.queue, &capture.target, w, h, t as f32);
            let px = read_rgba(gpu, &capture.texture, w, h);
            if let Some(vivify) = renderer.vivify.as_mut() {
                vivify.only_shader = None;
            }
            if use_glsl {
                let gl = renderer.vivify.take();
                renderer.set_vivify(glsl.take());
                *glsl = gl;
            }
            px
        };
        let stat = |a: &[u8], b: &[u8]| {
            (
                mean_diff(a, b),
                a.chunks_exact(4)
                    .zip(b.chunks_exact(4))
                    .filter(|(x, y)| (0..3).any(|c| (x[c] as i32 - y[c] as i32).abs() > 8))
                    .count(),
            )
        };
        let a = render_with(&mut self.renderer, &mut self.vivify.ab_glsl, false, None);
        let b = render_with(&mut self.renderer, &mut self.vivify.ab_glsl, true, None);
        let (m, px) = stat(&a, &b);
        println!("ab shot {n} frame: dxbc vs glsl {m:.3} ({px} px > 8)");
        for s in &names {
            let a = render_with(&mut self.renderer, &mut self.vivify.ab_glsl, false, Some(s));
            let b = render_with(&mut self.renderer, &mut self.vivify.ab_glsl, true, Some(s));
            let (m, px) = stat(&a, &b);
            println!("ab shot {n} shader {s}: dxbc vs glsl {m:.3} ({px} px > 8)");
        }
        self.renderer
            .objects
            .update(&gpu.device, &gpu.queue, game.level(), frame);
    }
}
