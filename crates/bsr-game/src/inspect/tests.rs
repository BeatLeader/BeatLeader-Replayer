use bsr_format::bsor::{
    Frame, NoteCutInfo, NoteEvent, NoteEventType, Pose, Quat as BQuat, Replay, Vec3 as BVec3,
};
use bsr_format::package::MapFiles;
use bsr_format::zip::ZipEntry;
use glam::{Quat, Vec3};

use super::*;
use crate::objects::notes::{evaluate_spawned_note, LookState, NoteState};
use crate::Level;

const NOTES: usize = 40;
const FRAME: f32 = 0.01;
/// Seconds before a note's beat its cut's frame lies.
const EARLY: f32 = 0.01;

fn note_time(note: usize) -> f32 {
    2.0 + note as f32 * 0.5
}

fn frame_of(note: usize) -> usize {
    ((note_time(note) - EARLY) / FRAME).round() as usize
}

fn map() -> bsr_format::package::LoadedMap {
    let info = r#"{"_version":"2.0.0","_songName":"cuts","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,
        "_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg",
        "_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard",
        "_difficultyBeatmaps":[{"_difficulty":"Hard","_difficultyRank":5,"_beatmapFilename":"Hard.dat","_noteJumpMovementSpeed":10,
        "_noteJumpStartBeatOffset":0}]}]}"#;
    let notes: Vec<String> = (0..NOTES)
        .map(|i| {
            format!(
                r#"{{"_time":{},"_lineIndex":{},"_lineLayer":{},"_type":{},"_cutDirection":1}}"#,
                4 + i,
                1 + i % 2,
                i % 3,
                i % 2
            )
        })
        .collect();
    let beatmap = format!(
        r#"{{"_version":"2.0.0","_events":[],"_notes":[{}],"_obstacles":[]}}"#,
        notes.join(",")
    );
    let entry = |name: &str, data: &str| ZipEntry {
        name: name.into(),
        data: data.as_bytes().to_vec(),
        crc_ok: true,
    };
    MapFiles::from_entries(vec![entry("Info.dat", info), entry("Hard.dat", &beatmap)])
        .load("Standard", "Hard")
        .unwrap()
        .unwrap()
}

fn vector(v: Vec3) -> BVec3 {
    BVec3 {
        x: v.x,
        y: v.y,
        z: v.z,
    }
}

fn pose(position: Vec3) -> Pose {
    turned_pose(position, Quat::IDENTITY)
}

fn turned_pose(position: Vec3, rotation: Quat) -> Pose {
    let [x, y, z, w] = rotation.to_array();
    Pose {
        position: vector(position),
        rotation: BQuat { x, y, z, w },
    }
}

fn level_of(replay: &Replay) -> Level {
    Level::new(&map(), replay, &crate::Options::default())
}

/// A play of `height` that cuts every note downwards through its middle, `aside(note)` metres to the
/// right of it.
fn play(height: f32, aside: impl Fn(usize) -> f32) -> Replay {
    let mut replay = Replay::default();
    replay.info.game_version = "1.40.8_7379".into();
    replay.info.height = height;
    replay.frames = (0..2300)
        .map(|i| Frame {
            time: i as f32 * FRAME,
            fps: 100,
            head: pose(Vec3::new(0.0, height - 0.1, 0.0)),
            left: pose(Vec3::new(-0.3, 1.0, -2.0)),
            right: pose(Vec3::new(0.3, 1.0, -2.0)),
        })
        .collect();
    let level = level_of(&replay);
    for note in 0..NOTES {
        let hand = note % 2;
        let frame = frame_of(note);
        let mut state = NoteState::default();
        assert!(evaluate_spawned_note(
            &level,
            &level.notes[note],
            note as u32,
            replay.frames[frame].time,
            &mut LookState::with_checkpoints(),
            &mut state,
        ));
        let centre = state.position;
        let aside = aside(note);
        // only the middle of the blade before lies in the cut plane, as the game builds it
        let before = Quat::from_rotation_y(0.1);
        for (frame, above, rotation) in [(frame - 1, 0.15, before), (frame, -0.05, Quat::IDENTITY)]
        {
            let middle = centre + Vec3::new(aside, above, -0.1);
            let frame = &mut replay.frames[frame];
            *[&mut frame.left, &mut frame.right][hand] =
                turned_pose(middle - rotation * Vec3::Z * 0.5, rotation);
        }
        replay.notes.push(NoteEvent {
            note_id: (1000 * (1 + note % 2) + 100 * (note % 3) + 10 * hand + 1) as i32,
            event_time: replay.frames[frame].time,
            spawn_time: note_time(note),
            event_type: NoteEventType::Good,
            cut: Some(NoteCutInfo {
                speed_ok: true,
                direction_ok: true,
                saber_type_ok: true,
                was_cut_too_soon: false,
                saber_speed: 20.0,
                saber_dir: vector(Vec3::NEG_Y),
                saber_type: hand as i32,
                time_deviation: EARLY,
                cut_dir_deviation: 0.0,
                cut_point: vector(centre + Vec3::X * aside),
                cut_normal: vector(Vec3::NEG_X),
                cut_distance_to_center: aside.abs(),
                cut_angle: -90.0,
                before_cut_rating: 1.0,
                after_cut_rating: 1.0,
            }),
        });
    }
    replay
}

