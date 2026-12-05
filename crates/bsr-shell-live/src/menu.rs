//! The menu's stand-in map: the streamer's head and hands play on it as a replay's poses.

use bsr_shell_core::json::Json;

use crate::sections::ReplayInfo;

pub const MENU_DIFFICULTY_FILE: &str = "Menu.dat";
const DEFAULT_ENVIRONMENT: &str = "DefaultEnvironment";

pub struct MenuMap {
    /// Info.dat
    pub info: Vec<u8>,
    pub difficulty: Vec<u8>,
    pub replay_info: ReplayInfo,
    /// The replay info's struct.
    pub info_bytes: Vec<u8>,
}

fn object(pairs: Vec<(&str, Json)>) -> Json {
    Json::Obj(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

/// An Info.dat naming the environment with one empty Standard Expert+ difficulty, and its replay info.
pub fn menu_map(environment_name: &str, player_id: &str, player_name: &str) -> MenuMap {
    let environment = if environment_name.is_empty() {
        DEFAULT_ENVIRONMENT
    } else {
        environment_name
    };
    let difficulty_beatmap = object(vec![
        ("_difficulty", Json::str("ExpertPlus")),
        ("_difficultyRank", Json::Num(9.0)),
        ("_beatmapFilename", Json::str(MENU_DIFFICULTY_FILE)),
        ("_noteJumpMovementSpeed", Json::Num(16.0)),
        ("_noteJumpStartBeatOffset", Json::Num(0.0)),
    ]);
    let info = object(vec![
        ("_version", Json::str("2.0.0")),
        ("_songName", Json::str("Menu")),
        ("_songSubName", Json::str("")),
        ("_songAuthorName", Json::str("")),
        ("_levelAuthorName", Json::str("")),
        ("_beatsPerMinute", Json::Num(120.0)),
        ("_songTimeOffset", Json::Num(0.0)),
        ("_shuffle", Json::Num(0.0)),
        ("_shufflePeriod", Json::Num(0.5)),
        ("_previewStartTime", Json::Num(0.0)),
        ("_previewDuration", Json::Num(0.0)),
        ("_songFilename", Json::str("")),
        ("_coverImageFilename", Json::str("")),
        ("_environmentName", Json::str(environment)),
        (
            "_allDirectionsEnvironmentName",
            Json::str("GlassDesertEnvironment"),
        ),
        (
            "_difficultyBeatmapSets",
            Json::Arr(vec![object(vec![
                ("_beatmapCharacteristicName", Json::str("Standard")),
                ("_difficultyBeatmaps", Json::Arr(vec![difficulty_beatmap])),
            ])]),
        ),
    ]);
    let difficulty = object(vec![
        ("_version", Json::str("2.6.0")),
        ("_notes", Json::Arr(Vec::new())),
        ("_obstacles", Json::Arr(Vec::new())),
        ("_events", Json::Arr(Vec::new())),
        ("_waypoints", Json::Arr(Vec::new())),
    ]);
    let replay_info = ReplayInfo {
        version: "live-menu".into(),
        game_version: "1.40.0".into(),
        timestamp: "0".into(),
        player_id: player_id.into(),
        player_name: player_name.into(),
        platform: "steam".into(),
        hash: "menu".into(),
        song_name: "Menu".into(),
        difficulty: "ExpertPlus".into(),
        mode: "Standard".into(),
        environment: environment_name.into(),
        height: 1.7,
        ..ReplayInfo::default()
    };
    MenuMap {
        info: info.stringify().into_bytes(),
        difficulty: difficulty.stringify().into_bytes(),
        info_bytes: replay_info.encode(),
        replay_info,
    }
}
