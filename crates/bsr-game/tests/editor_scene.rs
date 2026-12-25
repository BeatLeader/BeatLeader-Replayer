use bsr_game::editor::{grid, scene_objects, MarkKind, TrackLayout, ARC_SAMPLES};
use bsr_game::{FrameState, Game};

fn level() -> bsr_game::Level {
    level_of(
        r#"{"version":"3.3.0",
        "colorNotes":[{"b":8,"x":1,"y":0,"c":0,"d":1},{"b":8,"x":2,"y":2,"c":1,"d":8}],
        "bombNotes":[{"b":9,"x":0,"y":1}],
        "obstacles":[{"b":7.5,"x":3,"y":0,"d":2,"w":1,"h":5}],
        "basicBeatmapEvents":[]}"#,
    )
}

fn level_of(beatmap: &str) -> bsr_game::Level {
    let info = r#"{"_version":"2.0.0","_songName":"t","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,
        "_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg",
        "_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard",
        "_difficultyBeatmaps":[{"_difficulty":"Expert","_difficultyRank":7,"_beatmapFilename":"Expert.dat","_noteJumpMovementSpeed":16,
        "_noteJumpStartBeatOffset":0}]}]}"#;
    let entry = |name: &str, data: &str| bsr_format::zip::ZipEntry {
        name: name.into(),
        data: data.as_bytes().to_vec(),
        crc_ok: true,
    };
    let files = bsr_format::package::MapFiles::from_entries(vec![
        entry("Info.dat", info),
        entry("Expert.dat", beatmap),
    ]);
    let map = files.load("Standard", "Expert").unwrap().unwrap();
    let replay = bsr_game::replay::preview::replay(&map, "Standard");
    bsr_game::Level::new(
        &map,
        &replay,
        &bsr_game::Options {
            preview: true,
            ..Default::default()
        },
    )
}

#[test]
fn grid_stands_where_the_beats_notes_arrive() {
    let level = level();
    let g = grid(&level, 4.0);
    assert!((g.beat - 8.0).abs() < 1e-4, "beat {}", g.beat);
    assert!((g.seconds_per_beat - 0.5).abs() < 1e-4);
    assert_eq!(g.njs, 16.0);
    let cell = |x: usize, y: usize| g.cells[x + 4 * y];
    assert!((cell(0, 0).x + 0.9).abs() < 1e-4 && (cell(3, 0).x - 0.9).abs() < 1e-4);
    assert!((cell(0, 1).y - cell(0, 0).y - 0.55).abs() < 1e-4);
    assert!((cell(0, 2).y - cell(0, 0).y - 1.05).abs() < 1e-4);
    assert!(g.cells.iter().all(|c| (c.z - cell(0, 0).z).abs() < 1e-5));

    // the drawn notes of beat 8 reach those cells at their beat
    let mut game = Game::new(level.clone());
    let mut frame = FrameState::default();
    let t = 4.0 - 1.0 / 90.0;
    game.frame(t as f64, &mut frame);
    let objects = scene_objects(&level, &frame);
    let g = grid(&level, t);
    let red = objects
        .iter()
        .find(|o| o.kind == MarkKind::Note && o.beat == 8.0 && o.x == 1 && o.y == 0 && o.a == 0.0)
        .expect("the red note");
    let at = red.world.w_axis.truncate();
    let want = g.cells[1];
    assert!(
        (at.x - want.x).abs() < 0.02 && (at.y - want.y).abs() < 0.05,
        "{at} vs {want}"
    );
    // a frame before its beat it is one frame's travel ahead of the cut plane
    assert!(at.z > want.z && at.z - want.z < 0.5, "{at} vs {want}");
    assert!(objects
        .iter()
        .any(|o| o.kind == MarkKind::Note && o.x == 2 && o.y == 2 && o.a == 1.0));
    assert!(objects
        .iter()
        .any(|o| o.kind == MarkKind::Bomb && o.beat == 9.0));
    let wall = objects
        .iter()
        .find(|o| o.kind == MarkKind::Wall)
        .expect("the wall");
    assert_eq!((wall.x, wall.a), (3, 1.0));
    assert!(wall.half.y > 1.0 && wall.half.z > 0.0);
}

