//! The viewer's drawing options on catalog replays

use bsr_format::bsor::{self, Replay};
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::LoadedMap;
use bsr_game::objects::saber_trail::SaberTrails;
use bsr_game::{FrameState, Game, GameplayType, Level, NotePhase, NoteState, Options, ViewOptions};
use serde::Deserialize;

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

#[derive(Deserialize, Clone)]
struct CatalogEntry {
    hash: String,
    difficulty: String,
    characteristic: String,
    #[serde(rename = "replayFile")]
    replay_file: String,
    #[serde(rename = "beatleaderScoreId")]
    score_id: u64,
}

fn entry(score_id: u64) -> Option<CatalogEntry> {
    let bytes = std::fs::read(CATALOG).ok()?;
    let cat: Vec<CatalogEntry> = serde_json::from_slice(&bytes).expect("catalog.json");
    cat.into_iter().find(|e| e.score_id == score_id)
}

fn load(e: &CatalogEntry) -> (LoadedMap, Replay) {
    let data =
        std::fs::read(std::path::Path::new(MAPS).join(format!("{}.zip", e.hash))).expect("map zip");
    let files = MapFiles::from_entries(read_zip(&data).expect("zip"));
    let map = files
        .load(&e.characteristic, &e.difficulty)
        .expect("map")
        .expect("complete");
    let replay = bsor::decode(&std::fs::read(&e.replay_file).expect("replay")).expect("bsor");
    (map, replay)
}

const REPLAYS: [u64; 3] = [35110440, 34957323, 35120230];

fn times(level: &Level, step: f32) -> Vec<f32> {
    let end = level.replay.times.last().copied().unwrap_or(0.0);
    (0..)
        .map(|i| i as f32 * step)
        .take_while(|&t| t <= end)
        .collect()
}

fn other() -> ViewOptions {
    ViewOptions {
        no_jumps: true,
        no_note_look: true,
        modifier_visuals: false,
        smoothing: 0.1,
        saber_offset: 0.2,
        tricks: true,
        highlight_errors: true,
        highlight_perfect: true,
        no_arc_miss_fade: true,
    }
}

#[test]
fn defaults_are_the_plain_evaluation() {
    for id in REPLAYS {
        let Some(e) = entry(id) else { return };
        let (map, replay) = load(&e);
        let level = Level::new(&map, &replay, &Options::default());
        let grid = times(&level, 0.25);
        let mut plain = Game::new(level.clone());
        let mut set = Game::new(level.clone());
        set.set_view(ViewOptions::default());
        let mut round = Game::new(level);
        let mut scratch = FrameState::default();
        round.set_view(other());
        for &t in grid.iter().take(400) {
            round.frame(t as f64, &mut scratch);
        }
        round.set_view(ViewOptions::default());
        let (mut a, mut b, mut c) = (
            FrameState::default(),
            FrameState::default(),
            FrameState::default(),
        );
        for &t in &grid {
            plain.frame(t as f64, &mut a);
            set.frame(t as f64, &mut b);
            round.frame(t as f64, &mut c);
            let (sa, sb, sc) = (format!("{a:?}"), format!("{b:?}"), format!("{c:?}"));
            assert!(sa == sb, "{id} at {t}: default options differ");
            assert!(sa == sc, "{id} at {t}: the round trip differs");
        }
        println!("{id}: {} frames equal", grid.len());
    }
}

