//! Why a session waits for the replay's whole frame timeline before its light show is final, over the catalog: the
//! show's frame-quantized parts (laser spins, sin moves, Chroma's gradient checks, the chevrons) are set up on the frames
//! there are when the session starts; past them they run on closed forms until LightShow::extend_frames. Per replay, at
//! a switch time T (the middle of the song, at most 120 s):
//! - in order: the show set up on the frames to T + READY_AHEAD, compared with the whole show's in [T, T + 5) (must be
//!   equal) and past it; then extend_frames to every frame (must be equal);
//! - from the middle: the show set up on the frames of [T - 3, T + 5) only;
//! - the cost of LightShow::new on every frame and of extend_frames.
//! CPU only. `cargo test --release -p bsr-player --test light_frames -- --ignored --nocapture` (BSR_LIGHT_ONLY=<glb>-<category>,...)

use std::io::Read;
use std::path::Path;
use std::time::Instant;

use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_game::{LightFrame, LightOptions, LightShow, ReplayTrack};

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";
const READY_AHEAD: f32 = 5.0;

/// The largest differences between two frames of the same rig: rotation (degrees), translation (m), colors, FloatFx
/// values, and the toggles / units that differ.
#[derive(Default, Clone, Copy, Debug)]
struct Diff {
    angle: f32,
    position: f32,
    color: f32,
    fx: f32,
    toggles: usize,
}

impl Diff {
    fn max(self, o: Diff) -> Diff {
        Diff { angle: self.angle.max(o.angle), position: self.position.max(o.position), color: self.color.max(o.color), fx: self.fx.max(o.fx), toggles: self.toggles.max(o.toggles) }
    }
    fn zero(&self) -> bool {
        self.angle == 0.0 && self.position == 0.0 && self.color == 0.0 && self.fx == 0.0 && self.toggles == 0
    }
}

fn diff(a: &LightFrame, b: &LightFrame) -> Diff {
    let mut d = Diff::default();
    for (x, y) in a.transforms.iter().zip(&b.transforms) {
        if x.rotation != y.rotation {
            // the angle between the rotations, stable near 0 (2 atan2(|p - q|, |p + q|) of the unit quaternions in f64,
            // the closer sign of q)
            let p = x.rotation.as_dquat().normalize();
            let mut q = y.rotation.as_dquat().normalize();
            if p.dot(q) < 0.0 {
                q = -q;
            }
            d.angle = d.angle.max((2.0 * (p - q).length().atan2((p + q).length())).to_degrees() as f32);
        }
        d.position = d.position.max((x.translation - y.translation).abs().max_element());
    }
    let colors = |p: &[[f32; 4]], q: &[[f32; 4]]| p.iter().zip(q).flat_map(|(u, v)| u.iter().zip(v).map(|(s, t)| (s - t).abs())).fold(0.0f32, f32::max);
    d.color = colors(&a.unit_raw, &b.unit_raw).max(colors(&a.entry_raw, &b.entry_raw)).max(colors(&a.id_colors, &b.id_colors));
    d.color = d.color.max(a.units.iter().zip(&b.units).flat_map(|(u, v)| u.color.iter().zip(&v.color).map(|(s, t)| (s - t).abs())).fold(0.0, f32::max));
    d.fx = colors(&a.fx, &b.fx);
    d.toggles = a.active.iter().zip(&b.active).filter(|(x, y)| x != y).count() + a.units.iter().zip(&b.units).filter(|(u, v)| u.visible != v.visible).count();
    if (a.spawn_rotation - b.spawn_rotation).abs() > 0.0 {
        d.angle = d.angle.max((a.spawn_rotation - b.spawn_rotation).abs());
    }
    d
}

fn compare(a: &mut LightShow, b: &mut LightShow, times: impl Iterator<Item = f32>) -> Diff {
    let (mut fa, mut fb) = (LightFrame::default(), LightFrame::default());
    let mut d = Diff::default();
    for t in times {
        a.frame(t as f64, &mut fa);
        b.frame(t as f64, &mut fb);
        d = d.max(diff(&fa, &fb));
    }
    d
}

