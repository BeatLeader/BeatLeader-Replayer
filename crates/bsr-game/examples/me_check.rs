//! A Mapping Extensions summary of a played difficulty: the gate, the replay match

use bsr_format::bsor;
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_game::{Level, Options};

fn range(v: impl Iterator<Item = f32>) -> (f32, f32) {
    v.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), x| {
        (a.min(x), b.max(x))
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let zip = std::fs::read(&args[1]).expect("map zip");
    let replay = bsor::decode(&std::fs::read(&args[2]).expect("replay")).expect("bsor");
    let characteristic = args
        .get(3)
        .cloned()
        .unwrap_or_else(|| replay.info.mode.clone());
    let difficulty = args
        .get(4)
        .cloned()
        .unwrap_or_else(|| replay.info.difficulty.clone());
    let files = MapFiles::from_entries(read_zip(&zip).expect("zip"));
    let map = files
        .load(&characteristic, &difficulty)
        .expect("map")
        .expect("complete");
    let level = Level::new(&map, &replay, &Options::default());
    println!(
        "{} {} ({}), game {}, left-handed {}",
        map.info.song_name,
        difficulty,
        characteristic,
        replay.info.game_version,
        replay.info.left_handed
    );
    println!("mods {:?}, mirrored {}", level.mods, level.mirrored);
    println!(
        "notes {}, walls {}, replay events {}, unmatched events {}, unmatched notes {}",
        level.notes.len(),
        level.obstacles.len(),
        level.replay.events.len(),
        level.unmatched_events,
        level.unmatched_notes
    );
    let (score, max) = bsr_game::scoring::Scoring::new(&level, &replay).final_scores(&level);
    println!(
        "replayed score {score} (max {max}), the replay's info.score {}",
        replay.info.score
    );
    let (x0, x1) = range(level.notes.iter().map(|n| n.spawn.jump_end_offset.x));
    let (y0, y1) = range(
        level
            .notes
            .iter()
            .map(|n| n.spawn.jump_end_offset.y + n.spawn.gravity_base),
    );
    println!("notes: jump-end x {x0:.3}..{x1:.3} m, apex y {y0:.3}..{y1:.3} m");
    let mut dirs: Vec<i32> = level.notes.iter().map(|n| n.cut_direction).collect();
    dirs.sort();
    dirs.dedup();
    println!("cut directions {dirs:?}");
    let (wx0, wx1) = range(level.obstacles.iter().map(|o| o.move_offset.x));
    let (wy0, wy1) = range(level.obstacles.iter().map(|o| o.move_offset.y));
    let (ww0, ww1) = range(level.obstacles.iter().map(|o| o.obstacle_width));
    let (wh0, wh1) = range(level.obstacles.iter().map(|o| o.obstacle_height));
    let top = range(
        level
            .obstacles
            .iter()
            .map(|o| o.move_offset.y + o.obstacle_height),
    )
    .1;
    println!("walls: centre x {wx0:.3}..{wx1:.3} m, bottom y {wy0:.3}..{wy1:.3} m, width {ww0:.3}..{ww1:.3} m, height {wh0:.3}..{wh1:.3} m, top {top:.3} m");
    for o in level.obstacles.iter().take(6) {
        println!(
            "  wall t {:.3} lane {} layer {} w {} h {}: x {:.4} y {:.4} w {:.4} h {:.4}",
            o.time,
            o.line_index,
            o.line_layer,
            o.width,
            o.height,
            o.move_offset.x,
            o.move_offset.y,
            o.obstacle_width,
            o.obstacle_height
        );
    }
    for n in level.notes.iter().take(6) {
        println!(
            "  note t {:.3} lane {} layer {} cut {} bj {}: end ({:.4}, {:.4}) gravity base {:.4}",
            n.time,
            n.line_index,
            n.line_layer,
            n.cut_direction,
            n.before_jump_layer,
            n.spawn.jump_end_offset.x,
            n.spawn.jump_end_offset.y,
            n.spawn.gravity_base
        );
    }
}
