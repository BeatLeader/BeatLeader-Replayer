use bsr_game::editor::TrackLayout;
use bsr_game::song_view::{layout, Rotations, SongLayout};
use bsr_game::{FrameState, Game, GameplayType, Level};
use glam::{Quat, Vec3};

fn level_of(characteristic: &str, beatmap: &str) -> Level {
    let info = format!(
        r#"{{"_version":"2.0.0","_songName":"t","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,
        "_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg",
        "_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{{"_beatmapCharacteristicName":"{characteristic}",
        "_difficultyBeatmaps":[{{"_difficulty":"Expert","_difficultyRank":7,"_beatmapFilename":"Expert.dat","_noteJumpMovementSpeed":16,
        "_noteJumpStartBeatOffset":0}}]}}]}}"#
    );
    let entry = |name: &str, data: &str| bsr_format::zip::ZipEntry {
        name: name.into(),
        data: data.as_bytes().to_vec(),
        crc_ok: true,
    };
    let files = bsr_format::package::MapFiles::from_entries(vec![
        entry("Info.dat", &info),
        entry("Expert.dat", beatmap),
    ]);
    let map = files.load(characteristic, "Expert").unwrap().unwrap();
    let replay = bsr_game::replay::preview::replay(&map, characteristic);
    Level::new(
        &map,
        &replay,
        &bsr_game::Options {
            preview: true,
            ..Default::default()
        },
    )
}

/// Notes on every quarter beat 4..16 in lane 1, the tempo doubling at beat 8.
fn notes_json() -> String {
    (16..64)
        .map(|q| format!(r#"{{"b":{},"x":1,"y":0,"c":0,"d":8}}"#, q as f32 / 4.0))
        .collect::<Vec<_>>()
        .join(",")
}

fn tempo_level() -> Level {
    level_of(
        "Standard",
        &format!(
            r#"{{"version":"3.3.0","bpmEvents":[{{"b":0,"m":120}},{{"b":8,"m":240}}],"colorNotes":[{}],"basicBeatmapEvents":[]}}"#,
            notes_json()
        ),
    )
}

/// Each drawn note inside the window against the layout at its own time.
fn check(level: &Level, game: &mut Game, time: f32, track: Option<&TrackLayout>) -> usize {
    let mut frame = FrameState::default();
    game.frame(time as f64, &mut frame);
    let rotations = Rotations::new(level);
    let view: SongLayout = layout(level, &rotations, time, track, 0.0, 0.0);
    let (t0, t1) = view.window().expect("a window");
    assert!(t0 < time && time < t1, "{t0} {time} {t1}");
    let mut checked = 0;
    for s in &frame.notes {
        let n = &level.notes[s.note as usize];
        if n.gameplay != GameplayType::Normal || n.time < t0 || n.time > t1 {
            continue;
        }
        // the beat-b line: the note's beat through the map's tempo
        let line_time = level.timeline.beat_to_time(n.beat);
        assert!((line_time - n.time).abs() < 1e-4);
        let yaw = view.yaw_at(line_time).unwrap();
        assert_eq!(yaw, n.rotation as f32, "beat {} at {time}", n.beat);
        let lane = Quat::from_rotation_y(-yaw.to_radians()) * s.position;
        let z = view.z_at(line_time).unwrap();
        assert!(
            (lane.z - z).abs() < 2e-3,
            "beat {} at {time}: note z {} vs line z {z}",
            n.beat,
            lane.z
        );
        let on_line = view.position(lane.x, lane.y, line_time).unwrap();
        assert!((on_line - s.position).length() < 2e-3);
        checked += 1;
    }
    checked
}

#[test]
fn notes_lie_on_their_beat_lines_in_the_jump() {
    let level = tempo_level();
    let mut game = Game::new(level.clone());
    let mut total = 0;
    // before, across and after the tempo change (beat 8 = 4 s), a frame at a time
    for k in 0..90 {
        let time = 3.0 + k as f32 / 45.0;
        total += check(&level, &mut game, time, None);
    }
    assert!(total > 500, "{total}");
    // the window: 2 m behind the cut plane to the half jump distance (16 NJS, 1 s half jump at 120 BPM)
    let view = layout(&level, &Rotations::new(&level), 3.0, None, 0.0, 0.0);
    let (t0, t1) = view.window().unwrap();
    assert!((t0 - (3.0 - 2.0 / 16.0)).abs() < 1e-5 && (t1 - 4.0).abs() < 1e-5);
    assert!((view.z_at(t1).unwrap() - view.z_at(3.0).unwrap() - 16.0).abs() < 1e-3);
}

#[test]
fn notes_lie_on_their_beat_lines_in_the_track() {
    let level = tempo_level();
    let track = TrackLayout {
        beat_length: 2.0,
        ahead: 6.0,
        behind: 2.0,
    };
    let mut game = Game::new(level.clone());
    game.set_editor_track(Some(track));
    let mut total = 0;
    for k in 0..40 {
        let time = 2.5 + k as f32 / 20.0;
        total += check(&level, &mut game, time, Some(&track));
    }
    assert!(total > 500, "{total}");
    // beats 2 m apart on both sides of the tempo change: a knot at its start
    let view = layout(&level, &Rotations::new(&level), 3.5, Some(&track), 0.0, 0.0);
    assert!(view.knots.iter().any(|k| (k.time - 4.0).abs() < 1e-5));
    let tl = &level.timeline;
    let z = |b: f32| view.z_at(tl.beat_to_time(b)).unwrap();
    for b in [6.0, 7.0, 7.5, 8.0, 9.0, 10.0, 12.0] {
        assert!((z(b + 0.5) - z(b) - 1.0).abs() < 1e-3, "beat {b}");
    }
}

#[test]
fn rotated_lines_follow_their_notes() {
    let level = level_of(
        "360Degree",
        &format!(
            r#"{{"version":"3.3.0","colorNotes":[{}],
            "rotationEvents":[{{"b":8,"e":1,"r":15}},{{"b":9,"e":0,"r":-45}},{{"b":10.5,"e":1,"r":30}}],
            "basicBeatmapEvents":[]}}"#,
            notes_json()
        ),
    );
    let rotations = Rotations::new(&level);
    let rotation_of = |beat: f32| {
        level
            .notes
            .iter()
            .find(|n| n.beat == beat)
            .map(|n| n.rotation)
            .unwrap()
    };
    // the objects' own rotations, changing right after the last object of the one before
    for n in &level.notes {
        assert_eq!(rotations.at(n.time), n.rotation, "beat {}", n.beat);
    }
    assert_ne!(rotation_of(7.75), rotation_of(8.25));
    let mut game = Game::new(level.clone());
    let mut total = 0;
    let mut turned = 0;
    for k in 0..60 {
        let time = 3.0 + k as f32 / 30.0;
        let view = layout(&level, &rotations, time, None, 0.0, 0.0);
        turned += usize::from(view.knots.len() > 2);
        total += check(&level, &mut game, time, None);
    }
    assert!(total > 300 && turned > 10, "{total} {turned}");
    // a line drawn by the layout at a rotated time: the note's lane point turned by its rotation
    let view = layout(&level, &rotations, 4.4, None, 0.0, 0.0);
    let t = level.timeline.beat_to_time(9.5);
    let p = view.position(-0.3, 0.0, t).unwrap();
    let yaw = rotation_of(9.5) as f32;
    let want =
        Quat::from_rotation_y(yaw.to_radians()) * Vec3::new(-0.3, 0.0, view.z_at(t).unwrap());
    assert!((p - want).length() < 1e-5);
}
