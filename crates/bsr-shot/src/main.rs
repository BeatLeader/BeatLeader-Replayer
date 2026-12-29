//! bsr-shot --pair <webparity cmp dir> [--shots 1,3] [--out <dir>] [--envs <packs dir>]: a pcref
//! capture's shots rendered and compared with the game's frames.

mod cli;
mod clocks;
mod diagnostics;
mod ext;
mod lights;
mod particles;
mod pcref;
mod readback;
mod setup;
mod shots;
mod song;
#[cfg(feature = "vivify")]
mod video;
#[cfg(feature = "vivify")]
mod vivify;

use bsr_engine::Renderer;
use bsr_game::{FrameState, Game, Level, LightFrame, LightShow, ReplayTrack};
use cli::Options;
use pcref::Pair;

fn main() {
    let mut options = Options::from_args(std::env::args());
    std::fs::create_dir_all(&options.out).expect("out dir");
    if let Some(pairs) = &options.path_map {
        pcref::PATH_MAP.set(pairs.clone()).expect("path map");
    }
    let pair = Pair::load(&options);
    if pair.main_effect_off() && !options.no_bloom {
        println!("settings.ini: quality.main_fx=off, rendered as --no-bloom");
        options.no_bloom = true;
    }
    let pack_bytes = pair.environment_pack(&options);

    let chroma = options.chroma();
    if chroma != bsr_game::ChromaSettings::default() {
        let m = bsr_game::level::Mods::of(&pair.map, &chroma);
        println!(
            "chroma settings: {chroma:?} (Chroma runs: {}, note colors off: {})",
            m.chroma, m.no_note_colors
        );
    }
    let gameclock = clocks::gameclock(&pair.dir, options.frames_file.as_deref());
    let run_frames = clocks::frame_times(gameclock.as_ref());
    let mut level = Level::new(
        &pair.map,
        &pair.replay,
        &bsr_game::Options {
            chroma,
            ..bsr_game::Options::default()
        },
    );
    if !run_frames.is_empty() {
        level.set_run_deliveries(&run_frames, &clocks::clock_freezes(gameclock.as_ref()));
    }
    let mut game = Game::new(level);
    let track = ReplayTrack::new(&pair.replay);
    let pack = bsr_pack::Pack::read(&pack_bytes).expect("pack");
    let crossing_dts = clocks::crossing_dts(&pair.run_dir);
    let light_options =
        lights::light_options(&options, &pair, &track, &run_frames, gameclock.as_ref());
    let preset_map = lights::preset_map(&options, &pair.map);
    let light_map = preset_map.as_ref().unwrap_or(&pair.map);
    if !options.no_arc_clock {
        if let Some(c) = gameclock.as_ref() {
            game.set_arc_run_clock(Some(clocks::arc_run_clock(c, &pair.dir)));
        }
    }
    let mut show = LightShow::new(light_map, &pack, &track.times, &light_options);
    if !options.no_lane_rotation {
        show.set_level(game.level());
    }
    if options.diagnostics.fx {
        diagnostics::show::fx(
            &mut show,
            &pack,
            pair.shots(),
            options.diagnostics.fx_scan.as_deref(),
        );
        return;
    }
    if options.diagnostics.debris_scan {
        diagnostics::debris::debris_scan(
            &game,
            &pair,
            &pack.meta.env,
            &run_frames,
            gameclock.as_ref(),
            &crossing_dts,
        );
        return;
    }
    if options.diagnostics.sparkles_scan || options.diagnostics.sparkles_pairs {
        diagnostics::sparkles::sparkles_scan(
            &game,
            &pair,
            &run_frames,
            gameclock.as_ref(),
            &crossing_dts,
            setup::object_colors(&pack, &pair.map),
            options.diagnostics.sparkles_pairs,
        );
        return;
    }

    let gpu = setup::device(&options);
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = Renderer::new(&gpu.device, &gpu.queue, format);
    renderer.random_value = Some(0.25);
    // the harness's probe answers CutoutEffect.Start's Random.onUnitSphere with the same fixed
    // random
    renderer.objects.fixed_random = Some(0.25);
    renderer.particle_harness = true;
    renderer.set_precise_particles(!options.fast_particles);
    let freezes = clocks::probe_freezes(&pair.dir);
    let probe_clocks = clocks::probe_clocks(&freezes);
    if options.shader_clock.is_none() && probe_clocks.is_empty() {
        println!("no probe clocks for this run: shader clock = song time");
    }
    setup::configure(&mut renderer, &gpu, &options);
    let t0 = std::time::Instant::now();
    let stats = renderer
        .load_env(&gpu.device, &gpu.queue, &pack_bytes)
        .expect("load pack");
    setup::environment_parts(&mut renderer, &options);
    let anim_clock = setup::anim_clock(&renderer, &track, &freezes, options.no_anim_clock);
    renderer.set_anim_clock(anim_clock);
    renderer.bind_light_show(&gpu.device, &gpu.queue, show.rig());
    if options.list_parts {
        println!("parts bound {}", renderer.env_parts_json());
    }
    renderer.debug_set_collisions(!options.no_collisions);
    renderer.set_color_scheme(&gpu.device, &gpu.queue, show.scheme());
    renderer.set_particle_events(
        &bsr_particles::BasicEvents::from_map(light_map),
        show.scheme(),
    );
    if let Some(particles) = renderer.particles_mut() {
        particles.set_time_scale(track.time_scale as f64);
    }
    let frame_times = clocks::particle_frame_times(gameclock.as_ref());
    #[cfg(feature = "vivify")]
    vivify::set_particle_path_frame(&options, &frame_times.times, track.time_scale);
    let first_clock = probe_clocks
        .iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|c| c.1 as f64);
    let colors = setup::object_colors(&pack, &pair.map);
    let mirrored = game.level().mirrored;
    game.set_provider_colors(colors.provider_colors(show.scheme(), mirrored));
    setup::objects(
        &mut renderer,
        &gpu,
        &options,
        &pair,
        &game,
        &pack,
        colors,
        setup::RunFrames {
            times: &run_frames,
            gameclock: gameclock.as_ref(),
            crossing_dts: &crossing_dts,
        },
    );
    #[cfg(feature = "vivify")]
    let video_on = video::video_targets(&options);
    #[cfg(feature = "vivify")]
    vivify::attach(&mut renderer, &gpu, &options, &pair);
    #[cfg(feature = "vivify")]
    if let Some(v) = renderer.vivify.as_mut() {
        v.set_spawn_frames(vivify::spawn_frames(&frame_times, gameclock.as_ref()));
    }
    ext::attach(&mut renderer, &gpu, &options, &game, &pair.replay, colors);
    #[cfg(feature = "vivify")]
    let vivify_shots = vivify::VivifyShots {
        log_seen: renderer.vivify.as_ref().map_or(0, |v| v.log.len()),
        ab_glsl: vivify::ab_renderer(&renderer, &gpu, &options, &pair).map(|mut v| {
            v.set_spawn_frames(vivify::spawn_frames(&frame_times, gameclock.as_ref()));
            v
        }),
        audio_link: None,
        harness_play: pair.harness_play(),
        videos: video::Videos::new(&renderer, &pair, video_on),
        frozen_holds: clocks::frozen_holds(&pair.dir),
    };
    println!(
        "loaded in {:.0} ms: {:?}",
        t0.elapsed().as_secs_f64() * 1000.0,
        renderer.env_stats().unwrap_or(stats)
    );
    if let Some(r) = gpu.device.generate_allocator_report() {
        println!(
            "gpu allocator: {} bytes allocated, {} reserved",
            r.total_allocated_bytes, r.total_reserved_bytes
        );
    }
    diagnostics::show::chroma_report(&show, options.diagnostics.chroma);
    let song = song::Song::load(&pair, options.no_spectrum);
    renderer.set_fire_events(show.fire_color_events(), song.length);
    setup::video_cover(&mut renderer, &gpu, &options, &pair);
    let mut frame = FrameState::default();
    let mut lights = LightFrame::default();
    if let Some(end) = options.diagnostics.track_sweep {
        diagnostics::show::track_sweep(&mut game, &mut show, &mut frame, &mut lights, end);
    }
    // BSQBenchmark Capture.Shoot: captureSettle + 1 frames per pose at Time.timeScale 0, so the cut
    // debris hold still
    let settle = pair.captures["settle"].as_u64().unwrap_or(60) as u32;
    let run_dts = clocks::run_dts(&pair.run_dir);
    if let Some(x) = renderer.ext.as_mut() {
        x.target_fps = ext::ExtClock::target_fps(&run_dts);
    }
    let ext_clock = ext::ExtClock::new(&run_dts, options.ext.song_dt);
    let mut shots = shots::Shots {
        options: &options,
        pair: &pair,
        pack: &pack,
        gpu: &gpu,
        format,
        renderer,
        game,
        show,
        track,
        song,
        frame,
        lights,
        run_frames,
        frame_times,
        freezes,
        probe_clocks,
        first_clock,
        crossing_dts,
        settle,
        ext_clock,
        #[cfg(feature = "vivify")]
        vivify: vivify_shots,
        totals: Vec::new(),
    };
    for (k, shot) in pair.shots().iter().enumerate() {
        shots.shoot(k, shot);
    }
    shots.finish();
}
