//! Mapping Extensions through the level setup on synthetic v2 / v3 maps: the gate

use bsr_format::bsor::{Frame, NoteEvent, NoteEventType, Pose, Quat, Replay, Vec3};
use bsr_format::package::MapFiles;
use bsr_format::zip::ZipEntry;
use bsr_format::LoadedMap;
use bsr_game::{Level, Options};

fn entry(name: &str, data: &str) -> ZipEntry {
    ZipEntry {
        name: name.into(),
        data: data.as_bytes().to_vec(),
        crc_ok: true,
    }
}

fn map(requirements: &str, beatmap: &str) -> LoadedMap {
    let info = format!(
        r#"{{"_version":"2.0.0","_songName":"me","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,
        "_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg",
        "_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{{"_beatmapCharacteristicName":"Standard",
        "_difficultyBeatmaps":[{{"_difficulty":"Hard","_difficultyRank":5,"_beatmapFilename":"Hard.dat","_noteJumpMovementSpeed":10,
        "_noteJumpStartBeatOffset":0,"_customData":{{"_requirements":[{requirements}]}}}}]}}]}}"#
    );
    let files = MapFiles::from_entries(vec![entry("Info.dat", &info), entry("Hard.dat", beatmap)]);
    files
        .load("Standard", "Hard")
        .expect("map")
        .expect("complete")
}

fn pose(x: f32, y: f32, z: f32) -> Pose {
    Pose {
        position: Vec3 { x, y, z },
        rotation: Quat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
    }
}

/// A still player over 12 s; `notes` = (BeatLeader id, spawn time) missed events.
fn replay(left_handed: bool, notes: &[(i32, f32)]) -> Replay {
    let mut r = Replay::default();
    r.info.game_version = "1.40.8_7379".into();
    r.info.left_handed = left_handed;
    r.info.speed = 0.0;
    r.frames = (1..=1200)
        .map(|i| Frame {
            time: i as f32 * 0.01,
            fps: 100,
            head: pose(0.0, 1.7, 0.0),
            left: pose(-0.3, 1.0, 0.3),
            right: pose(0.3, 1.0, 0.3),
        })
        .collect();
    r.notes = notes
        .iter()
        .map(|&(id, t)| NoteEvent {
            note_id: id,
            event_time: t,
            spawn_time: t,
            event_type: NoteEventType::Miss,
            cut: None,
        })
        .collect();
    r
}

const ME: &str = r#""Mapping Extensions""#;

const V2: &str = r#"{"_version":"2.0.0","_events":[],
  "_notes":[{"_time":4,"_lineIndex":1000,"_lineLayer":1000,"_type":0,"_cutDirection":1},
            {"_time":5,"_lineIndex":3250,"_lineLayer":2000,"_type":1,"_cutDirection":1045},
            {"_time":6,"_lineIndex":4000,"_lineLayer":3000,"_type":1,"_cutDirection":2090}],
  "_obstacles":[{"_time":4,"_duration":0.125,"_type":108514,"_lineIndex":7000,"_width":1500},
                {"_time":5,"_duration":0.125,"_type":2000,"_lineIndex":-1500,"_width":3000},
                {"_time":6,"_duration":1,"_type":0,"_lineIndex":1,"_width":1}]}"#;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn precision_notes_and_walls() {
    let m = map(ME, V2);
    let level = Level::new(&m, &replay(false, &[]), &Options::default());
    assert!(level.mods.me.installed && level.mods.me.active);
    let n = &level.notes;
    assert_eq!(
        (n[0].line_index, n[0].line_layer, n[0].cut_direction),
        (1000, 1000, 1)
    );
    let x = |i: usize| n[i].spawn.jump_end_offset.x;
    assert!(
        close(x(0), -0.9) && close(x(1), 0.45) && close(x(2), 0.9),
        "{} {} {}",
        x(0),
        x(1),
        x(2)
    );
    assert!(close(n[0].spawn.jump_end_offset.y, 0.25));
    let joy = |i: usize| n[i].spawn.jump_offset_y;
    assert!(close(n[0].spawn.gravity_base, 0.9 + joy(0) - 0.25));
    assert!(close(n[1].spawn.gravity_base, 1.4 + joy(1) - 0.25));
    assert!(close(n[2].spawn.gravity_base, 1.9 + joy(2) - 0.25));
    assert_eq!(n[1].cut_direction, 1045);
    let z = |i: usize| {
        n[i].spawn
            .end_rotation
            .to_euler(glam::EulerRot::YXZ)
            .2
            .to_degrees()
    };
    assert!(
        close(z(1), -45.0) && close(z(2), -90.0),
        "{} {}",
        z(1),
        z(2)
    );
    assert!(bsr_game::level::mapping_extensions::is_dot(
        level.mods.me,
        n[2].cut_direction
    ));

    let o = &level.obstacles;
    assert_eq!((o[0].line_layer, o[0].height), (4754, 1520));
    assert!(
        close(o[0].obstacle_height, 0.312),
        "{}",
        o[0].obstacle_height
    );
    assert!(
        close(o[0].move_offset.y, 2.5024 - 0.15 + o[0].jump_offset_y),
        "{}",
        o[0].move_offset.y
    );
    assert!(
        close(o[0].obstacle_width, 0.3) && close(o[0].move_offset.x, 2.7 - 0.15),
        "{} {}",
        o[0].obstacle_width,
        o[0].move_offset.x
    );
    assert!(close(o[1].obstacle_height, 3.0), "{}", o[1].obstacle_height);
    assert!(
        close(o[1].obstacle_width, 1.2) && close(o[1].move_offset.x, -0.9),
        "{}",
        o[1].move_offset.x
    );
    // a base wall keeps the base game's numbers... except its height: > 2 layers
    assert_eq!((o[2].line_layer, o[2].height), (0, 5));
    assert!(close(o[2].obstacle_height, 3.0));
}