#[test]
fn no_jumps_holds_the_arrival_pose() {
    for id in REPLAYS {
        let Some(e) = entry(id) else { return };
        let (map, replay) = load(&e);
        let level = Level::new(&map, &replay, &Options::default());
        let noodle = level.mods.noodle;
        let mut plain = Game::new(level.clone());
        let mut flat = Game::new(level);
        flat.set_view(ViewOptions {
            no_jumps: true,
            ..ViewOptions::default()
        });
        let (mut a, mut b) = (FrameState::default(), FrameState::default());
        let mut checked = 0;
        let mut first_y = std::collections::HashMap::new();
        let mut max_dy = 0.0f32;
        let note_times: Vec<(u32, f32, f32, bool)> = plain
            .level()
            .notes
            .iter()
            .enumerate()
            .map(|(i, n)| (i as u32, n.time, n.cut_at, n.fake))
            .collect();
        for (index, time, cut_at, fake) in note_times {
            let s = time.min(cut_at - 1e-3);
            if fake || !(time > 1.0) || s < time - 0.05 {
                continue;
            }
            plain.frame(s as f64, &mut a);
            flat.frame(s as f64, &mut b);
            let (Some(pa), Some(pb)) = (
                a.notes.iter().find(|n| n.note == index),
                b.notes.iter().find(|n| n.note == index),
            ) else {
                continue;
            };
            if pa.phase != NotePhase::Jump || pb.phase != NotePhase::Jump || pa.jump_progress < 0.25
            {
                continue;
            }
            assert!(pb.position.is_finite() && pb.rotation.is_finite());
            if !noodle {
                let (la, lb) = (
                    pa.root_rotation.inverse() * pa.position,
                    pb.root_rotation.inverse() * pb.position,
                );
                let dy = lb.y - la.y;
                assert!(
                    (la.x - lb.x).abs() < 1e-4
                        && (la.z - lb.z).abs() < 1e-4
                        && dy > -1e-5
                        && dy < 0.05,
                    "{id} note {index} at {s}: {la} vs {lb}"
                );
            }
            checked += 1;
        }
        if !noodle {
            for t in times(flat.level(), 0.05) {
                flat.frame(t as f64, &mut b);
                for s in &b.notes {
                    if s.phase != NotePhase::Jump
                        || s.jump_progress > 0.5
                        || s.gameplay == GameplayType::Bomb
                    {
                        continue;
                    }
                    let lane = s.root_rotation.inverse() * s.position;
                    let y0 = *first_y.entry(s.note).or_insert(lane.y);
                    max_dy = max_dy.max((lane.y - y0).abs());
                }
            }
            assert!(max_dy < 1e-4, "{id}: no-jump height moved by {max_dy}");
        }
        println!("{id}: {checked} notes meet at their time; no-jump height spread {max_dy}");
        assert!(checked > 50);
    }
}

#[test]
fn modifier_visuals_off_draws_plain_notes() {
    let Some(e) = entry(REPLAYS[0]) else { return };
    let (map, mut replay) = load(&e);
    replay.info.modifiers = "DA,GN,SC".into();
    let level = Level::new(&map, &replay, &Options::default());
    let mut on = Game::new(level.clone());
    let mut off = Game::new(level);
    off.set_view(ViewOptions {
        modifier_visuals: false,
        ..ViewOptions::default()
    });
    let (mut a, mut b) = (FrameState::default(), FrameState::default());
    let (mut ghosts, mut faded, mut small) = (0, 0, 0);
    for t in times(on.level(), 0.1) {
        on.frame(t as f64, &mut a);
        off.frame(t as f64, &mut b);
        assert_eq!(a.notes.len(), b.notes.len());
        for (x, y) in a.notes.iter().zip(&b.notes) {
            ghosts += x.hide_cube as usize;
            faded += (x.arrow_alpha < 1.0) as usize;
            small += (x.scale < 1.0) as usize;
            assert!(
                !y.hide_cube && y.arrow_alpha == 1.0 && y.scale == 1.0,
                "note {} drawn with modifier visuals",
                y.note
            );
            assert_eq!(x.position, y.position);
        }
    }
    println!("GN cubes hidden {ghosts}, arrows faded {faded}, small {small} (with the visuals); none without");
    assert!(ghosts > 0 && faded > 0 && small > 0);
}

