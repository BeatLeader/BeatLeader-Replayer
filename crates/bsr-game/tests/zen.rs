//! The map preview's Zen Mode as the web player sets it up

use std::io::Read;
use std::path::{Path, PathBuf};

use bsr_format::bsor::Replay;
use bsr_format::package::MapFiles;
use bsr_format::zip::{read_zip, ZipEntry};
use bsr_format::LoadedMap;
use bsr_game::lights::{LightFrame, LightOptions, LightShow};
use bsr_game::replay::preview::{ZenMode, ZenWalls};
use bsr_game::{FrameState, Game, Level, Options};

fn entry(name: &str, data: &str) -> ZipEntry {
    ZipEntry {
        name: name.into(),
        data: data.as_bytes().to_vec(),
        crc_ok: true,
    }
}

fn load(beatmap: &str, requirements: &str) -> LoadedMap {
    let info = format!(
        r#"{{"_version":"2.0.0","_songName":"zen","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,
        "_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg",
        "_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{{"_beatmapCharacteristicName":"Standard",
        "_difficultyBeatmaps":[{{"_difficulty":"Expert","_difficultyRank":7,"_beatmapFilename":"Expert.dat","_noteJumpMovementSpeed":16,
        "_noteJumpStartBeatOffset":0,"_customData":{{{requirements}}}}}]}}]}}"#
    );
    let files =
        MapFiles::from_entries(vec![entry("Info.dat", &info), entry("Expert.dat", beatmap)]);
    files
        .load("Standard", "Expert")
        .expect("map")
        .expect("complete")
}

fn map() -> LoadedMap {
    let beatmap = r#"{"version":"3.2.0",
        "colorNotes":[{"b":8,"x":1,"y":0,"c":0,"d":1},{"b":10,"x":2,"y":0,"c":1,"d":1},{"b":12,"x":1,"y":1,"c":0,"d":0},{"b":14,"x":2,"y":1,"c":1,"d":3},{"b":20,"x":1,"y":0,"c":0,"d":1}],
        "bombNotes":[{"b":9,"x":0,"y":0},{"b":11,"x":3,"y":0}],
        "obstacles":[{"b":16,"x":0,"y":0,"d":2,"w":1,"h":5},{"b":24,"x":3,"y":0,"d":1,"w":1,"h":5},{"b":17,"x":-1,"y":0,"d":1,"w":1,"h":5},{"b":18,"x":4,"y":0,"d":1,"w":1,"h":5},{"b":19,"x":-1,"y":0,"d":1,"w":2,"h":5}],
        "sliders":[{"b":12,"c":0,"x":1,"y":1,"d":0,"mu":1,"tb":14,"tx":1,"ty":2,"tc":0,"tmu":1,"m":0}],
        "burstSliders":[{"b":20,"x":1,"y":0,"c":0,"d":1,"tb":20.5,"tx":1,"ty":2,"sc":4,"s":1}],
        "basicBeatmapEvents":[{"b":4,"et":1,"i":1,"f":1},{"b":6,"et":4,"i":5,"f":1},{"b":18,"et":1,"i":0,"f":1}],
        "customData":{"fakeColorNotes":[{"b":13,"x":0,"y":2,"c":1,"d":8}],"fakeObstacles":[{"b":26,"x":0,"y":0,"d":1,"w":1,"h":5}]}}"#;
    load(beatmap, "")
}

