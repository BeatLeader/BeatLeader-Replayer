use crate::cli::Options;
use crate::clocks::{clock_freezes, frame_dts};
use crate::pcref::{maybe_gunzip, Pair};
use bsr_engine::objects::colors::ObjectColors;
use bsr_engine::{gpu, Gpu, Renderer};
use bsr_format::package::LoadedMap;
use bsr_game::{Game, ReplayTrack};
use glam::Vec3;
use serde_json::Value;
use std::path::Path;

/// --vulkan: programs D3D12's FXC refuses compile through SPIR-V there.
pub fn device(options: &Options) -> Gpu {
    let limits = if options.default_limits {
        gpu::LimitsChoice::SpecDefault
    } else {
        gpu::LimitsChoice::Adapter
    };
    let instance = if options.vulkan {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::VULKAN;
        println!("backend: Vulkan (--vulkan)");
        wgpu::Instance::new(desc)
    } else {
        gpu::instance()
    };
    let gpu = pollster::block_on(Gpu::with_features(
        instance,
        None,
        limits,
        options.textures.without_features(),
    ))
    .expect("gpu");
    if limits == gpu::LimitsChoice::SpecDefault {
        println!("device limits: the WebGPU defaults (--default-limits)");
    }
    let features = gpu::texel_features(&gpu.device);
    let expected = match options.textures {
        crate::cli::TexturePath::Astc => bsr_pack::PackTextures::Astc,
        _ => bsr_pack::PackTextures::Bc,
    };
    assert_eq!(
        features.pack_textures(),
        expected,
        "--textures {:?}: this adapter's {features:?} pick the other pack build",
        options.textures
    );
    println!("textures: {:?} ({features:?})", options.textures);
    gpu
}