#[test]
fn smoothing_follows_the_sabers() {
    let Some(e) = entry(REPLAYS[0]) else { return };
    let (map, replay) = load(&e);
    let level = Level::new(&map, &replay, &Options::default());
    let mut plain = Game::new(level.clone());
    let mut smooth = Game::new(level);
    smooth.set_view(ViewOptions {
        smoothing: 0.1,
        ..ViewOptions::default()
    });
    let trails = SaberTrails::new(smooth.level());
    let (mut a, mut b) = (FrameState::default(), FrameState::default());
    let mut max_d = 0.0f32;
    let mut sum_d = 0.0f64;
    let mut n = 0;
    let mut rows = Vec::new();
    for t in times(plain.level(), 0.1).into_iter().skip(20) {
        plain.frame(t as f64, &mut a);
        smooth.frame(t as f64, &mut b);
        assert_eq!(a.head, b.head, "the head stays the recorded pose");
        for (x, y) in [(a.left_saber, b.left_saber), (a.right_saber, b.right_saber)] {
            assert!(y.position.is_finite() && (y.rotation.length() - 1.0).abs() < 1e-4);
            let d = (x.position - y.position).length();
            max_d = max_d.max(d);
            sum_d += d as f64;
            n += 1;
        }
        assert!(trails.frame(0, t, b.left_saber, None, glam::Vec4::ONE, &mut rows));
        assert!(rows.iter().all(|v| v.position.is_finite()));
    }
    println!(
        "100 ms smoothing: saber positions move {:.4} m mean, {max_d:.4} m max",
        sum_d / n as f64
    );
    assert!(max_d < 0.25 && sum_d / (n as f64) > 1e-4);
}

