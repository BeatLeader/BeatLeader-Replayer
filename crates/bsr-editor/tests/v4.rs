use bsr_editor::model::*;
use bsr_editor::{Format, Project, TempoMap};
use bsr_format::beatmap::RotationEvent;
use bsr_format::timing::BpmTimeline;
use bsr_format::Beatmap;
use bsr_game::level::RotationTable;

mod common;

fn wav(seconds: f64) -> Vec<u8> {
    let samples = (seconds * 44100.0) as u32;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + samples * 2).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&44100u32.to_le_bytes());
    b.extend_from_slice(&88200u32.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(samples * 2).to_le_bytes());
    b.resize(b.len() + samples as usize * 2, 0);
    b
}

fn note(b: f64) -> Note {
    Note {
        b,
        x: 1,
        y: 0,
        c: 0,
        d: 1,
        a: 0,
        fake: false,
        custom_data: None,
    }
}

fn file<'a>(files: &'a [(String, Vec<u8>)], name: &str) -> &'a [u8] {
    &files
        .iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no {name}"))
        .1
}

/// The saved v4 map as the game reads it.
fn read_v4(files: &[(String, Vec<u8>)]) -> (bsr_format::Info, Beatmap) {
    let info = bsr_format::Info::parse(file(files, "Info.dat")).unwrap();
    assert_eq!(info.format, bsr_format::info::InfoFormat::V4);
    let d = &info.difficulty_sets[0].difficulties[0];
    let map = Beatmap::parse(
        file(files, &d.beatmap_filename),
        Some(file(files, d.lightshow_filename.as_deref().unwrap())),
        Some(file(files, info.audio_data_filename.as_deref().unwrap())),
    )
    .unwrap();
    (info, map)
}

fn table(rotations: &[(f64, f64)]) -> RotationTable {
    RotationTable::from_events(
        rotations
            .iter()
            .map(|&(beat, rotation)| RotationEvent {
                beat: beat as f32,
                rotation: rotation as f32,
            })
            .collect(),
    )
}

#[test]
fn rotations_round_trip_through_v4() {
    let mut p = Project::new_map("song.wav", wav(30.0), 120.0);
    let events = [
        (0.0, 45.0),
        (4.0, 15.0),
        (4.0, -30.0),
        (8.5, 60.0),
        (12.0, -15.0),
    ];
    let beats = [0.0, 4.0, 4.25, 8.5, 9.0, 12.0, 16.0];
    let doc = &mut p.slots[0].doc;
    for &(b, r) in &events {
        let id = doc.next_id();
        doc.rotations.push(id, Rotation { b, e: 0, r });
    }
    for &b in &beats {
        let id = doc.next_id();
        doc.notes.push(id, note(b));
    }
    let id = doc.next_id();
    doc.arcs.push(
        id,
        Arc {
            c: 1,
            b: 8.5,
            x: 0,
            y: 0,
            d: 1,
            mu: 1.0,
            tb: 12.0,
            tx: 1,
            ty: 1,
            tc: 0,
            tmu: 1.0,
            m: 0,
            fake: false,
            custom_data: None,
        },
    );
    let expected = table(&events);
    p.format = Format::V4;
    let (files, warnings) = p.export();
    assert!(warnings.is_empty(), "{warnings:?}");
    let (_, map) = read_v4(&files);
    for n in &map.notes {
        assert_eq!(
            n.rotation.unwrap_or(0),
            expected.at(n.beat),
            "note at {}",
            n.beat
        );
    }
    assert_eq!(map.arcs[0].rotation.unwrap_or(0), expected.at(8.5));
    assert_eq!(map.arcs[0].tail_rotation.unwrap_or(0), expected.at(12.0));

    // loaded back: rotation events that give every object the same rotation, in v4 and in v3
    let mut again = Project::from_files(files.clone()).unwrap();
    let back: Vec<(f64, f64)> = again.slots[0]
        .doc
        .rotations
        .iter()
        .map(|r| (r.b, r.r))
        .collect();
    let back = table(&back);
    for &b in &beats {
        assert_eq!(back.at(b as f32), expected.at(b as f32), "beat {b}");
    }
    let (files2, _) = again.export();
    assert!(files == files2, "a second v4 save differs");
    again.format = Format::Legacy;
    let v3 = Beatmap::parse(&again.export().0[1].1, None, None).unwrap();
    let from_v3 = RotationTable::new(&v3);
    for &b in &beats {
        assert_eq!(from_v3.at(b as f32), expected.at(b as f32), "v3 beat {b}");
    }
}