fn classes(level: &Level) -> Vec<(f32, bool)> {
    let mut v: Vec<(f32, bool)> = (0..level.obstacles.len())
        .map(|i| (level.obstacles[i].beat, level.wall_is_decorative(i)))
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

#[test]
fn decorative_walls() {
    let (cut, _) = preview(&map(), "Standard", None);
    assert_eq!(
        classes(&cut),
        vec![
            (16.0, false),
            (17.0, true),
            (18.0, true),
            (19.0, false),
            (24.0, false),
            (26.0, true)
        ]
    );
    let w = 0.6;
    assert!(
        bsr_game::level::decorative_wall(false, None, -1.5, w)
            && bsr_game::level::decorative_wall(false, None, 1.5, w)
    );
    assert!(
        !bsr_game::level::decorative_wall(false, None, -1.499, w)
            && !bsr_game::level::decorative_wall(false, None, 1.499, w)
    );
    assert!(bsr_game::level::decorative_wall(false, None, 1.5, -w));
    // Noodle (the map requires it): `coordinates` [-4, 0] (lane -2) and [3, 0] (lane 5) outside
    let noodle = r#"{"version":"3.2.0","colorNotes":[],"bombNotes":[],"sliders":[],"burstSliders":[],"basicBeatmapEvents":[],
        "obstacles":[{"b":4,"x":0,"y":0,"d":1,"w":1,"h":5,"customData":{"coordinates":[-4,0]}},
                     {"b":5,"x":0,"y":0,"d":1,"w":1,"h":5,"customData":{"coordinates":[3,0]}},
                     {"b":6,"x":0,"y":0,"d":1,"w":1,"h":5,"customData":{"coordinates":[-1,0]}},
                     {"b":7,"x":1,"y":0,"d":1,"w":1,"h":5,"customData":{"uninteractable":true}},
                     {"b":8,"x":0,"y":0,"d":1,"w":1,"h":5,"customData":{"coordinates":[-6,0],"size":[6,5,1]}},
                     {"b":9,"x":4,"y":0,"d":1,"w":1,"h":5,"customData":{"scale":[4,1,1]}},
                     {"b":10,"x":4,"y":0,"d":1,"w":1,"h":5}]}"#;
    let (n, _) = preview(
        &load(noodle, r#""_requirements":["Noodle Extensions"]"#),
        "Standard",
        None,
    );
    assert!(n.mods.noodle);
    assert_eq!(
        classes(&n),
        vec![
            (4.0, true),
            (5.0, true),
            (6.0, false),
            (7.0, true),
            (8.0, false),
            (9.0, false),
            (10.0, true)
        ]
    );
    // the same customData without Noodle: its coordinates / uninteractable / scale are not read
    let (plain, _) = preview(&load(noodle, ""), "Standard", None);
    assert!(!plain.mods.noodle);
    assert_eq!(
        classes(&plain),
        vec![
            (4.0, false),
            (5.0, false),
            (6.0, false),
            (7.0, false),
            (8.0, false),
            (9.0, true),
            (10.0, true)
        ]
    );
    // Mapping Extensions (v2): precision lanes 5000 (lane 4) outside, 1500 (lane 0.5) in, -2000
    let me = r#"{"_version":"2.2.0","_notes":[],"_events":[],
        "_obstacles":[{"_time":4,"_lineIndex":5000,"_type":0,"_duration":1,"_width":1},
                      {"_time":5,"_lineIndex":1500,"_type":0,"_duration":1,"_width":1},
                      {"_time":6,"_lineIndex":-2000,"_type":0,"_duration":1,"_width":1},
                      {"_time":7,"_lineIndex":-2000,"_type":0,"_duration":1,"_width":3000}]}"#;
    let (m, _) = preview(
        &load(me, r#""_requirements":["Mapping Extensions"]"#),
        "Standard",
        None,
    );
    assert_eq!(
        classes(&m),
        vec![(4.0, true), (5.0, false), (6.0, true), (7.0, false)]
    );
}

fn preview(map: &LoadedMap, mode: &str, zen: Option<ZenMode>) -> (Level, Replay) {
    let mut replay = bsr_game::replay::preview::replay(map, mode);
    let mut level = Level::new(
        map,
        &replay,
        &Options {
            preview: true,
            zen,
            ..Options::default()
        },
    );
    replay.notes = bsr_game::replay::preview::cut_events(&level, false);
    level.rematch(&replay);
    (level, replay)
}

#[test]
fn uninteractable_walls_stay_non_interactable_when_animated() {
    let beatmap = r#"{"version":"3.3.0","colorNotes":[],"bombNotes":[],"basicBeatmapEvents":[],
        "obstacles":[
            {"b":4,"x":0,"y":0,"d":1,"w":1,"h":5,"customData":{"uninteractable":true}},
            {"b":5,"x":0,"y":0,"d":1,"w":1,"h":5,"customData":{"uninteractable":true,"track":"animated"}},
            {"b":6,"x":0,"y":0,"d":1,"w":1,"h":5,"customData":{"uninteractable":true,"track":"path"}},
            {"b":7,"x":5,"y":0,"d":1,"w":1,"h":5}],
        "customData":{"customEvents":[
            {"b":0,"t":"AnimateTrack","d":{"track":"animated","duration":1,"interactable":[[0,0],[1,1]]}},
            {"b":0,"t":"AssignPathAnimation","d":{"track":"path","interactable":[[0,0],[1,1]]}}]}}"#;
    let map = load(beatmap, r#""_requirements":["Noodle Extensions"]"#);
    let (all, _) = preview(&map, "Standard", None);
    assert_eq!(all.obstacles.len(), 4);
    assert!((0..3).all(|i| all.wall_is_non_interactable(i) && all.wall_is_decorative(i)));
    assert!(!all.wall_is_non_interactable(3));
    assert!(all.wall_is_decorative(3));
    let (strict, _) = preview(
        &map,
        "Standard",
        Some(ZenMode {
            walls: ZenWalls::NonInteractable,
        }),
    );
    assert_eq!(
        strict.obstacles.iter().map(|o| o.beat).collect::<Vec<_>>(),
        [4.0, 5.0, 6.0]
    );
}

#[test]
fn zen_transform_drops_the_objects() {
    let m = map();
    let (cut, cut_replay) = preview(&m, "Standard", None);
    assert!(
        cut.notes.len() >= 7 && cut.arcs.len() == 1 && cut.chains.len() == 1,
        "notes {} arcs {} chains {}",
        cut.notes.len(),
        cut.arcs.len(),
        cut.chains.len()
    );
    assert!(cut.obstacles.len() >= 2, "walls {}", cut.obstacles.len());
    assert!(!cut_replay.notes.is_empty());
    for walls in [
        ZenWalls::None,
        ZenWalls::Decorative,
        ZenWalls::NonInteractable,
        ZenWalls::All,
    ] {
        let zen = ZenMode { walls };
        let (level, replay) = preview(&m, "Standard", Some(zen));
        assert!(
            level.notes.is_empty() && level.arcs.is_empty() && level.chains.is_empty(),
            "{zen:?}: notes {} arcs {} chains {}",
            level.notes.len(),
            level.arcs.len(),
            level.chains.len()
        );
        assert!(replay.notes.is_empty(), "{zen:?}: no cut events");
        assert_eq!(replay.frames.len(), cut_replay.frames.len());
        assert!(replay
            .frames
            .iter()
            .zip(&cut_replay.frames)
            .all(|(a, b)| a.time == b.time && a.head.position.y == b.head.position.y));
        assert_eq!(level.replay.times, cut.replay.times);
        let same = |a: &bsr_game::ObstacleDef, b: &bsr_game::ObstacleDef| {
            a.time == b.time
                && a.duration == b.duration
                && a.fake == b.fake
                && a.move_offset == b.move_offset
                && a.obstacle_width == b.obstacle_width
        };
        match walls {
            // ForceZenModeObstacleBeatmapData keeps every wall (fakes included)
            ZenWalls::All => {
                assert_eq!(level.obstacles.len(), cut.obstacles.len());
                assert!(level
                    .obstacles
                    .iter()
                    .zip(&cut.obstacles)
                    .all(|(a, b)| same(a, b)));
            }
            ZenWalls::Decorative => {
                let decor: Vec<&bsr_game::ObstacleDef> = (0..cut.obstacles.len())
                    .filter(|&i| cut.wall_is_decorative(i))
                    .map(|i| &cut.obstacles[i])
                    .collect();
                assert_eq!(decor.len(), 3);
                assert_eq!(level.obstacles.len(), decor.len());
                assert!(level.obstacles.iter().zip(decor).all(|(a, b)| same(a, b)));
                assert!((0..level.obstacles.len()).all(|i| level.wall_is_decorative(i)));
            }
            ZenWalls::NonInteractable => {
                let expected: Vec<_> = (0..cut.obstacles.len())
                    .filter(|&i| cut.wall_is_non_interactable(i))
                    .map(|i| &cut.obstacles[i])
                    .collect();
                assert_eq!(level.obstacles.len(), expected.len());
                assert!(level
                    .obstacles
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| same(a, b)));
                assert!((0..level.obstacles.len()).all(|i| level.wall_is_non_interactable(i)));
            }
            ZenWalls::None => assert!(
                level.obstacles.is_empty(),
                "walls {}",
                level.obstacles.len()
            ),
        }
        assert!(format!("{:?}", level.options).contains("zen"));
    }
    assert!(!format!("{:?}", cut.options).contains("zen"));
}

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

