//! The hit sounds' before-cut volume in a map preview: every cut note at a good cut's level

use bsr_format::bsor::{Frame, Pose, Quat, Replay, Vec3};
use bsr_format::package::MapFiles;
use bsr_format::zip::ZipEntry;
use bsr_format::LoadedMap;
use bsr_game::level::NoteResult;
use bsr_game::scoring::cut_sounds::{before_cut_envelopes, cut_sounds};
use bsr_game::{Level, Options};

fn entry(name: &str, data: &str) -> ZipEntry {
    ZipEntry {
        name: name.into(),
        data: data.as_bytes().to_vec(),
        crc_ok: true,
    }
}

fn map() -> LoadedMap {
    let info = r#"{"_version":"2.0.0","_songName":"pv","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,
        "_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg",
        "_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard",
        "_difficultyBeatmaps":[{"_difficulty":"Hard","_difficultyRank":5,"_beatmapFilename":"Hard.dat","_noteJumpMovementSpeed":10,
        "_noteJumpStartBeatOffset":0}]}]}"#;
    let beatmap = r#"{"_version":"2.0.0","_events":[],"_obstacles":[],
      "_notes":[{"_time":8,"_lineIndex":1,"_lineLayer":0,"_type":0,"_cutDirection":1},
                {"_time":10,"_lineIndex":2,"_lineLayer":0,"_type":1,"_cutDirection":1},
                {"_time":12,"_lineIndex":1,"_lineLayer":1,"_type":0,"_cutDirection":0},
                {"_time":14,"_lineIndex":2,"_lineLayer":1,"_type":1,"_cutDirection":3},
                {"_time":16,"_lineIndex":0,"_lineLayer":0,"_type":0,"_cutDirection":8},
                {"_time":16,"_lineIndex":3,"_lineLayer":0,"_type":1,"_cutDirection":8},
                {"_time":18.25,"_lineIndex":1,"_lineLayer":2,"_type":1,"_cutDirection":2}]}"#;
    let files = MapFiles::from_entries(vec![entry("Info.dat", info), entry("Hard.dat", beatmap)]);
    files
        .load("Standard", "Hard")
        .expect("map")
        .expect("complete")
}

fn preview(map: &LoadedMap, pass_through: bool) -> Level {
    let mut replay = bsr_game::replay::preview::replay(map, "Standard");
    let mut level = Level::new(
        map,
        &replay,
        &Options {
            preview: true,
            ..Options::default()
        },
    );
    replay.notes = bsr_game::replay::preview::cut_events(&level, pass_through);
    level.rematch(&replay);
    level
}

#[test]
fn preview_cuts_sound_at_a_good_cuts_level() {
    let m = map();
    let level = preview(&m, false);
    let sounds = cut_sounds(&level);
    assert!(sounds.len() >= 6, "{} sounds", sounds.len());
    let envs = before_cut_envelopes(&level, &sounds);
    for (c, env) in sounds.iter().zip(&envs) {
        let n = &level.notes[c.note as usize];
        assert_eq!(n.result, NoteResult::Good, "note at {} cut", c.time);
        assert!(!env.is_empty(), "the envelope of the sound at {}", c.time);
        for &(t, v) in env {
            let since = t - c.time;
            let expect = 1.0 - (since / 0.15).clamp(0.0, 1.0);
            assert!(
                v >= expect - 1e-6 && v <= 1.0,
                "sound at {}: volume {v} at {t}",
                c.time
            );
            assert!(
                since <= 1.0 / 90.0 + 1e-4,
                "reported past the delivery at {t}"
            );
        }
        assert!(
            env.iter()
                .filter(|&&(t, _)| t <= c.time)
                .all(|&(_, v)| v == 1.0),
            "full level up to the note time at {}",
            c.time
        );
    }
}

#[test]
fn preview_pass_through_and_replays_stay_silent() {
    let m = map();
    let level = preview(&m, true);
    let sounds = cut_sounds(&level);
    for env in before_cut_envelopes(&level, &sounds) {
        assert!(env.iter().all(|&(_, v)| v == 0.0));
    }
    let replay = bsr_game::replay::preview::replay(&m, "Standard");
    let level = Level::new(&m, &replay, &Options::default());
    let sounds = cut_sounds(&level);
    for env in before_cut_envelopes(&level, &sounds) {
        assert!(env.iter().all(|&(_, v)| v == 0.0));
    }
    let mut r = Replay::default();
    r.info = replay.info.clone();
    let pose = |x: f32, y: f32, z: f32| Pose {
        position: Vec3 { x, y, z },
        rotation: Quat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
    };
    r.frames = (1..=1500)
        .map(|k| {
            let t = k as f32 / 90.0;
            let s = (t * 12.0).sin() * 0.8;
            Frame {
                time: t,
                fps: 90,
                head: pose(0.0, 1.7, 0.0),
                left: pose(s, 1.0, 0.3),
                right: pose(-s, 1.0, 0.3),
            }
        })
        .collect();
    let level = Level::new(&m, &r, &Options::default());
    let sounds = cut_sounds(&level);
    let envs = before_cut_envelopes(&level, &sounds);
    assert!(
        envs.iter().flatten().any(|&(_, v)| v > 0.99),
        "a swinging saber's sound at full level"
    );
}