#[test]
fn v2_rotation_steps_become_object_rotations() {
    let info = r#"{"_version":"2.0.0","_songName":"x","_beatsPerMinute":120,"_songFilename":"song.wav",
        "_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment",
        "_allDirectionsEnvironmentName":"GlassDesertEnvironment",
        "_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"360Degree","_difficultyBeatmaps":[
        {"_difficulty":"Expert","_difficultyRank":7,"_beatmapFilename":"Expert360Degree.dat",
        "_noteJumpMovementSpeed":16,"_noteJumpStartBeatOffset":0}]}]}"#;
    let diff = r#"{"_version":"2.0.0","_notes":[
        {"_time":1,"_lineIndex":1,"_lineLayer":0,"_type":0,"_cutDirection":1},
        {"_time":3,"_lineIndex":1,"_lineLayer":0,"_type":0,"_cutDirection":1},
        {"_time":5,"_lineIndex":1,"_lineLayer":0,"_type":0,"_cutDirection":1}],
        "_obstacles":[],"_events":[
        {"_time":2,"_type":14,"_value":4},{"_time":4,"_type":15,"_value":0},
        {"_time":2,"_type":1,"_value":3}]}"#;
    let mut p = Project::from_files(vec![
        ("Info.dat".into(), info.as_bytes().to_vec()),
        ("Expert360Degree.dat".into(), diff.as_bytes().to_vec()),
        ("song.wav".into(), wav(10.0)),
    ])
    .unwrap();
    assert_eq!(p.format, Format::Legacy);
    p.format = Format::V4;
    let (files, _) = p.export();
    let (info, map) = read_v4(&files);
    // a missing `r` reads as 0
    let r: Vec<i32> = map.notes.iter().map(|n| n.rotation.unwrap_or(0)).collect();
    assert_eq!(r, [0, 15, -45]);
    assert!(map
        .basic_events
        .iter()
        .all(|e| e.event_type != 14 && e.event_type != 15));
    assert_eq!(map.basic_events.len(), 1);
    assert_eq!(info.environment_names, ["GlassDesertEnvironment"]);
}

#[test]
fn v4_color_easing_and_njs_events_round_trip() {
    let mut p = Project::new_map("song.wav", wav(30.0), 120.0);
    let doc = &mut p.slots[0].doc;
    let event = |b: f64, i: i32, e: Option<i32>| ColorEvent {
        b,
        i,
        c: 1,
        s: 0.5,
        f: 0,
        sb: 0.0,
        sf: 0,
        e,
    };
    let id = doc.next_id();
    doc.light_colors.push(
        id,
        Group {
            b: 2.0,
            g: 3,
            e: vec![ColorBox {
                f: Filter {
                    f: 1,
                    p: 1,
                    ..Filter::default()
                },
                w: 1.0,
                d: 1,
                r: 0.5,
                t: 1,
                b: 0,
                i: 0,
                e: vec![
                    event(0.0, 0, None),
                    event(1.0, 1, Some(3)),
                    event(2.0, 2, None),
                ],
            }],
            custom_data: None,
        },
    );
    doc.meta.njs_events = vec![NjsEvent {
        b: 4.0,
        p: 0,
        e: 1,
        d: 2.5,
    }];
    p.format = Format::V4;
    let (files, _) = p.export();
    let (_, map) = read_v4(&files);
    let events = &map.light_color_event_box_groups[0].boxes[0].events;
    let eases: Vec<(bool, i32)> = events.iter().map(|e| (e.use_previous, e.ease)).collect();
    assert_eq!(eases, [(false, -1), (false, 3), (true, -1)]);
    assert_eq!(map.njs_events.len(), 1);
    assert_eq!(
        (map.njs_events[0].beat, map.njs_events[0].delta),
        (4.0, 2.5)
    );

    let mut again = Project::from_files(files).unwrap();
    let doc = &again.slots[0].doc;
    let back: Vec<Option<i32>> = doc
        .light_colors
        .iter()
        .flat_map(|g| &g.e)
        .flat_map(|b| &b.e)
        .map(|e| e.e)
        .collect();
    assert_eq!(back, [None, Some(3), None]);
    assert_eq!(doc.meta.njs_events.len(), 1);
    again.format = Format::Legacy;
    let (_, warnings) = again.export();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
}