#[derive(serde::Deserialize, Clone)]
struct CatalogEntry {
    glb: String,
    hash: String,
    difficulty: String,
    characteristic: String,
    category: String,
}

fn packs_dir() -> PathBuf {
    match std::env::var("BSR_ENVS") {
        Ok(p) => PathBuf::from(p),
        Err(_) => Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/envs"),
    }
}

fn pack_bytes(env: &str) -> Option<Vec<u8>> {
    let dir = packs_dir();
    if let Ok(b) = std::fs::read(dir.join(format!("{env}.bsenv"))) {
        return Some(b);
    }
    let gz = std::fs::read(dir.join(format!("{env}.bsenv.gz"))).ok()?;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(&gz[..])
        .read_to_end(&mut out)
        .ok()?;
    Some(out)
}

/// The light show of a preview level as the player runs it, with Heck's track-driven environment.
fn frames(
    map: &LoadedMap,
    pack: &bsr_pack::Pack<'_>,
    level: Level,
    times: &[f64],
) -> (Vec<LightFrame>, usize) {
    let mut show = LightShow::new(
        map,
        pack,
        &level.replay.times,
        &LightOptions {
            time_scale: level.replay.time_scale,
            ..LightOptions::default()
        },
    );
    show.set_level(&level);
    let units = show.rig().units.len();
    let mut game = Game::new(level);
    let mut fs = FrameState::default();
    let out = times
        .iter()
        .map(|&t| {
            let mut lf = LightFrame::default();
            game.frame(t, &mut fs);
            show.frame(t, &mut lf);
            if let Some(heck) = game.level().heck.as_deref() {
                show.frame_tracks(heck, game.track_frame(), &mut lf);
            }
            lf
        })
        .collect();
    (out, units)
}