fn flagged(report: &CutReport) -> Vec<u32> {
    let flagged = |check: &&CutCheck| check.flags != 0;
    report
        .cuts
        .iter()
        .filter(flagged)
        .map(|c| c.event)
        .collect()
}

#[test]
fn an_honest_play_has_nothing_flagged() {
    let replay = play(1.7, |note| [0.0, 0.1, -0.2][note % 3]);
    let report = check_cuts(&level_of(&replay), &replay);
    assert_eq!(report.measured, NOTES as u32);
    assert!(flagged(&report).is_empty(), "{:?}", flagged(&report));
    assert_eq!(report.placement.height_shift, 0.0);
    assert!(!report.other_sabers && !report.other_places);
    for check in &report.cuts {
        let blade = check.blade.unwrap();
        assert!(blade.gap < 0.0, "cut {}: {}", check.event, blade.gap);
        assert!(blade.place_error.unwrap() < 1e-3);
        assert_eq!(
            blade.time,
            replay.frames[frame_of(check.event as usize)].time
        );
    }
}

#[test]
fn a_cut_on_a_frame_that_repeats_the_song_time_is_measured() {
    let mut replay = play(1.7, |_| 0.0);
    let frame = frame_of(7);
    let cut = replay.frames[frame].clone();
    let before = replay.frames[frame - 1].clone();
    replay.frames[frame] = Frame {
        time: cut.time,
        ..before
    };
    let report = check_cuts(&level_of(&replay), &replay);
    assert_eq!(flagged(&report), [7]);

    replay.repeated_frames.push(cut);
    let report = check_cuts(&level_of(&replay), &replay);
    assert!(flagged(&report).is_empty(), "{:?}", flagged(&report));
    assert!(report.cuts[7].blade.is_some());
}

#[test]
fn a_blade_past_the_box_is_outside() {
    let replay = play(1.7, |note| if note == 7 { 0.9 } else { 0.0 });
    let report = check_cuts(&level_of(&replay), &replay);
    assert_eq!(flagged(&report), [7]);
    let check = &report.cuts[7];
    assert_eq!(check.flags, flags::OUTSIDE);
    // the box reaches 0.4 m to the side of an upright note
    let gap = check.blade.unwrap().gap;
    assert!((0.4..=0.5).contains(&gap), "{gap}");
}

#[test]
fn cuts_say_where_the_notes_stood_when_the_recorded_height_is_wrong() {
    let mut replay = play(1.9, |_| 0.0);
    replay.info.height = 1.6;
    let mut level = level_of(&replay);
    let report = check_cuts(&level, &replay);
    assert!(flagged(&report).is_empty(), "{:?}", flagged(&report));
    let shift = report.placement.height_shift;
    assert!(shift > 0.05, "{shift}");

    let heights =
        |level: &Level| -> Vec<f32> { level.notes.iter().map(|n| n.spawn.gravity_base).collect() };
    let recorded = heights(&level);
    let placed = PlacedLevel::place(&mut level, &report.placement);
    for (at, was) in heights(&level).into_iter().zip(&recorded) {
        assert!((at - was - shift).abs() < 1e-5);
    }
    placed.restore(&mut level);
    assert_eq!(heights(&level), recorded);
}