pub fn configure(renderer: &mut Renderer, gpu: &Gpu, options: &Options) {
    if let Some(bits) = options.engine_ab {
        bsr_engine::material::ENGINE_AB.store(bits, std::sync::atomic::Ordering::Relaxed);
    }
    if options.no_bundles {
        renderer.set_direct_draws(&gpu.device, true);
    }
    if options.vivify.full_layout {
        bsr_engine::vivify::PROGRAM_LAYOUT_AB.store(
            bsr_engine::vivify::AB_FULL_LAYOUT,
            std::sync::atomic::Ordering::Relaxed,
        );
    }
    if let Some(n) = options.vivify.max_textures {
        bsr_engine::vivify::PROGRAM_TEXTURE_LIMIT.store(n, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(m) = options.vivify.anim_colors {
        bsr_engine::vivify::ANIM_COLOR_AB.store(m, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(level) = options.anti_aliasing {
        renderer.set_samples(&gpu.device, bsr_engine::graphics::main_samples(level));
    }
    if let Some(i) = options.mirror_quality {
        renderer.mirror_quality = bsr_engine::graphics::MirrorQuality::from_index(i);
    }
    renderer.set_post_process(!options.no_bloom);
    for (i, view) in &options.side_views {
        renderer.side_views.set(*i, *view);
    }
    if let Some(i) = options.side_fullscreen {
        renderer.side_views.fullscreen = Some(i);
    }
}

pub fn environment_parts(renderer: &mut Renderer, options: &Options) {
    if options.list_parts {
        println!("parts {}", renderer.env_parts_json());
    }
    let parts: Value = serde_json::from_str(&renderer.env_parts_json()).unwrap_or_default();
    for k in &options.hide_parts {
        let known = parts
            .as_array()
            .into_iter()
            .flatten()
            .any(|p| p["key"] == *k);
        assert!(
            known || k == "chroma",
            "--hide-parts: no part {k} in this environment"
        );
    }
    if !options.hide_parts.is_empty() {
        let name = renderer.env_name().unwrap_or("").to_string();
        renderer
            .hidden_env_parts
            .insert(name, options.hide_parts.clone());
    }
    for filter in &options.hide_nodes {
        println!(
            "hidden {} nodes matching {filter:?}",
            renderer.debug_hide_nodes(filter)
        );
    }
    for (name, c) in &options.node_positions {
        println!(
            "moved {} nodes named {name:?} to {c:?}",
            renderer.debug_set_local_position(name, Vec3::new(c[0], c[1], c[2]))
        );
    }
}

/// Culled legacy Animation states read stale: the start is the earliest over every freeze's playing
/// states; a Chroma duplicate's random start runs later (the clone lag).
pub fn anim_clock(
    renderer: &Renderer,
    track: &ReplayTrack,
    freezes: &[(f64, Value)],
    no_anim_clock: bool,
) -> bsr_engine::env::legacy_anim::AnimClock {
    let p = renderer.random_value;
    let mut clock = bsr_engine::env::legacy_anim::AnimClock {
        time_scale: track.time_scale,
        fixed_random: p,
        ..Default::default()
    };
    let num = |v: &Value| {
        v.as_f64()
            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
    };
    let (mut starts, mut clone_starts) = (Vec::new(), Vec::new());
    let dumps: Vec<(f64, f64)> = freezes
        .iter()
        .filter_map(|(t, d)| Some((*t, num(&d["timeSinceLevelLoad"])?)))
        .collect();
    for (_, d) in freezes.iter().filter(|_| p.is_some() && !no_anim_clock) {
        let Some(tsll) = num(&d["timeSinceLevelLoad"]) else {
            continue;
        };
        let comps = &d["components"];
        let random: std::collections::HashSet<&str> = comps["RandomAnimationStartTime"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["enabled"].as_bool() == Some(true) && r["active"].as_bool() == Some(true))
            .filter_map(|r| r["fields"]["_animation"].as_str())
            .collect();
        for a in comps["Animation"].as_array().into_iter().flatten() {
            let path = a["path"].as_str().unwrap_or("");
            if !path
                .split(':')
                .next()
                .unwrap_or("")
                .ends_with("Environment")
                || a["animation"]["isPlaying"].as_bool() != Some(true)
            {
                continue;
            }
            let rs = random.contains(format!("Animation@{path}").as_str());
            for s in a["animation"]["states"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| s["enabled"].as_bool() == Some(true))
            {
                let (Some(time), Some(len)) = (s["time"].as_f64(), s["length"].as_f64()) else {
                    continue;
                };
                let phase = if rs {
                    p.unwrap_or(0.0) as f64 * len
                } else {
                    0.0
                };
                if rs && path.contains("(Clone)") {
                    clone_starts.push(tsll - (time - phase))
                } else {
                    starts.push(tsll - (time - phase))
                }
            }
        }
    }
    let min = |v: &[f64]| v.iter().copied().fold(f64::INFINITY, f64::min);
    let mut start = (!starts.is_empty()).then(|| min(&starts));
    if !clone_starts.is_empty() {
        let cs = min(&clone_starts);
        let s = *start.get_or_insert(cs - bsr_engine::env::legacy_anim::CLONE_START_LAG as f64);
        clock.clone_lag = (cs - s) as f32;
    }
    if let Some(s) = start {
        clock.offsets = dumps
            .iter()
            .map(|(t, tsll)| (*t as f32, (tsll - s - t) as f32))
            .collect();
        println!(
            "anim clock: start {s:.4}, clone lag {:.4}, offsets {:?}",
            clock.clone_lag, clock.offsets
        );
    }
    clock
}

pub fn object_colors(pack: &bsr_pack::Pack, map: &LoadedMap) -> ObjectColors {
    use bsr_game::lights::scheme::{beatmap_scheme, songcore_colors};
    let gc = |c: &bsr_format::info::SchemeColor| [c.r, c.g, c.b, c.a.unwrap_or(0.0)];
    let beatmap = beatmap_scheme(&map.info, &map.difficulty)
        .filter(|b| b.override_notes)
        .map(|b| [gc(&b.saber_a), gc(&b.saber_b), gc(&b.obstacles)]);
    let sc = songcore_colors(&map.info, &map.difficulty);
    ObjectColors::from_environment(&pack.env_data["lighting"]["colorScheme"])
        .with_overrides(beatmap, [sc.color_left, sc.color_right, sc.obstacle])
}

pub struct RunFrames<'a> {
    pub times: &'a [f32],
    pub gameclock: Option<&'a Value>,
    pub crossing_dts: &'a [(f64, f32)],
}

#[allow(clippy::too_many_arguments)]
pub fn objects(
    renderer: &mut Renderer,
    gpu: &Gpu,
    options: &Options,
    pair: &Pair,
    game: &Game,
    pack: &bsr_pack::Pack,
    colors: ObjectColors,
    run_frames: RunFrames,
) {
    let objects_path = options
        .envs
        .parent()
        .unwrap_or(Path::new("."))
        .join("objects.bsobj.gz");
    if options.no_objects {
        return;
    }
    let Ok(bytes) = std::fs::read(&objects_path) else {
        println!("objects: no {}: none drawn", objects_path.display());
        return;
    };
    let raw = maybe_gunzip(bytes, "gunzip");
    match renderer.objects.load_assets(&gpu.device, &gpu.queue, &raw) {
        Ok(st) => println!("objects: {st:?}"),
        Err(e) => println!("objects: {e}"),
    }
    let freezes = std::cell::OnceCell::new();
    let probe_freezes = || freezes.get_or_init(|| crate::clocks::probe_freezes(&pair.dir));
    let frames = run_frames.times;
    if !frames.is_empty() {
        let dts = frame_dts(run_frames.gameclock, frames, run_frames.crossing_dts);
        renderer
            .objects
            .set_frame_clock(Some(bsr_game::objects::beat_effects::FrameClock {
                times: frames.to_vec(),
                dts,
                repeats: crate::clocks::frame_repeats(run_frames.gameclock, frames),
            }));
        renderer.objects.capture_freezes = clock_freezes(run_frames.gameclock);
        renderer.objects.capture_fixed_steps = run_frames
            .gameclock
            .filter(|_| !options.no_fixed_steps)
            .and_then(bsr_game::lights::FixedSteps::from_gameclock)
            .map(|mut steps| {
                steps.interp =
                    crate::clocks::rigidbody_interpolation(run_frames.gameclock, probe_freezes());
                steps
            });
    }
    if !options.no_particle_dump {
        renderer.objects.capture_debris_seed = crate::particles::bomb_debris_seed(probe_freezes());
    }
    renderer.objects.set_level(game.level());
    if !options.no_debris {
        renderer
            .objects
            .set_cut_infos(game.level(), &pair.replay.notes);
    }
    // the main camera culls NoteDebris under reduceDebris
    let player = std::fs::read(pair.dir.join("PlayerData.dat"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    renderer.objects.viewer.debris = player.is_some_and(|p| {
        p["localPlayers"][0]["playerSpecificSettings"]["reduceDebris"] == Value::Bool(false)
    });
    // the captures hide the saber trails (BSQBenchmark Capture.HideTrails)
    renderer.objects.viewer.trails = [if options.trails {
        bsr_engine::viewer::HandTrail::Bright
    } else {
        bsr_engine::viewer::HandTrail::None
    }; 2];
    if let Some(v) = options.trail_intensity {
        renderer.objects.viewer.trail_alpha = v;
    }
    // without screen displacement: the wall cores' ObstacleCoreLW, no note-cut ring
    if options.no_screen_displacement {
        renderer.objects.screen_displacement = false;
    }
    renderer.objects.ab = options.objects_ab;
    hide_object_groups(renderer, options, pair);
    renderer.objects.hidden_objects = options.hidden_objects;
    renderer.objects.set_colors(colors);
    let lane = &pack.env_data["lighting"]["environmentSizeData"]["trackLaneType"];
    renderer.objects.track_lane_y = if lane.as_i64() == Some(0) {
        -100.0
    } else {
        0.0
    };
}

pub fn hide_object_groups(renderer: &mut Renderer, options: &Options, pair: &Pair) {
    // BSQBenchmark disables the cut effects' renderers (NoteDebris, NoteCutParticlesEffect,
    // BombExplosionEffect) unless captureEffects=1
    if pair.run["tweaks"]["captureEffects"].as_str() != Some("1") {
        for g in ["debris", "sparkles", "bombdebris"] {
            renderer.objects.hide_group(g);
        }
    }
    if options.no_screen_displacement {
        renderer.objects.hide_group("shockwave");
    }
    for g in &options.hide_objects {
        assert!(
            renderer.objects.hide_group(g),
            "--hide-objects: unknown group {g}"
        );
    }
}

/// pyro's video screen shows the map's cover without a map event of its type.
pub fn video_cover(renderer: &mut Renderer, gpu: &Gpu, options: &Options, pair: &Pair) {
    let Some(event_type) = renderer.video_event_type().filter(|_| !options.no_cover) else {
        return;
    };
    if pair
        .map
        .beatmap
        .basic_events
        .iter()
        .any(|e| e.event_type == event_type)
    {
        println!("video screen: the map picks a clip (event type {event_type}): not drawn");
    } else {
        match pair
            .files
            .cover_entry(&pair.map.info)
            .map(|e| image::load_from_memory(&e.data))
        {
            Some(Ok(img)) => {
                let rgba = img.to_rgba8();
                renderer.set_video_cover(
                    &gpu.device,
                    &gpu.queue,
                    Some((rgba.as_raw(), rgba.width(), rgba.height())),
                );
                println!("video screen: cover {}x{}", rgba.width(), rgba.height());
            }
            Some(Err(e)) => println!("video screen: cover decode failed: {e}"),
            None => println!("video screen: no cover entry"),
        }
    }
}