#[test]
fn v4_tempo_is_in_song_samples() {
    let mut p = Project::new_map("song.wav", wav(30.0), 120.0);
    let doc = &mut p.slots[0].doc;
    for (b, m) in [(8.0, 60.0), (12.0, 180.0)] {
        let id = doc.next_id();
        doc.bpms.push(id, Bpm { b, m });
    }
    let tempo = p.tempo();
    p.format = Format::V4;
    let (files, _) = p.export();
    let (info, map) = read_v4(&files);
    let audio = map.audio_data.as_ref().unwrap();
    assert_eq!(
        (audio.song_frequency, audio.song_sample_count),
        (44100, 30 * 44100)
    );
    assert_eq!(audio.regions.len(), 3);
    assert_eq!(info.song_duration, 30.0);
    let timeline = BpmTimeline::new(&map, info.beats_per_minute);
    for i in 0..80 {
        let b = i as f64 * 0.5;
        let (ours, game) = (tempo.time(b), timeline.beat_to_time(b as f32) as f64);
        assert!((ours - game).abs() < 1e-4, "beat {b}: {ours} vs {game}");
    }
    let mut again = Project::from_files(files.clone()).unwrap();
    assert_eq!(
        again.tempo(),
        TempoMap::new(120.0, again.slots[0].doc.bpms.iter())
    );
    let (files2, _) = again.export();
    assert!(files == files2, "a second v4 save differs");
}

#[test]
fn same_lights_in_another_lane_order_share_a_lightshow() {
    let mut p = Project::new_map("song.wav", wav(30.0), 120.0);
    let event = |et: i32| BasicEvent {
        b: 8.0,
        et,
        i: 1,
        f: 1.0,
        custom_data: None,
    };
    for et in [3, 2] {
        let doc = &mut p.slots[0].doc;
        let id = doc.next_id();
        doc.events.push(id, event(et));
    }
    p.add_difficulty("Standard", "Hard", false).unwrap();
    for et in [2, 3] {
        let doc = &mut p.slots[1].doc;
        let id = doc.next_id();
        doc.events.push(id, event(et));
    }
    p.format = Format::V4;
    let (files, _) = p.export();
    let lightshows: Vec<&str> = files
        .iter()
        .map(|(n, _)| n.as_str())
        .filter(|n| n.ends_with(".lightshow.dat"))
        .collect();
    assert_eq!(lightshows.len(), 1, "{lightshows:?}");
}

mod songcore {
    use super::common::{close, shown};
    use super::{file, wav};
    use bsr_editor::songcore::{EnvironmentColors, EnvironmentDefaults};
    use bsr_editor::{Format, Project};
    use bsr_format::Info;
    use bsr_game::lights::scheme::{beatmap_scheme, Color};
    use serde_json::value::RawValue;
    use std::collections::HashMap;

    const RED: Color = [0.85, 0.08, 0.08, 1.0];
    const BLUE: Color = [0.19, 0.67, 1.0, 1.0];

    fn env(boost: bool, boost_colors: [Color; 2]) -> EnvironmentDefaults {
        EnvironmentDefaults {
            boost,
            colors: Some(EnvironmentColors {
                saber_a: [0.78, 0.08, 0.08, 1.0],
                saber_b: [0.16, 0.56, 0.82, 1.0],
                obstacle: [1.0, 0.19, 0.19, 1.0],
                color0: RED,
                color1: BLUE,
                color0_boost: boost_colors[0],
                color1_boost: boost_colors[1],
            }),
        }
    }

    /// A one-difficulty map on DefaultEnvironment with this difficulty customData.
    fn project(defaults: EnvironmentDefaults, custom: &str) -> Project {
        let mut p = Project::new_map("song.wav", wav(10.0), 120.0);
        p.info.sets[0].difficulties[0].custom_data =
            Some(RawValue::from_string(custom.into()).unwrap());
        p.environments = HashMap::from([("DefaultEnvironment".to_string(), defaults)]);
        p
    }

    fn saved_info(p: &mut Project, format: Format) -> (Info, Vec<String>) {
        p.format = format;
        let (files, warnings) = p.export();
        (Info::parse(file(&files, "Info.dat")).unwrap(), warnings)
    }

    fn assert_same(custom: &str, defaults: EnvironmentDefaults) -> (Info, Vec<String>) {
        let mut p = project(defaults.clone(), custom);
        let (v2, _) = saved_info(&mut p, Format::Legacy);
        let (v4, warnings) = saved_info(&mut p, Format::V4);
        let d = |i: &Info| i.difficulty_sets[0].difficulties[0].clone();
        let (a, b) = (
            shown(&v2, &d(&v2), &defaults),
            shown(&v4, &d(&v4), &defaults),
        );
        for (x, y) in a.0.iter().chain(&a.1).zip(b.0.iter().chain(&b.1)) {
            assert!(close(*x, *y), "{custom}: v2 {a:?}\nv4 {b:?}");
        }
        (v4, warnings)
    }

