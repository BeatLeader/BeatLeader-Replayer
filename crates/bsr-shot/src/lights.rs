use crate::cli::Options;
use crate::clocks::lights_pcref_clocks;
use crate::pcref::{environment_scene, Pair};
use bsr_format::package::LoadedMap;
use bsr_game::{LightOptions, ReplayTrack};
use serde_json::Value;

pub fn light_options(
    options: &Options,
    pair: &Pair,
    track: &ReplayTrack,
    frames: &[f32],
    gameclock: Option<&Value>,
) -> LightOptions {
    let light_options = LightOptions {
        time_scale: track.time_scale,
        fixed_random: Some(0.25),
        frame_times: (!frames.is_empty()).then(|| frames.to_vec()),
        ..LightOptions::default()
    };
    let (fixed_steps, time_helper) =
        lights_pcref_clocks(gameclock, &pair.run_dir, options.no_fixed_steps);
    let freezes: Vec<f32> = if options.no_freeze_rule {
        Vec::new()
    } else {
        pair.captures["shots"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s["songTime"].as_f64())
            .map(|t| t as f32)
            .collect()
    };
    let light_options = LightOptions {
        fixed_steps,
        time_helper,
        freezes,
        ..light_options
    };
    LightOptions {
        quality: bsr_game::lights::GraphicsQuality {
            post_process: !options.no_bloom,
            screen_displacement: !options.no_screen_displacement,
            smoke: !options.no_smoke,
        },
        chroma: options.chroma(),
        ..light_options
    }
}

pub fn preset_map(options: &Options, map: &LoadedMap) -> Option<LoadedMap> {
    if options.strobe_filter {
        let (m, st) = bsr_game::lights::strobe_filter::filtered(map, &environment_scene(map));
        println!("strobe filter: {st:?}");
        Some(m)
    } else if options.no_effects {
        let (m, source) = bsr_game::lights::no_effects::filtered(map, &environment_scene(map));
        println!(
            "no effects: {source:?} ({} basic events, {} event box groups)",
            m.beatmap.basic_events.len(),
            m.beatmap.light_color_event_box_groups.len()
                + m.beatmap.light_rotation_event_box_groups.len()
                + m.beatmap.light_translation_event_box_groups.len()
                + m.beatmap.fx_event_box_groups.len()
        );
        Some(m)
    } else {
        None
    }
}