/// The LightFrame fields two frames differ in.
fn differing(a: &LightFrame, b: &LightFrame) -> Vec<String> {
    let mut out = Vec::new();
    let mut f = |name: &str, same: bool, detail: String| {
        if !same {
            out.push(format!("{name} {detail}"));
        }
    };
    let first = |n: usize, eq: &dyn Fn(usize) -> bool| {
        (0..n)
            .find(|&i| !eq(i))
            .map_or(String::new(), |i| format!("[{i}]"))
    };
    f("boost", a.boost == b.boost, String::new());
    f(
        "id_colors",
        a.id_colors == b.id_colors,
        first(a.id_colors.len().min(b.id_colors.len()), &|i| {
            a.id_colors[i] == b.id_colors[i]
        }),
    );
    f(
        "unit_raw",
        a.unit_raw == b.unit_raw,
        first(a.unit_raw.len().min(b.unit_raw.len()), &|i| {
            a.unit_raw[i] == b.unit_raw[i]
        }),
    );
    f("entry_raw", a.entry_raw == b.entry_raw, String::new());
    f(
        "units",
        a.units == b.units,
        first(a.units.len().min(b.units.len()), &|i| {
            a.units[i] == b.units[i]
        }),
    );
    f(
        "transforms",
        a.transforms == b.transforms,
        first(a.transforms.len().min(b.transforms.len()), &|i| {
            a.transforms[i] == b.transforms[i]
        }),
    );
    f(
        "active",
        a.active == b.active,
        first(a.active.len().min(b.active.len()), &|i| {
            a.active[i] == b.active[i]
        }),
    );
    f("fx", a.fx == b.fx, String::new());
    f(
        "geometry",
        a.geometry == b.geometry,
        first(a.geometry.len().min(b.geometry.len()), &|i| {
            a.geometry[i] == b.geometry[i]
        }),
    );
    f(
        "material_colors",
        a.material_colors == b.material_colors,
        String::new(),
    );
    f("fog", a.fog == b.fog, String::new());
    f(
        "tube_multipliers",
        a.tube_multipliers == b.tube_multipliers,
        String::new(),
    );
    f(
        "spawn_rotation",
        a.spawn_rotation == b.spawn_rotation,
        String::new(),
    );
    f(
        "background_tint",
        a.background_tint == b.background_tint,
        String::new(),
    );
    out
}