    const NOTES: &str = r#"{"_difficultyLabel":"Hi","_colorLeft":{"r":1,"g":0.5,"b":0},"_colorRight":{"r":0,"g":0.5,"b":1},"_obstacleColor":{"r":0,"g":1,"b":0}}"#;

    #[test]
    fn note_colors_light_the_environment_too() {
        let (info, warnings) = assert_same(NOTES, env(false, [[0.0; 4]; 2]));
        assert!(warnings.is_empty(), "{warnings:?}");
        let d = &info.difficulty_sets[0].difficulties[0];
        let s = beatmap_scheme(&info, d).unwrap();
        assert!(s.override_notes && s.override_lights);
        assert_eq!(
            d.custom_data.as_ref().unwrap().get(),
            r#"{"_difficultyLabel":"Hi"}"#
        );
    }

    #[test]
    fn songcore_boost_on_an_environment_without_boost() {
        // CrabRave: no boost, yet boost colors in its scheme; SongCore turns boost on
        let defaults = env(false, [[0.9, 0.2, 0.6, 1.0], [0.2, 0.9, 0.6, 1.0]]);
        assert_same(r#"{"_colorLeft":{"r":1,"g":1,"b":0}}"#, defaults);
    }

    #[test]
    fn walls_alone_override_notes_only() {
        let (info, _) = assert_same(
            r#"{"_obstacleColor":{"r":0,"g":1,"b":0}}"#,
            env(true, [[0.9, 0.0, 0.0, 1.0], [0.4, 0.4, 1.0, 1.0]]),
        );
        let s = beatmap_scheme(&info, &info.difficulty_sets[0].difficulties[0]).unwrap();
        assert!(s.override_notes && !s.override_lights);
    }

    #[test]
    fn boost_colors_on_a_boost_environment() {
        assert_same(
            r#"{"_envColorLeft":{"r":1,"g":0,"b":1},"_envColorLeftBoost":{"r":1,"g":1,"b":1},"_envColorRightBoost":{"r":0,"g":0,"b":0,"a":0}}"#,
            env(true, [[0.9, 0.0, 0.0, 1.0], [0.4, 0.4, 1.0, 1.0]]),
        );
    }

    #[test]
    fn difficulties_with_the_same_colors_share_a_scheme() {
        let mut p = project(env(false, [[0.0; 4]; 2]), NOTES);
        p.add_difficulty("Standard", "Hard", true).unwrap();
        for d in &mut p.info.sets[0].difficulties {
            d.custom_data = Some(RawValue::from_string(NOTES.into()).unwrap());
        }
        let (info, _) = saved_info(&mut p, Format::V4);
        assert_eq!(info.color_schemes.len(), 1);
        let idx: Vec<_> = info.difficulty_sets[0]
            .difficulties
            .iter()
            .map(|d| d.beatmap_color_scheme_idx)
            .collect();
        assert_eq!(idx, [Some(0), Some(0)]);
    }

    #[test]
    fn white_is_dropped_and_unknown_environments_keep_their_keys() {
        let white = r#"{"_colorLeft":{"r":1,"g":0,"b":0},"_envColorWhite":{"r":1,"g":1,"b":1}}"#;
        let (_, warnings) = assert_same(white, env(false, [[0.0; 4]; 2]));
        assert!(warnings.iter().any(|w| w.contains("white")), "{warnings:?}");

        let mut p = project(env(false, [[0.0; 4]; 2]), NOTES);
        p.environments.clear();
        let (info, warnings) = saved_info(&mut p, Format::V4);
        assert!(
            warnings.iter().any(|w| w.contains("unknown")),
            "{warnings:?}"
        );
        assert!(info.color_schemes.is_empty());
        let d = &info.difficulty_sets[0].difficulties[0];
        assert_eq!(d.custom_data.as_ref().unwrap().get(), NOTES);
    }

    #[test]
    fn a_v4_source_keeps_its_customdata() {
        // v2 keys in a v4 Info do nothing in the game: they stay as they are
        let mut p = project(env(false, [[0.0; 4]; 2]), NOTES);
        p.environments.clear();
        p.format = Format::V4;
        let (files, _) = p.export();
        let mut again = Project::from_files(files).unwrap();
        again.environments =
            HashMap::from([("DefaultEnvironment".into(), env(false, [[0.0; 4]; 2]))]);
        let (info, _) = saved_info(&mut again, Format::V4);
        assert!(info.color_schemes.is_empty());
    }
}