#[test]
fn mirror_and_replay_ids() {
    let m = map(ME, V2);
    // BeatLeader ids of the mirrored notes carry the mod's raw values
    let ids = [
        (4000 * 1000 + 100_000 + 10 + 1 + 30000, 2.0),
        (1750 * 1000 + 200_000 + 1315 + 30000, 2.5),
        (-1000 * 1000 + 300_000 + 2270 + 30000, 3.0),
    ];
    let level = Level::new(&m, &replay(true, &ids), &Options::default());
    assert!(level.mirrored);
    let n = &level.notes;
    assert_eq!(
        (n[0].line_index, n[1].line_index, n[2].line_index),
        (4000, 1750, -1000)
    );
    assert_eq!((n[1].cut_direction, n[2].cut_direction), (1315, 2270));
    assert_eq!(level.unmatched_notes, 0);
    assert_eq!(level.unmatched_events, 0);
    assert!(close(n[0].spawn.jump_end_offset.x, 0.9) && close(n[1].spawn.jump_end_offset.x, -0.45));
    assert_eq!(level.obstacles[0].line_index, -3500);
    assert!(
        close(level.obstacles[0].move_offset.x, -2.7 + 0.15),
        "{}",
        level.obstacles[0].move_offset.x
    );
}

#[test]
fn gate() {
    // the same file without the requirement: the base game's conversions
    let level = Level::new(&map("", V2), &replay(false, &[]), &Options::default());
    assert!(!level.mods.me.installed);
    assert_eq!(
        (level.notes[0].line_layer, level.notes[1].cut_direction),
        (0, 8)
    );
    assert_eq!(
        (level.obstacles[0].line_layer, level.obstacles[0].height),
        (0, 5)
    );
    // a sub-capability alone: the converters run, the geometry stays the base game's
    let level = Level::new(
        &map(r#""Mapping Extensions-Precision Placement""#, V2),
        &replay(false, &[]),
        &Options::default(),
    );
    assert!(level.mods.me.installed && !level.mods.me.active);
    assert_eq!(
        (level.notes[0].line_layer, level.notes[1].cut_direction),
        (1000, 1045)
    );
    assert!(close(
        level.notes[0].spawn.jump_end_offset.x,
        (-1.5 + 1000.0) * 0.6
    ));
}

#[test]
fn normal_map_identical() {
    let v2 = r#"{"_version":"2.0.0","_events":[],
      "_notes":[{"_time":4,"_lineIndex":0,"_lineLayer":0,"_type":0,"_cutDirection":1},{"_time":4,"_lineIndex":0,"_lineLayer":2,"_type":0,"_cutDirection":1},
                {"_time":5,"_lineIndex":3,"_lineLayer":1,"_type":1,"_cutDirection":6},{"_time":6,"_lineIndex":2,"_lineLayer":0,"_type":3,"_cutDirection":0}],
      "_obstacles":[{"_time":4,"_duration":1,"_type":0,"_lineIndex":0,"_width":1},{"_time":6,"_duration":1,"_type":1,"_lineIndex":1,"_width":2}]}"#;
    for left in [false, true] {
        let a = Level::new(&map("", v2), &replay(left, &[]), &Options::default());
        let b = Level::new(&map(ME, v2), &replay(left, &[]), &Options::default());
        for (x, y) in a.notes.iter().zip(&b.notes) {
            assert_eq!(
                format!(
                    "{:?}",
                    (x.line_index, x.line_layer, x.cut_direction, x.spawn)
                ),
                format!(
                    "{:?}",
                    (y.line_index, y.line_layer, y.cut_direction, y.spawn)
                )
            );
        }
        for (x, y) in a.obstacles.iter().zip(&b.obstacles) {
            assert_eq!(
                (x.line_index, x.move_offset, x.obstacle_width),
                (y.line_index, y.move_offset, y.obstacle_width)
            );
        }
    }
}

#[test]
fn v3_values() {
    let v3 = r#"{"version":"3.2.0","colorNotes":[{"b":4,"x":2500,"y":1500,"c":0,"d":1180}],"bombNotes":[{"b":5,"x":-2,"y":4}],
      "obstacles":[{"b":4,"d":1,"x":1500,"y":2000,"w":2500,"h":1500},{"b":6,"d":1,"x":-1,"y":5,"w":1,"h":4},{"b":7,"d":1,"x":0,"y":0,"w":1,"h":1}],
      "sliders":[],"burstSliders":[],"basicBeatmapEvents":[]}"#;
    let level = Level::new(&map(ME, v3), &replay(false, &[]), &Options::default());
    let n = &level.notes;
    assert!(close(n[0].spawn.jump_end_offset.x, 0.0));
    assert_eq!(n[0].line_layer, 1500);
    assert_eq!((n[1].line_index, n[1].line_layer), (-2, 4));
    assert!(close(n[1].spawn.jump_end_offset.x, -2.1));
    let o = &level.obstacles;
    assert!(
        close(o[0].move_offset.y, 0.7 + o[0].jump_offset_y)
            && close(o[0].obstacle_width, 0.9)
            && close(o[0].obstacle_height, 0.3)
    );
    assert_eq!(o[1].line_layer, 5);
    assert!(close(o[1].obstacle_height, 2.4));
    // h 1: the base height (mod bug not ported)
    assert!(close(o[2].obstacle_height, 0.6), "{}", o[2].obstacle_height);
}
