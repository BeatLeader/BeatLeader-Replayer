use bsr_game::editor::{MarkKind, Marks};
use bsr_game::replay::view::NoteHighlight;
use bsr_game::GameplayType;

fn code(kind: MarkKind) -> f32 {
    kind.code() as f32
}

fn level() -> bsr_game::Level {
    let beatmap = r#"{"version":"3.3.0",
        "colorNotes":[{"b":8,"x":1,"y":0,"c":0,"d":1},{"b":8,"x":2,"y":0,"c":1,"d":8},{"b":8.333333,"x":3,"y":2,"c":0,"d":1},
            {"b":12,"x":0,"y":1,"c":1,"d":0}],
        "bombNotes":[{"b":8,"x":0,"y":0}],
        "obstacles":[{"b":10,"x":0,"y":0,"d":2,"w":2,"h":5},{"b":10,"x":2,"y":0,"d":2,"w":1,"h":5}],
        "sliders":[{"b":8,"x":1,"y":0,"c":0,"d":1,"mu":1,"tb":12,"tx":0,"ty":1,"tc":0,"tmu":1,"m":0}],
        "burstSliders":[{"b":8.333333,"x":3,"y":2,"c":0,"d":1,"tb":9,"tx":3,"ty":0,"sc":4,"s":1}],
        "basicBeatmapEvents":[]}"#;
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

fn marked(list: &[bool]) -> Vec<usize> {
    (0..list.len()).filter(|&i| list[i]).collect()
}

#[test]
fn marks_find_objects_by_beat_and_place() {
    let level = level();
    let note_at = |beat: f32, x: i32, gameplay: GameplayType| {
        level
            .notes
            .iter()
            .position(|n| {
                (n.beat - beat).abs() < 1e-4 && n.line_index == x && n.gameplay == gameplay
            })
            .unwrap()
    };

    // the blue dot (not the red arrow beside it), the bomb, the wider wall
    let m = Marks::new(
        &level,
        &[
            code(MarkKind::Note),
            8.0,
            2.0,
            0.0,
            1.0,
            0.0, //
            code(MarkKind::Bomb),
            8.0,
            0.0,
            0.0,
            0.0,
            0.0, //
            code(MarkKind::Wall),
            10.0,
            0.0,
            0.0,
            2.0,
            0.0,
        ],
    );
    let mut want = vec![
        note_at(8.0, 2, GameplayType::Normal),
        note_at(8.0, 0, GameplayType::Bomb),
    ];
    want.sort();
    assert_eq!(marked(&m.note), want);
    assert_eq!(marked(&m.obstacle), vec![0]);
    assert!(m.arc.iter().all(|&a| !a));

    // a wrong color, place or width marks nothing
    let none = Marks::new(
        &level,
        &[
            code(MarkKind::Note),
            8.0,
            2.0,
            0.0,
            0.0,
            0.0, //
            code(MarkKind::Note),
            8.0,
            3.0,
            0.0,
            1.0,
            0.0, //
            code(MarkKind::Wall),
            10.0,
            0.0,
            0.0,
            1.0,
            0.0,
        ],
    );
    assert_eq!(none.count(), 0);

    // a chain: its head and every link, at a beat the editor holds as f64
    let chain = Marks::new(
        &level,
        &[
            code(MarkKind::Chain),
            8.333333f64 as f32,
            3.0,
            2.0,
            0.0,
            0.0,
        ],
    );
    let head = note_at(8.333333, 3, GameplayType::BurstSliderHead);
    let links = level
        .notes
        .iter()
        .filter(|n| n.gameplay == GameplayType::BurstSliderElement)
        .count();
    assert!(chain.note[head]);
    assert_eq!(chain.count(), 1 + links);
    assert!(links > 0);

    // an arc by its head and tail beat
    let arc = Marks::new(&level, &[code(MarkKind::Arc), 8.0, 1.0, 0.0, 0.0, 12.0]);
    assert_eq!(marked(&arc.arc), vec![0]);
    assert_eq!(arc.count(), 1);
    let other_tail = Marks::new(&level, &[code(MarkKind::Arc), 8.0, 1.0, 0.0, 0.0, 11.0]);
    assert_eq!(other_tail.count(), 0);
}

#[test]
fn marks_outline_ahead_of_replay_highlights() {
    let mut level = level();
    let index = level
        .notes
        .iter()
        .position(|n| n.gameplay == GameplayType::Bomb)
        .unwrap() as u32;
    assert_eq!(level.view.note_highlight(index), NoteHighlight::None);
    level.view.marks = Some(std::sync::Arc::new(Marks::new(
        &level,
        &[code(MarkKind::Bomb), 8.0, 0.0, 0.0, 0.0, 0.0],
    )));
    assert_eq!(level.view.note_highlight(index), NoteHighlight::Selected);
    assert!(level.view.has_highlights());
    let base = glam::Vec4::new(1.0, 0.0, 0.0, 1.0);
    assert_eq!(level.view.obstacle_highlight(0, base), None);
    // a clone of the view for new options keeps the marks
    let view = level.view.with_options(level.view.options);
    assert_eq!(view.note_highlight(index), NoteHighlight::Selected);
}