#[test]
fn track_layout_lays_objects_by_beat() {
    let level = level_of(
        r#"{"version":"3.3.0",
        "colorNotes":[{"b":8,"x":1,"y":0,"c":0,"d":1},{"b":10,"x":2,"y":2,"c":0,"d":0},
            {"b":5,"x":0,"y":0,"c":1,"d":1},{"b":3,"x":0,"y":0,"c":1,"d":1},{"b":20,"x":3,"y":0,"c":1,"d":1}],
        "bombNotes":[{"b":9,"x":0,"y":1}],
        "obstacles":[{"b":7.5,"x":3,"y":0,"d":2,"w":1,"h":5}],
        "sliders":[{"b":8,"c":0,"x":1,"y":0,"d":1,"mu":1,"tb":10,"tx":2,"ty":2,"tc":0,"tmu":1,"m":0}],
        "basicBeatmapEvents":[]}"#,
    );
    let layout = TrackLayout {
        beat_length: 2.0,
        ahead: 8.0,
        behind: 2.0,
    };
    let mut game = Game::new(level.clone());
    game.set_editor_track(Some(layout));
    let mut frame = FrameState::default();
    // the cursor at beat 6
    game.frame(3.0, &mut frame);
    let objects = scene_objects(&level, &frame);
    let g = grid(&level, 3.0);
    let note = |beat: f32| {
        objects
            .iter()
            .find(|o| o.kind == MarkKind::Note && o.beat == beat)
            .map(|o| o.world.w_axis.truncate())
    };
    // each note on its cell, (beat - 6) x 2 m beyond the cut plane; none past the window
    for (beat, cell) in [(8.0, 1), (10.0, 10), (5.0, 0)] {
        let at = note(beat).unwrap_or_else(|| panic!("the note at {beat}"));
        let want = g.cells[cell];
        assert!(
            (at.x - want.x).abs() < 1e-3 && (at.y - want.y).abs() < 0.02,
            "{beat}: {at} vs {want}"
        );
        assert!(
            (at.z - want.z - (beat - 6.0) * 2.0).abs() < 1e-3,
            "{beat}: {at} vs {want}"
        );
    }
    assert!(note(3.0).is_none() && note(20.0).is_none());
    // the cut direction, not the jump's turn: down = no turn, up = half a turn
    let turn = |beat: f32| {
        let o = objects
            .iter()
            .find(|o| o.kind == MarkKind::Note && o.beat == beat)
            .unwrap();
        o.world.transform_vector3(glam::Vec3::Y)
    };
    assert!(turn(8.0).y > 0.99 && turn(10.0).y < -0.99);
    let bomb = objects.iter().find(|o| o.kind == MarkKind::Bomb).unwrap();
    assert!((bomb.world.w_axis.z - g.cells[0].z - 6.0).abs() < 1e-3);
    // the wall: 2 beats long from beat 7.5
    let wall = objects.iter().find(|o| o.kind == MarkKind::Wall).unwrap();
    assert!((wall.half.z * 2.0 - 4.0).abs() < 1e-3, "{}", wall.half.z);
    assert!((wall.world.w_axis.z - g.cells[0].z - 3.0).abs() < 0.3);
    // the arc from its head note to its tail note
    let arc = objects.iter().find(|o| o.kind == MarkKind::Arc).unwrap();
    assert_eq!(arc.points.len(), ARC_SAMPLES + 1);
    let (head, tail) = (arc.points[0], *arc.points.last().unwrap());
    let (n8, n10) = (note(8.0).unwrap(), note(10.0).unwrap());
    assert!((head - n8).length() < 0.3, "{head} vs {n8}");
    assert!((tail - n10).length() < 0.3, "{tail} vs {n10}");
    assert!(arc.points.windows(2).all(|w| w[1].z >= w[0].z - 1e-4));

    // back to the game's jumps
    game.set_editor_track(None);
    game.frame(3.0, &mut frame);
    let objects = scene_objects(&level, &frame);
    let far = objects
        .iter()
        .find(|o| o.kind == MarkKind::Note && o.beat == 8.0)
        .unwrap();
    assert!(far.world.w_axis.z > g.cells[1].z + 10.0);
}

#[test]
fn a_view_aside_leaves_the_played_one_where_it_is() {
    let level = level_of(
        r#"{"version":"3.3.0",
        "colorNotes":[{"b":4,"x":1,"y":0,"c":0,"d":1},{"b":6,"x":2,"y":2,"c":0,"d":0},
            {"b":8,"x":0,"y":0,"c":1,"d":1},{"b":20,"x":3,"y":0,"c":1,"d":1}],
        "bombNotes":[{"b":9,"x":0,"y":1}],
        "obstacles":[{"b":7.5,"x":3,"y":0,"d":2,"w":1,"h":5}],
        "sliders":[{"b":4,"c":0,"x":1,"y":0,"d":1,"mu":1,"tb":6,"tx":2,"ty":2,"tc":0,"tmu":1,"m":0}],
        "basicBeatmapEvents":[]}"#,
    );
    let track = TrackLayout {
        beat_length: 2.0,
        ahead: 8.0,
        behind: 0.02,
    };
    let (mut alone, mut played) = (Game::new(level.clone()), Game::new(level.clone()));
    let (mut a, mut b, mut aside, mut want) = Default::default();
    let shown = |f: &FrameState| format!("{:?} {:?} {:?}", f.notes, f.obstacles, f.arcs);
    let mut seen = 0;
    for k in 0..300 {
        let time = k as f64 / 60.0;
        let other = [9.5 - time, time * 0.5, time + 1.0][k % 3];
        for layout in [None, Some(track)] {
            played.frame_aside(other, layout, &mut aside);
            let mut fresh = Game::new(level.clone());
            fresh.set_editor_track(layout);
            fresh.frame(other, &mut want);
            assert_eq!(shown(&aside), shown(&want), "aside at {other}, {layout:?}");
            assert_eq!(played.editor_track(), None);
        }
        alone.frame(time, &mut a);
        played.frame(time, &mut b);
        assert_eq!(shown(&a), shown(&b), "at {time}");
        seen += b.notes.len();
    }
    assert!(seen > 0);
}
