use crate::scene::ReplayScene;
use bsr_engine::{Gpu, Renderer};
use bsr_game::FrameState;

pub(crate) fn summary(v: &mut [f64]) -> (f64, f64, f64) {
    v.sort_by(f64::total_cmp);
    (
        v.iter().sum::<f64>() / v.len().max(1) as f64,
        v[v.len() * 99 / 100],
        *v.last().unwrap(),
    )
}

pub(crate) fn effects(scene: &ReplayScene, fps: f64) {
    let level = scene.game.level();
    let debris = bsr_game::objects::debris::NoteDebrisSpawner::new(level, &scene.notes, None);
    let trails = bsr_game::objects::saber_trail::SaberTrails::new(level);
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
            let pose = level
                .replay
                .pose_at(t as f32, bsr_game::Tracked::Left)
                .unwrap_or_default();
            let t0 = std::time::Instant::now();
            trails.frame(0, t as f32, pose, None, glam::Vec4::ONE, &mut rows);
            let pose = level
                .replay
                .pose_at(t as f32, bsr_game::Tracked::Right)
                .unwrap_or_default();
            trails.frame(1, t as f32, pose, None, glam::Vec4::ONE, &mut rows);
            t_us[i] = t_us[i].min(t0.elapsed().as_secs_f64() * 1e6);
        }
    }
    let (dm, d99, dmax) = summary(&mut d_us);
    let (tm, t99, tmax) = summary(&mut t_us);
    println!("effects bench {n} frames: debris {} cuts, {:.1} live halves/frame, frame mean {dm:.2} us p99 {d99:.2} max {dmax:.1}; trails (both) mean {tm:.2} us p99 {t99:.2} max {tmax:.1}", debris.cuts().count(), live as f64 / n as f64);
}

pub(crate) fn vivify(
    scene: &mut ReplayScene,
    renderer: &mut Renderer,
    gpu: &Gpu,
    format: wgpu::TextureFormat,
    frame: &mut FrameState,
    fps: f64,
    sweeps: usize,
) {
    let (bw, bh) = (960u32, 540u32);
    let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bench"),
        size: wgpu::Extent3d {
            width: bw,
            height: bh,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let tv = tex.create_view(&Default::default());
    let end = scene
        .game
        .level()
        .replay
        .times
        .last()
        .copied()
        .unwrap_or(0.0) as f64;
    let n = (end * fps) as usize;
    let mut cpu = vec![f64::INFINITY; n];
    let mut parts: Vec<(&'static str, f64)> = Vec::new();
    for s in 0..sweeps {
        for (i, c) in cpu.iter_mut().enumerate() {
            let t = i as f64 / fps;
            let t0 = std::time::Instant::now();
            scene.game.frame(t, frame);
            renderer
                .objects
                .update(&gpu.device, &gpu.queue, scene.game.level(), frame);
            if let Some(v) = renderer.vivify.as_mut() {
                v.set_tracks(scene.game.level(), scene.game.track_frame(), t as f32);
            }
            renderer.camera.position = frame.head.position;
            renderer.camera.rotation = frame.head.rotation;
            renderer.render(&gpu.device, &gpu.queue, &tv, bw, bh, t as f32);
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            *c = c.min(ms);
            if s == 0 {
                if let (true, Some(v)) = (ms > 40.0, &renderer.vivify) {
                    println!(
                        "  slow frame {t:.2} s: {ms:.1} ms; vivify {}",
                        v.frame_cost_report()
                    );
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
    let parts: Vec<String> = parts
        .iter()
        .map(|(name, ms)| format!("{name} {:.3}", ms / n.max(1) as f64))
        .collect();
    println!("  vivify parts, mean ms per frame: {}", parts.join(", "));
}

pub(crate) fn frames(
    scene: &mut ReplayScene,
    renderer: &mut Renderer,
    gpu: &Gpu,
    frame: &mut FrameState,
    fps: f64,
) {
    let end = scene
        .game
        .level()
        .replay
        .times
        .last()
        .copied()
        .unwrap_or(0.0) as f64;
    let (mut game_us, mut update_us, mut bytes) = (Vec::new(), Vec::new(), 0usize);
    let mut t = 0.0;
    while t < end {
        let t0 = std::time::Instant::now();
        scene.game.frame(t, frame);
        game_us.push(t0.elapsed().as_secs_f64() * 1e6);
        let t0 = std::time::Instant::now();
        renderer
            .objects
            .update(&gpu.device, &gpu.queue, scene.game.level(), frame);
        update_us.push(t0.elapsed().as_secs_f64() * 1e6);
        bytes += renderer.objects.stats.upload_bytes;
        gpu.queue.submit(None);
        t += 1.0 / fps;
    }
    let n = game_us.len();
    let worst = update_us
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, v)| (i as f64 / fps, *v))
        .unwrap_or_default();
    println!(
        "bench: slowest objects.update at song time {:.2} ({:.0} us)",
        worst.0, worst.1
    );
    let (gm, g99, gmax) = summary(&mut game_us);
    let (um, u99, umax) = summary(&mut update_us);
    println!("bench {n} frames: game.frame mean {gm:.1} us p99 {g99:.1} max {gmax:.0}; objects.update mean {um:.1} us p99 {u99:.1} max {umax:.0}; upload {:.1} KB/frame", bytes as f64 / n as f64 / 1024.0);
}