#[test]
fn recorded_hands_the_sabers_left_are_not_measured() {
    let mut replay = play(1.7, |_| 0.0);
    for frame in &mut replay.frames {
        frame.left.position.x += 0.6;
        frame.right.position.x += 0.6;
    }
    let report = check_cuts(&level_of(&replay), &replay);
    assert!(report.other_sabers);
    assert_eq!(report.measured, 0);
    assert!(report
        .cuts
        .iter()
        .all(|check| check.flags == flags::UNMATCHED && check.blade.is_none()));
}

#[test]
fn slow_cuts_and_the_wrong_saber_are_flagged() {
    let mut replay = play(1.7, |_| 0.0);
    replay.notes[3].cut.as_mut().unwrap().saber_speed = 1.2;
    replay.notes[4].cut.as_mut().unwrap().saber_type_ok = false;
    let report = check_cuts(&level_of(&replay), &replay);
    assert_eq!(report.cuts[3].flags, flags::SLOW);
    assert_eq!(report.cuts[4].flags, flags::SABER);
    assert_eq!(flagged(&report), [3, 4]);
}

#[test]
fn angles_that_would_put_good_swings_outside_are_wrong_themselves() {
    // on the side of each note that turns towards the player, just past the box of an upright note
    let mut replay = play(1.7, |note| if note % 2 == 0 { 0.43 } else { -0.43 });
    for note in 0..NOTES {
        let tip = |frame: usize| {
            let frame = &replay.frames[frame];
            let saber = [&frame.left, &frame.right][note % 2];
            let (at, turn) = (saber.position, saber.rotation);
            let turn = Quat::from_xyzw(turn.x, turn.y, turn.z, turn.w);
            Vec3::new(at.x, at.y, at.z) + turn * Vec3::Z
        };
        let way = tip(frame_of(note)) - tip(frame_of(note) - 1);
        replay.notes[note].cut.as_mut().unwrap().cut_dir_deviation =
            way.y.atan2(way.x).to_degrees() + 90.0;
    }
    replay.notes[9].cut.as_mut().unwrap().cut_dir_deviation = 75.0;
    let report = check_cuts(&level_of(&replay), &replay);
    assert_eq!(report.placement.turn, NoteTurn::Head);
    assert!(report.placement.contradicted > 0);
    assert!(flagged(&report).is_empty(), "{:?}", flagged(&report));
}

#[test]
fn a_recorded_angle_past_the_tolerance_is_flagged() {
    let mut replay = play(1.7, |_| 0.0);
    replay.notes[5].cut.as_mut().unwrap().cut_dir_deviation = 59.9;
    replay.notes[6].cut.as_mut().unwrap().cut_dir_deviation = -61.0;
    let report = check_cuts(&level_of(&replay), &replay);
    assert_eq!(flagged(&report), [6]);
    assert_eq!(report.cuts[6].flags, flags::DIRECTION);

    replay.info.modifiers = "SA".into();
    let report = check_cuts(&level_of(&replay), &replay);
    assert_eq!(flagged(&report), [5, 6]);
}

#[test]
fn pro_mode_notes_are_narrower() {
    let mut replay = play(1.7, |note| if note == 7 { 0.38 } else { 0.0 });
    assert!(flagged(&check_cuts(&level_of(&replay), &replay)).is_empty());
    replay.info.modifiers = "PM".into();
    let report = check_cuts(&level_of(&replay), &replay);
    assert_eq!(flagged(&report), [7]);
    assert_eq!(report.cuts[7].flags, flags::OUTSIDE);
}

#[test]
fn a_chain_link_reaches_back_to_the_one_before() {
    let link = |reach: f32| {
        BoxRules::default()
            .good(crate::GameplayType::BurstSliderElement, 8, reach)
            .place(glam::Mat4::IDENTITY)
    };
    let front = |target: OrientedBox| target.center.z - target.half[2];
    let back = |target: OrientedBox| target.center.z + target.half[2];
    assert!((front(link(0.0)) - front(link(0.6)) - 0.6).abs() < 1e-6);
    assert!((back(link(0.0)) - back(link(0.6))).abs() < 1e-6);
}
