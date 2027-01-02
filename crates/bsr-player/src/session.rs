use crate::camera::three_euler_xyz;
use bsr_format::bsor::{self, Frame, Replay};
use bsr_format::package::{LoadedMap, MapFiles};
use bsr_format::zip::ZipEntry;
use bsr_game::lights::strobe_filter::EffectsFilter;
use bsr_game::{FrameState, Game, LevelSetup, LightFrame, LightShow, Options, ViewOptions};
use glam::Quat;
use serde_json::json;

pub(crate) struct Session {
    pub(crate) map: LoadedMap,
    pub(crate) audio_link: bool,
    pub(crate) game: Game,
    pub(crate) frame: FrameState,
    pub(crate) lights: Option<(LightShow, LightFrame)>,
    pub(crate) lights_complete: bool,
    pub(crate) lights_frames: usize,
    pub(crate) light_job: Option<(bsr_game::lights::ExtendJob, usize)>,
    pub(crate) scoring: bsr_game::scoring::Scoring,
    pub(crate) score: bsr_game::scoring::ScoreState,
    pub(crate) fps: Vec<(f32, u16)>,
    pub(crate) spawn_rotation: f32,
    pub(crate) song_length: f32,
    pub(crate) replay: Replay,
    pub(crate) provider_colors: Option<[[f32; 4]; 11]>,
    pub(crate) eye_tracking: Option<Option<bsr_format::bsor::EyeTracking>>,
    pub(crate) object_colors: bsr_engine::objects::colors::ObjectColors,
    pub(crate) hit_scores: Option<bsr_game::scoring::hit_scores::HitScores>,
    pub(crate) light_map: Option<LoadedMap>,
    pub(crate) light_preset: EffectsFilter,
    pub(crate) cinema_env: Option<bsr_game::lights::cinema::CinemaEnv>,
    /// The song view's lane rotations, made at its first frame.
    pub(crate) song_view: Option<bsr_game::song_view::Rotations>,
    pub(crate) cut_report: Option<bsr_game::inspect::CutReport>,
}

pub(crate) struct Setup {
    pub(crate) complete: bool,
    pub(crate) replay_end: Option<f32>,
    pub(crate) stage: Option<SetupStage>,
}

pub(crate) enum SetupStage {
    Map {
        replay: Replay,
        fps: Vec<(f32, u16)>,
        options: Options,
    },
    Level {
        map: LoadedMap,
        replay: Replay,
        fps: Vec<(f32, u16)>,
        level: LevelSetup,
    },
    Preview {
        options: Options,
    },
    Objects(Session),
    Debris(Session),
    Lights(Session),
}

pub(crate) fn view_data(session: &mut Session, view: &ViewOptions, refresh: bool) {
    let (has_tricks, has_highlights) = {
        let v = &session.game.level().view;
        (v.tricks.is_some(), v.highlights.is_some())
    };
    if view.tricks && (refresh || !has_tricks) {
        session.game.set_tricks(
            bsr_game::replay::view::TrickPoses::new(&session.replay).map(std::sync::Arc::new),
        );
    }
    if (view.highlight_errors || view.highlight_perfect) && (refresh || !has_highlights) {
        let h = bsr_game::replay::view::Highlights::new(
            session.game.level(),
            &session.scoring.notes,
            &session.replay.walls,
        );
        session.game.set_highlights(Some(std::sync::Arc::new(h)));
    }
}

pub(crate) fn set_game(session: &mut Session, level: bsr_game::Level, view: &ViewOptions) {
    let track = session.game.editor_track();
    session.game = Game::new(level);
    session.game.set_editor_track(track);
    view_data(session, view, true);
    session.game.set_view(*view);
    if let Some(colors) = session.provider_colors {
        session.game.set_provider_colors(colors);
    }
}

pub(crate) fn eye_tracking(session: &mut Session) -> Option<&bsr_format::bsor::EyeTracking> {
    if session.eye_tracking.is_none() {
        session.eye_tracking = Some(
            session
                .replay
                .custom_data("EyeTracking")
                .and_then(bsor::decode_eye_tracking),
        );
    }
    session.eye_tracking.as_ref().and_then(|e| e.as_ref())
}