#[test]
fn saber_offset_tricks_and_highlights() {
    let Some(e) = entry(REPLAYS[0]) else { return };
    let (map, mut replay) = load(&e);
    let level = Level::new(&map, &replay, &Options::default());
    let mut plain = Game::new(level.clone());
    let mut moved = Game::new(level.clone());
    moved.set_view(ViewOptions {
        saber_offset: 0.2,
        ..ViewOptions::default()
    });
    let (mut a, mut b) = (FrameState::default(), FrameState::default());
    let mut worst = 0.0f32;
    for t in times(plain.level(), 0.5).into_iter().skip(4) {
        plain.frame(t as f64, &mut a);
        moved.frame(t as f64, &mut b);
        assert_eq!(a.head, b.head);
        assert_eq!(a.notes, b.notes);
        for (x, y) in [(a.left_saber, b.left_saber), (a.right_saber, b.right_saber)] {
            // along the blade (Unity local +z)
            let want = x.position + x.rotation * glam::Vec3::new(0.0, 0.0, 0.2);
            worst = worst.max((y.position - want).length());
            assert_eq!(x.rotation, y.rotation);
        }
    }
    assert!(worst < 1e-5, "offset off by {worst}");

    use bsr_game::replay::view::NoteHighlight;
    let scoring = bsr_game::scoring::Scoring::new(&level, &replay);
    let h = bsr_game::replay::view::Highlights::new(&level, &scoring.notes, &replay.walls);
    let errors = h.note.iter().filter(|k| k.is_error()).count();
    let perfect = h
        .note
        .iter()
        .filter(|&&k| k == NoteHighlight::Perfect)
        .count();
    let mut lit = Game::new(level.clone());
    lit.set_highlights(Some(std::sync::Arc::new(h.clone())));
    let mut only_errors = Game::new(level.clone());
    only_errors.set_highlights(Some(std::sync::Arc::new(h.clone())));
    only_errors.set_view(ViewOptions {
        highlight_errors: true,
        ..ViewOptions::default()
    });
    lit.set_view(ViewOptions {
        highlight_errors: true,
        highlight_perfect: true,
        ..ViewOptions::default()
    });
    let mut c = FrameState::default();
    let (mut marked_errors, mut marked_perfect) = (0, 0);
    for t in times(plain.level(), 0.1) {
        plain.frame(t as f64, &mut a);
        lit.frame(t as f64, &mut b);
        only_errors.frame(t as f64, &mut c);
        assert_eq!(a.notes.len(), b.notes.len());
        for ((x, y), z) in a.notes.iter().zip(&b.notes).zip(&c.notes) {
            assert_eq!(x.highlight, NoteHighlight::None);
            let want = h.note[x.note as usize];
            assert_eq!(y.highlight, want);
            assert_eq!(
                z.highlight,
                if want.is_error() {
                    want
                } else {
                    NoteHighlight::None
                }
            );
            marked_errors += usize::from(want.is_error());
            marked_perfect += usize::from(want == NoteHighlight::Perfect);
            assert_eq!(
                NoteState {
                    highlight: NoteHighlight::None,
                    ..*y
                },
                *x
            );
        }
    }
    println!("errors {errors} notes ({marked_errors} drawn marked), 115s {perfect} ({marked_perfect} drawn marked)");
    assert!(errors > 0 && marked_errors > 0 && perfect > 0 && marked_perfect > 0);

    let (t0, t1) = (replay.frames[200].time, replay.frames[201].time);
    let mut blob = Vec::new();
    let mut put = |v: &[u8]| blob.extend_from_slice(v);
    put(&1_630_166_513i32.to_le_bytes());
    put(&1i32.to_le_bytes());
    put(&1i32.to_le_bytes());
    put(&2i32.to_le_bytes());
    for (t, x) in [(t0, 1.0f32), (t1, 2.0f32)] {
        for f in [t, x, 1.5, 0.5, 0.0, 0.0, 0.0, 1.0] {
            put(&f.to_le_bytes());
        }
    }
    put(&0i32.to_le_bytes());
    replay.custom_data.push(bsr_format::bsor::CustomDataEntry {
        key: "reesabers:tricks-replay".into(),
        data: blob,
    });
    let tricks = bsr_game::replay::view::TrickPoses::new(&replay).expect("tricks");
    assert_eq!((tricks.left.len(), tricks.right.len()), (2, 0));
    let mut tricked = Game::new(level);
    tricked.set_tricks(Some(std::sync::Arc::new(tricks)));
    tricked.set_view(ViewOptions {
        tricks: true,
        ..ViewOptions::default()
    });
    tricked.frame(t0 as f64, &mut b);
    plain.frame(t0 as f64, &mut a);
    assert_eq!(b.left_saber.position, glam::Vec3::new(1.0, 1.5, 0.5));
    assert_eq!(a.right_saber, b.right_saber);
    tricked.frame(((t0 as f64) + (t1 as f64)) / 2.0, &mut b);
    assert!(
        (b.left_saber.position.x - 1.5).abs() < 1e-3,
        "between two trick frames: {}",
        b.left_saber.position.x
    );
}

#[test]
fn game_note_jump_settings() {
    let Some(e) = entry(35110440) else { return };
    let (map, replay) = load(&e);
    let level = |jump| {
        Level::new(
            &map,
            &replay,
            &Options {
                jump,
                ..Options::default()
            },
        )
    };
    let at = |l: &Level| l.movement.at(60.0);
    let own = level(bsr_game::JumpSetting::Map);
    assert_eq!(
        format!("{:?}", at(&level(bsr_game::JumpSetting::BeatOffset(0.0)))),
        format!("{:?}", at(&own))
    );
    assert!(
        at(&level(bsr_game::JumpSetting::BeatOffset(-0.5))).jump_distance < at(&own).jump_distance
    );
    assert!(
        at(&level(bsr_game::JumpSetting::BeatOffset(0.5))).jump_distance > at(&own).jump_distance
    );
    assert_eq!(
        at(&level(bsr_game::JumpSetting::Duration(0.4))).half_jump_duration,
        0.4
    );
}
