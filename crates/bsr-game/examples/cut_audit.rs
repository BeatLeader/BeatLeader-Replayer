//! Every good cut of recordings against the notes' boxes, one line per recording:
//! `cut_audit <folder of <hash>.zip maps> <.bsor or .tarf>...`

use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::{bsor, ta::tarf};
use bsr_game::inspect::{check_cuts, flags};
use bsr_game::{Level, Options};

fn audit(maps: &str, path: &str) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let replay = if bytes.starts_with(b"TARF") {
        tarf::parse(&bytes).map_err(|e| e.to_string())?.replay
    } else {
        bsor::decode(&bytes).map_err(|e| format!("{e:?}"))?
    };
    let hash = replay.info.hash.to_lowercase();
    let zip = std::fs::read(format!("{maps}/{hash}.zip")).map_err(|_| format!("no map {hash}"))?;
    let map = MapFiles::from_entries(read_zip(&zip).map_err(|e| format!("{e:?}"))?)
        .load(&replay.info.mode, &replay.info.difficulty)
        .map_err(|e| format!("{e:?}"))?
        .ok_or("incomplete map")?;
    let level = Level::new(&map, &replay, &Options::default());
    let report = check_cuts(&level, &replay);
    let count = |flag: u32| report.cuts.iter().filter(|c| c.flags & flag != 0).count();
    let widest = report
        .cuts
        .iter()
        .filter(|c| c.flags & flags::UNMATCHED == 0)
        .filter_map(|c| c.blade.map(|b| b.gap - b.limit))
        .fold(f32::NEG_INFINITY, f32::max);
    Ok(format!(
        "checked {} outside {} direction {} slow {} saber {} unmatched {} over {widest:.4} shift {:.4} turn {:?} spread {:.2}{}{}",
        report.measured,
        count(flags::OUTSIDE),
        count(flags::DIRECTION),
        count(flags::SLOW),
        count(flags::SABER),
        count(flags::UNMATCHED),
        report.placement.height_shift,
        report.placement.turn,
        report.placement.turn_spread,
        if report.other_sabers { " other-sabers" } else { "" },
        if report.other_places { " other-places" } else { "" },
    ))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for path in &args[1..] {
        let line = audit(&args[0], path).unwrap_or_else(|e| format!("skipped: {e}"));
        println!("{path} {line}");
    }
}