#[test]
#[ignore]
fn catalog_light_show_unchanged() {
    let Ok(bytes) = std::fs::read(CATALOG) else {
        return;
    };
    let cat: Vec<CatalogEntry> = serde_json::from_slice(&bytes).expect("catalog.json");
    let mut seen = std::collections::HashSet::new();
    let (mut equal, mut object_driven, mut differ) = (0, Vec::new(), Vec::new());
    let mut decor_maps = Vec::new();
    let only = std::env::var("BSR_ZEN_ONLY")
        .unwrap_or_default()
        .to_uppercase();
    for e in &cat {
        if !e.hash.to_uppercase().starts_with(&only)
            || !seen.insert((
                e.hash.clone(),
                e.characteristic.clone(),
                e.difficulty.clone(),
            ))
        {
            continue;
        }
        let Ok(zip) = std::fs::read(Path::new(MAPS).join(format!("{}.zip", e.hash))) else {
            continue;
        };
        let Some(pb) = pack_bytes(&e.glb) else {
            continue;
        };
        let pack = bsr_pack::Pack::read(&pb).expect("pack");
        let files = MapFiles::from_entries(read_zip(&zip).expect("zip"));
        let Ok(Some(map)) = files.load(&e.characteristic, &e.difficulty) else {
            continue;
        };
        let (cut, _) = preview(&map, &e.characteristic, None);
        let (zen, _) = preview(&map, &e.characteristic, Some(ZenMode::default()));
        let (walls, _) = preview(
            &map,
            &e.characteristic,
            Some(ZenMode {
                walls: ZenWalls::All,
            }),
        );
        let (decor, _) = preview(
            &map,
            &e.characteristic,
            Some(ZenMode {
                walls: ZenWalls::Decorative,
            }),
        );
        let n_decor = (0..cut.obstacles.len())
            .filter(|&i| cut.wall_is_decorative(i))
            .count();
        assert_eq!(
            decor.obstacles.len(),
            n_decor,
            "{} {}: decorative walls",
            e.hash,
            e.difficulty
        );
        if n_decor > 0 {
            decor_maps.push(format!(
                "{} {} {}: {n_decor} of {} walls decorative (fake {})",
                &e.hash[..8],
                e.difficulty,
                e.glb,
                cut.obstacles.len(),
                cut.obstacles.iter().filter(|o| o.fake).count()
            ));
        }
        assert!(
            zen.notes.is_empty()
                && zen.arcs.is_empty()
                && zen.chains.is_empty()
                && zen.obstacles.is_empty(),
            "{} {}",
            e.hash,
            e.difficulty
        );
        assert_eq!(
            walls.obstacles.len(),
            cut.obstacles.len(),
            "{} {}: forced walls",
            e.hash,
            e.difficulty
        );
        let end = *cut.replay.times.last().unwrap_or(&0.0) as f64;
        let times: Vec<f64> = (0..48).map(|k| end * k as f64 / 47.0).collect();
        let rotation = cut.rotation_mode;
        let (a, ua) = frames(&map, &pack, cut, &times);
        let (b, ub) = frames(&map, &pack, zen, &times);
        // equal, or equal as printed (a NaN the show holds is the same NaN in both)
        let first = a
            .iter()
            .zip(&b)
            .position(|(x, y)| x != y && format!("{x:?}") != format!("{y:?}"));
        let tag = format!(
            "{} {} {} {} ({})",
            &e.hash[..8],
            e.characteristic,
            e.difficulty,
            e.glb,
            e.category
        );
        match first {
            None => equal += 1,
            Some(k) if ua != ub || rotation => object_driven.push(format!(
                "{tag}: from {:.1} s (units {ua} / {ub}, rotation {rotation})",
                times[k]
            )),
            Some(k) => differ.push(format!(
                "{tag}: differs at {:.1} s in {:?}",
                times[k],
                differing(&a[k], &b[k])
            )),
        }
    }
    println!("{equal} maps: the Zen light show = Auto-cut's at 48 times");
    for s in &object_driven {
        println!("object-driven parts (as the game: no objects to follow): {s}");
    }
    for s in &differ {
        println!("DIFFERS: {s}");
    }
    for s in &decor_maps {
        println!("decorative walls: {s}");
    }
    assert!(
        differ.is_empty(),
        "{} maps differ beyond the object-driven parts",
        differ.len()
    );
}
