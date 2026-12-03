//! A live recording's light show as Player::prepare runs it: set up on its first frames, then moved onto the frames
//! received (2 s ahead of the song time) by LightShow::extend_begin / extend_step / extend_finish: begun 0.75 s before
//! the song time reaches the show's last frame, built one effect per drawn frame, swapped in once built or 0.25 s before
//! that frame. At every drawn time (10 Hz) and at the end the show must equal the whole show. Also the cost of one whole
//! extension at the end of the song.
//! CPU only. `cargo test --release -p bsr-player --test live_lights -- --ignored --nocapture` (BSR_LIGHT_ONLY=<glb>-<category>,...)

use std::io::Read;
use std::path::Path;
use std::time::Instant;

use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_game::{LightFrame, LightOptions, LightShow, ReplayTrack};

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

/// The frames are equal: every rig value the page draws (Debug text: f32s print exactly).
fn same(a: &LightFrame, b: &LightFrame) -> bool {
    format!("{a:?}") == format!("{b:?}")
}

#[test]
#[ignore]
fn live_light_show_equals_whole() {
    let Ok(text) = std::fs::read(CATALOG) else {
        eprintln!("no catalog: skipped");
        return;
    };
    let catalog: serde_json::Value = serde_json::from_slice(&text).unwrap();
    let only: Option<Vec<String>> = std::env::var("BSR_LIGHT_ONLY").ok().map(|s| s.split(',').map(str::to_string).collect());
    let envs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/envs");
    let mut failures = Vec::new();
    let (mut n, mut compared, mut jobs, mut held) = (0, 0usize, 0usize, 0usize);
    let mut costs: Vec<(f64, String)> = Vec::new();
    // per replay: the slowest single step (one effect), begin and finish (ms); the jobs `must` cut short
    let mut steps: Vec<(f64, f64, f64, String)> = Vec::new();
    let mut forced = 0usize;
    for e in catalog.as_array().unwrap() {
        let s = |k: &str| e[k].as_str().unwrap_or("").to_string();
        let key = format!("{}-{}", s("glb"), s("category"));
        if only.as_ref().is_some_and(|o| !o.contains(&key)) {
            continue;
        }
        let Ok(zip) = std::fs::read(Path::new(MAPS).join(format!("{}.zip", s("hash")))) else { continue };
        let Ok(Some(map)) = MapFiles::from_entries(read_zip(&zip).unwrap()).load(&s("characteristic"), &s("difficulty")) else { continue };
        let Ok(bsor) = std::fs::read(s("replayFile")) else { continue };
        let replay = bsr_format::bsor::decode(&bsor).unwrap();
        let Ok(gz) = std::fs::read(envs.join(format!("{}.bsenv.gz", s("glb")))) else { continue };
        let mut bytes = Vec::new();
        flate2::read::GzDecoder::new(&gz[..]).read_to_end(&mut bytes).unwrap();
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let track = ReplayTrack::new(&replay);
        let times = &track.times;
        if times.len() < 100 {
            continue;
        }
        let options = LightOptions { time_scale: track.time_scale, ..LightOptions::default() };
        let mut whole = LightShow::new(&map, &pack, times, &options);
        let end = *times.last().unwrap();
        // the live session: the show on the frames of its first 2 s
        let first = times.partition_point(|&f| f <= times[0] + 2.0).max(2);
        let mut live = LightShow::new(&map, &pack, &times[..first], &options);
        let mut on = first;
        let mut job = None;
        // the slowest begin, single step (one effect) and finish of this replay (ms)
        let mut step_max = (0.0f64, 0.0f64, 0.0f64);
        let (mut fa, mut fb) = (LightFrame::default(), LightFrame::default());
        let mut k = 0u32;
        let mut bad = None;
        loop {
            let t = times[0] + k as f32 / 10.0;
            k += 1;
            if t > end {
                break;
            }
            let received = times.partition_point(|&f| f <= t + 2.0);
            let horizon = times[on - 1];
            if job.is_none() && on < received && t + 0.75 > horizon {
                let c = Instant::now();
                job = live.extend_begin(&times[..received]).map(|j| (j, received));
                step_max.0 = step_max.0.max(c.elapsed().as_secs_f64() * 1000.0);
                jobs += 1;
            }
            if let Some((j, _)) = &mut job {
                let must = t + 0.25 > horizon;
                let c = Instant::now();
                let built = live.extend_step(j, &mut || must);
                if !must {
                    step_max.1 = step_max.1.max(c.elapsed().as_secs_f64() * 1000.0);
                }
                if built || must {
                    forced += usize::from(must && !built);
                    let (j, count) = job.take().unwrap();
                    let c = Instant::now();
                    live.extend_finish(j);
                    step_max.2 = step_max.2.max(c.elapsed().as_secs_f64() * 1000.0);
                    on = count;
                }
            }
            // the page holds the song 0.25 s before the newest frame (a gap in the recording's frames): it draws no time
            // past that
            if t > times[received - 1] - 0.25 {
                held += 1;
                continue;
            }
            live.frame(t as f64, &mut fa);
            whole.frame(t as f64, &mut fb);
            compared += 1;
            if bad.is_none() && !same(&fa, &fb) {
                let (da, db) = (format!("{fa:?}"), format!("{fb:?}"));
                let at = da.bytes().zip(db.bytes()).position(|(x, y)| x != y).unwrap_or(da.len().min(db.len()));
                let from = at.saturating_sub(160);
                let i = times.partition_point(|&f| f <= t);
                eprintln!(
                    "{key} at {t:.3}: horizon {horizon:.3} (on {on} received {received}, job {}); frames around t {:?}\n  live:  …{}\n  whole: …{}",
                    job.is_some(),
                    &times[i.saturating_sub(2)..(i + 2).min(times.len())],
                    &da[from..(at + 80).min(da.len())],
                    &db[from..(at + 80).min(db.len())]
                );
                bad = Some(t);
            }
        }
        steps.push((step_max.1, step_max.0, step_max.2, key.clone()));
        // the end: every frame
        let c = Instant::now();
        live.extend_frames(times);
        costs.push((c.elapsed().as_secs_f64() * 1000.0, key.clone()));
        let mut end_bad = false;
        for t in (0..((end * 4.0) as u32)).map(|x| x as f32 / 4.0) {
            live.frame(t as f64, &mut fa);
            whole.frame(t as f64, &mut fb);
            end_bad |= !same(&fa, &fb);
        }
        if let Some(t) = bad {
            failures.push(format!("{key}: the live show differs from the whole one at {t:.1} s"));
        }
        if end_bad {
            failures.push(format!("{key}: the live show at its end differs from the whole one"));
        }
        n += 1;
    }
    costs.sort_by(|a, b| b.0.total_cmp(&a.0));
    steps.sort_by(|a, b| b.0.total_cmp(&a.0));
    eprintln!("jobs cut short by the 0.25 s lead: {forced}; slowest single steps (ms: step, begin, finish): {:?}", &steps[..steps.len().min(8)]);
    eprintln!(
        "{n} replays, {compared} live frames compared ({held} held at the edge: not drawn), {jobs} sliced extensions; slowest whole extensions (ms): {:?}",
        &costs[..costs.len().min(8)]
    );
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.join("\n"));
}