pub(crate) fn session_json(session: &Session, replay_end: Option<f32>, streaming: bool) -> String {
    let level = session.game.level();
    let map = &session.map;
    let env = environment_scene(
        &map.info,
        &map.characteristic,
        map.difficulty.environment_name_idx,
    );
    let label = map
        .difficulty
        .custom_data
        .as_ref()
        .and_then(|r| serde_json::from_str::<serde_json::Value>(r.get()).ok())
        .and_then(|c| {
            let l = c
                .get("_difficultyLabel")
                .or_else(|| c.get("difficultyLabel"))?;
            l.as_str().map(str::to_owned)
        });
    json!({
        "environment": env, "songName": map.info.song_name, "songSubName": map.info.song_sub_name,
        "songAuthor": map.info.song_author_name, "mapper": map.info.level_author_name, "difficultyLabel": label,
        "characteristic": map.characteristic, "difficulty": map.difficulty.difficulty,
        "songDuration": map.info.song_duration, "replayEnd": replay_end, "notes": level.notes.len(),
        "mirrored": level.mirrored, "unmatchedEvents": level.unmatched_events, "timeScale": level.replay.time_scale,
        "streaming": streaming,
        "bpm": map.info.beats_per_minute, "njs": map.difficulty.note_jump_movement_speed, "njsOffset": map.difficulty.note_jump_start_beat_offset,
    })
    .to_string()
}

pub(crate) fn add_step(steps: &mut Vec<(&'static str, f64)>, name: &'static str, ms: f64) {
    match steps.iter_mut().find(|(k, _)| *k == name) {
        Some(s) => s.1 += ms,
        None => steps.push((name, ms)),
    }
}

pub(crate) fn object_colors(
    lighting: &serde_json::Value,
    map: &LoadedMap,
) -> bsr_engine::objects::colors::ObjectColors {
    use bsr_game::lights::scheme::{beatmap_scheme, songcore_colors};
    // CustomJSONData ReadAsColor: an absent component is 0
    let game = |c: &bsr_format::info::SchemeColor| [c.r, c.g, c.b, c.a.unwrap_or(0.0)];
    let beatmap = beatmap_scheme(&map.info, &map.difficulty)
        .filter(|b| b.override_notes)
        .map(|b| [game(&b.saber_a), game(&b.saber_b), game(&b.obstacles)]);
    let sc = songcore_colors(&map.info, &map.difficulty);
    bsr_engine::objects::colors::ObjectColors::from_environment(&lighting["colorScheme"])
        .with_overrides(beatmap, [sc.color_left, sc.color_right, sc.obstacle])
}

pub(crate) fn take_frame_stats(
    frames: &[Frame],
    sums: &mut (f64, f64, u32),
    mut fps: Vec<(f32, u16)>,
) -> Vec<(f32, u16)> {
    fps.reserve(frames.len());
    for f in frames {
        fps.push((f.time, f.fps.clamp(0, u16::MAX as i32) as u16));
        let r = f.head.rotation;
        let e = three_euler_xyz(Quat::from_xyzw(r.x, r.y, r.z, r.w).normalize());
        if e.is_finite() {
            sums.0 += e.x as f64;
            sums.1 += e.z as f64;
            sums.2 += 1;
        }
    }
    fps
}

pub(crate) fn apply_effects_filter(session: &mut Session, preset: EffectsFilter) -> bool {
    if preset == session.light_preset {
        return false;
    }
    let env = environment_scene(
        &session.map.info,
        &session.map.characteristic,
        session.map.difficulty.environment_name_idx,
    );
    session.light_map = bsr_game::lights::strobe_filter::light_map(&session.map, &env, preset);
    session.light_preset = preset;
    true
}

/// BeatmapLevel.GetEnvironmentName.
pub(crate) fn environment_scene(
    info: &bsr_format::Info,
    characteristic: &str,
    environment_name_idx: Option<i32>,
) -> String {
    if let Some(idx) = environment_name_idx {
        if let Some(name) = info.environment_names.get(idx.max(0) as usize) {
            return name.clone();
        }
    }
    let ch = characteristic.to_ascii_lowercase();
    if ch.contains("360degree") || ch.contains("90degree") {
        return if info.all_directions_environment_name.is_empty() {
            "GlassDesertEnvironment".into()
        } else {
            info.all_directions_environment_name.clone()
        };
    }
    info.environment_name.clone()
}

pub(crate) fn played_environment(map: &MapFiles, mode: &str, difficulty: &str) -> Option<String> {
    let info = map.info()?.ok()?;
    Some(match info.find_difficulty(mode, difficulty) {
        Some((set, diff)) => {
            environment_scene(&info, &set.characteristic, diff.environment_name_idx)
        }
        None => info.environment_name.clone(),
    })
}

pub fn map_environment(info: &[u8], mode: &str, difficulty: &str) -> Option<String> {
    let mut map = MapFiles::new();
    map.insert(ZipEntry {
        name: "Info.dat".into(),
        data: info.to_vec(),
        crc_ok: true,
    });
    played_environment(&map, mode, difficulty)
}
