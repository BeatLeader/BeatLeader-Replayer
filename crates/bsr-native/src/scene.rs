use bsr_engine::objects::colors::ObjectColors;
use std::path::Path;

pub(crate) struct ReplayScene {
    pub(crate) game: bsr_game::Game,
    pub(crate) environment: String,
    pub(crate) map: bsr_format::LoadedMap,
    pub(crate) notes: Vec<bsr_format::bsor::NoteEvent>,
    pub(crate) game_version: String,
}

pub(crate) fn load_replay(
    replay_path: &Path,
    map_path: &Path,
    freeze: Option<(f32, u32)>,
) -> ReplayScene {
    let replay =
        bsr_format::bsor::decode(&std::fs::read(replay_path).expect("replay")).expect("bsor");
    let files = bsr_format::MapFiles::from_entries(
        bsr_format::zip::read_zip(&std::fs::read(map_path).expect("map zip")).expect("zip"),
    );
    let map = files
        .load(&replay.info.mode, &replay.info.difficulty)
        .expect("map")
        .expect("complete map");
    let options = bsr_game::Options {
        harness_freeze: freeze.map(|(time, frames)| bsr_game::HarnessFreeze {
            time,
            frames,
            rewound: false,
        }),
        ..bsr_game::Options::default()
    };
    let level = bsr_game::Level::new(&map, &replay, &options);
    let environment = map
        .difficulty
        .environment_name_idx
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| map.info.environment_names.get(i).cloned())
        .unwrap_or_else(|| map.info.environment_name.clone());
    println!(
        "replay {} ({} {} {}), {} notes, {} walls, {} arcs, environment {environment}",
        replay.info.song_name,
        replay.info.mode,
        replay.info.difficulty,
        replay.info.modifiers,
        level.notes.len(),
        level.obstacles.len(),
        level.arcs.len()
    );
    ReplayScene {
        game: bsr_game::Game::new(level),
        environment,
        map,
        notes: replay.notes,
        game_version: replay.info.game_version,
    }
}

pub(crate) fn object_colors(pack: &bsr_pack::Pack, map: &bsr_format::LoadedMap) -> ObjectColors {
    use bsr_game::lights::scheme::{beatmap_scheme, songcore_colors};
    // CustomJSONData ReadAsColor: an absent component is 0
    let game = |c: &bsr_format::info::SchemeColor| [c.r, c.g, c.b, c.a.unwrap_or(0.0)];
    let beatmap = beatmap_scheme(&map.info, &map.difficulty)
        .filter(|b| b.override_notes)
        .map(|b| [game(&b.saber_a), game(&b.saber_b), game(&b.obstacles)]);
    let sc = songcore_colors(&map.info, &map.difficulty);
    ObjectColors::from_environment(&pack.env_data["lighting"]["colorScheme"])
        .with_overrides(beatmap, [sc.color_left, sc.color_right, sc.obstacle])
}