/// Song times every 1/30 s in [from, to).
fn span(from: f32, to: f32) -> impl Iterator<Item = f32> {
    let n = ((to - from) * 30.0).max(0.0) as usize;
    (0..n).map(move |k| from + k as f32 / 30.0)
}

#[test]
#[ignore]
fn light_show_on_partial_frames() {
    let Ok(text) = std::fs::read(CATALOG) else {
        eprintln!("no catalog: skipped");
        return;
    };
    let catalog: serde_json::Value = serde_json::from_slice(&text).unwrap();
    let only: Option<Vec<String>> = std::env::var("BSR_LIGHT_ONLY").ok().map(|s| s.split(',').map(str::to_string).collect());
    let envs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/envs");
    let (mut n, mut inside_bad, mut extend_bad, mut past_moved, mut window_moved) = (0, 0, 0, 0, 0);
    let mut worst_past = Diff::default();
    let mut worst_window = Diff::default();
    let mut costs: Vec<(f64, f64, String)> = Vec::new();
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
        let c = Instant::now();
        let mut whole = LightShow::new(&map, &pack, times, &options);
        let whole_ms = c.elapsed().as_secs_f64() * 1000.0;
        let end = *times.last().unwrap();
        let t = (end * 0.5).min(120.0);
        // in order: the frames to T + READY_AHEAD
        let k = times.partition_point(|&f| f <= t + READY_AHEAD);
        let mut ordered = LightShow::new(&map, &pack, &times[..k], &options);
        let inside = compare(&mut ordered, &mut whole, span(t, t + READY_AHEAD - 0.05));
        let past = compare(&mut ordered, &mut whole, span(t + READY_AHEAD + 0.05, (t + READY_AHEAD + 10.0).min(end)));
        let c = Instant::now();
        ordered.extend_frames(times);
        let extend_ms = c.elapsed().as_secs_f64() * 1000.0;
        let extended = compare(&mut ordered, &mut whole, span(0.0, end).step_by(7));
        // from the middle: [T - 3, T + 5)
        let j = times.partition_point(|&f| f < t - 3.0);
        let mut window = LightShow::new(&map, &pack, &times[j..k], &options);
        let w = compare(&mut window, &mut whole, span(t, t + READY_AHEAD - 0.05));
        n += 1;
        inside_bad += usize::from(!inside.zero());
        extend_bad += usize::from(!extended.zero());
        past_moved += usize::from(!past.zero());
        window_moved += usize::from(!w.zero());
        worst_past = worst_past.max(past);
        worst_window = worst_window.max(w);
        costs.push((whole_ms, extend_ms, key.clone()));
        eprintln!(
            "{key:24} T {t:6.1} | whole {whole_ms:7.1} ms, extend {extend_ms:6.1} ms | inside {} | past {:.3} deg {:.4} m col {:.4} fx {:.4} tog {} | extended {} | window {:.3} deg {:.4} m col {:.4} fx {:.4} tog {}",
            if inside.zero() { "equal" } else { "DIFFER" },
            past.angle,
            past.position,
            past.color,
            past.fx,
            past.toggles,
            if extended.zero() { "equal" } else { "DIFFER" },
            w.angle,
            w.position,
            w.color,
            w.fx,
            w.toggles
        );
    }
    costs.sort_by(|a, b| b.1.total_cmp(&a.1));
    eprintln!("{n} replays: inside the frames differ in {inside_bad}, extended differs in {extend_bad}; past the frames moved in {past_moved}, from the middle in {window_moved}");
    eprintln!("worst past {worst_past:?}; worst from the middle {worst_window:?}");
    eprintln!("slowest extend_frames: {:?}", &costs[..costs.len().min(8)]);
    assert_eq!((inside_bad, extend_bad), (0, 0), "a show on the frames so far must equal the whole one inside them, and extended");
}
