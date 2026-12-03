//! The cut sounds on a catalog replay with stacks, towers, doubles, misses and bad cuts: one sound per colour within
//! 1 ms, and the before-cut envelopes within [0, 1], a good cut's sound at full level by its delivery in nearly every
//! case (a real swing is faster than 4 m/s), silent after a miss's fade. Passes vacuously without the catalog.
//!
//! `cargo test -p bsr-game --release --test cut_sounds -- --nocapture`

use std::path::Path;

use bsr_format::bsor;
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_game::cut_sounds::{before_cut_envelopes, cut_sounds};
use bsr_game::level::NoteResult;
use bsr_game::{Level, Options};

const WEBPARITY: &str = r"D:\bsq-perf\pcref\webparity";

#[test]
fn ground_pound() {
    let root = Path::new(WEBPARITY);
    let Ok(zip) = std::fs::read(root.join("maps").join("587BE0BE0A3801BBB38E1D2D29F32D4B318DD1FE.zip")) else { return };
    let Ok(rb) = std::fs::read(root.join("replays").join("34387949.bsor")) else { return };
    let files = MapFiles::from_entries(read_zip(&zip).unwrap());
    let replay = bsor::decode(&rb).unwrap();
    let map = files.load(&replay.info.mode, &replay.info.difficulty).unwrap().unwrap();
    let level = Level::new(&map, &replay, &Options::default());
    let sounds = cut_sounds(&level);
    // one sound per colour per 1 ms row
    for w in sounds.windows(2) {
        if w[0].color == w[1].color {
            assert!(w[1].time - w[0].time >= 0.001 - 1e-6, "two sounds of one colour within 1 ms at {}", w[0].time);
        }
    }
    let colour_notes = level.notes.iter().filter(|n| !n.fake && n.color != bsr_format::beatmap::ColorType::None
        && n.gameplay != bsr_game::timerow::GameplayType::BurstSliderElement).count();
    let envs = before_cut_envelopes(&level, &sounds);
    let (mut good, mut full, mut misses, mut silent) = (0, 0, 0, 0);
    for (c, env) in sounds.iter().zip(&envs) {
        assert!(env.iter().all(|&(_, v)| (0.0..=1.0).contains(&v)), "envelope out of range at {}", c.time);
        let n = &level.notes[c.note as usize];
        match n.result {
            NoteResult::Good if !env.is_empty() => {
                good += 1;
                if env.last().unwrap().1 > 0.99 {
                    full += 1;
                }
            }
            NoteResult::Miss if !env.is_empty() => {
                misses += 1;
                if env.last().unwrap().1 < 0.01 {
                    silent += 1;
                }
            }
            _ => {}
        }
    }
    println!("{} colour notes -> {} sounds; good cuts at full level by the delivery {full} / {good}; misses faded {silent} / {misses}",
             colour_notes, sounds.len());
    assert!(sounds.len() < colour_notes, "stacks share sounds");
    assert!(full * 10 >= good * 9, "{full} of {good} good cuts at full level");
    assert_eq!(silent, misses);
}
