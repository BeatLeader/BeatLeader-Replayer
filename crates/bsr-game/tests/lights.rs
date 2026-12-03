//! Light show catalog tests over the pcref web-parity catalog (D:\bsq-perf\pcref\webparity) and the packs in web\envs
//! (the game-data tools' bsr-envpack): no NaN over the song,
//! seeks equal continuous play, and comparisons with the game's freeze dumps.
//!
//! The full catalog is `#[ignore]`: `cargo test -p bsr-game --release --test lights -- --ignored --nocapture`. Without
//! the catalog or the packs on disk every test here passes vacuously.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;

use bsr_format::bsor::{self, Replay};
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::LoadedMap;
use bsr_game::lights::scheme::gamma_to_linear;
use bsr_game::lights::{LightFrame, LightOptions, LightShow, Slot};
use bsr_game::ReplayTrack;
use serde::Deserialize;

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

#[derive(Deserialize, Clone)]
#[allow(dead_code)]
struct CatalogEntry {
    env: String,
    glb: String,
    category: String,
    hash: String,
    difficulty: String,
    characteristic: String,
    #[serde(rename = "replayFile")]
    replay_file: String,
    #[serde(rename = "beatleaderScoreId")]
    score_id: u64,
    #[serde(rename = "durationSeconds")]
    duration: f64,
}

fn catalog() -> Option<Vec<CatalogEntry>> {
    let bytes = std::fs::read(CATALOG).ok()?;
    Some(serde_json::from_slice(&bytes).expect("catalog.json"))
}

fn packs_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/envs")
}

/// `<env>.bsenv`, or the gzipped `<env>.bsenv.gz`.
fn pack_bytes(env: &str) -> Option<Vec<u8>> {
    let dir = packs_dir();
    if let Ok(b) = std::fs::read(dir.join(format!("{env}.bsenv"))) {
        return Some(b);
    }
    let gz = std::fs::read(dir.join(format!("{env}.bsenv.gz"))).ok()?;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(&gz[..]).read_to_end(&mut out).ok()?;
    Some(out)
}

fn load(e: &CatalogEntry) -> Option<(LoadedMap, Replay)> {
    let data = std::fs::read(Path::new(MAPS).join(format!("{}.zip", e.hash))).ok()?;
    let files = MapFiles::from_entries(read_zip(&data).expect("zip"));
    let map = files.load(&e.characteristic, &e.difficulty).expect("map").expect("complete");
    let replay = bsor::decode(&std::fs::read(&e.replay_file).ok()?).expect("bsor");
    Some((map, replay))
}

fn finite(f: &LightFrame) -> Result<(), String> {
    let c4 = |c: &[f32; 4]| c.iter().all(|x| x.is_finite());
    if let Some(i) = f.id_colors.iter().position(|c| !c4(c)) {
        return Err(format!("id {i} {:?}", f.id_colors[i]));
    }
    if let Some(i) = f.units.iter().position(|u| !c4(&u.color)) {
        return Err(format!("unit {i} {:?}", f.units[i]));
    }
    if let Some(i) = f.transforms.iter().position(|t| !t.is_finite() || (t.rotation.length() - 1.0).abs() > 1e-3) {
        return Err(format!("transform {i} {:?}", f.transforms[i]));
    }
    if let Some(i) = f.fx.iter().position(|v| !c4(v)) {
        return Err(format!("fx {i} {:?}", f.fx[i]));
    }
    if f.dir_lights.iter().any(|s| !s.color.iter().all(|x| x.is_finite()) || !s.radius.is_finite()) {
        return Err(format!("dir lights {:?}", f.dir_lights));
    }
    if !f.probe_bake_ids.iter().chain(f.lightmap_bake_ids.iter()).all(c4) {
        return Err(format!("bake ids {:?} {:?}", f.probe_bake_ids, f.lightmap_bake_ids));
    }
    if f.background_tint.is_some_and(|t| !t.iter().all(|x| x.is_finite())) {
        return Err(format!("tint {:?}", f.background_tint));
    }
    Ok(())
}

struct Report {
    units: usize,
    transforms: usize,
    ids_set: usize,
    lit_max: usize,
    setup_ms: f64,
    frames: usize,
    us_mean: f64,
    us_max: f64,
    max_at: f64,
    seeks: usize,
}

/// One replay: the song at `hz` (finite values), then seeks in a shuffled order compared with the continuous frames.
fn check(e: &CatalogEntry, hz: f64, failures: &mut Vec<String>) -> Option<Report> {
    let (map, replay) = load(e)?;
    let bytes = pack_bytes(&e.glb)?;
    let pack = bsr_pack::Pack::read(&bytes).expect("pack");
    let track = ReplayTrack::new(&replay);
    let options = LightOptions { time_scale: track.time_scale, ..LightOptions::default() };
    let t0 = Instant::now();
    let mut show = LightShow::new(&map, &pack, &track.times, &options);
    let setup_ms = t0.elapsed().as_secs_f64() * 1e3;
    let mut seeker = LightShow::new(&map, &pack, &track.times, &options);
    let end = e.duration.max(30.0) + 2.0;
    let mut f = LightFrame::default();
    let (mut frames, mut total, mut max, mut max_at) = (0usize, 0.0f64, 0.0f64, 0.0f64);
    let mut lit_max = 0;
    let mut ids_set = 0;
    let mut keep: Vec<(f64, LightFrame)> = Vec::new();
    let mut s = -0.5f64;
    let mut k = 0u64;
    while s < end {
        let t = Instant::now();
        show.frame(s, &mut f);
        let us = t.elapsed().as_secs_f64() * 1e6;
        total += us;
        // the first frame sizes the output vectors
        if frames > 0 && us > max {
            max = us;
            max_at = s;
        }
        frames += 1;
        if let Err(err) = finite(&f) {
            failures.push(format!("{} {}: non-finite at {s:.3}: {err}", e.score_id, e.glb));
            return None;
        }
        lit_max = lit_max.max(f.id_colors.iter().filter(|c| c[3] > 0.01).count());
        ids_set = ids_set.max(f.id_set.iter().filter(|&&x| x).count());
        k += 1;
        if k.is_multiple_of(97) {
            keep.push((s, f.clone()));
        }
        s += 1.0 / hz;
    }
    // seeks in an interleaved order (far forward, back, back again ...)
    let n = keep.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| (i * 7919) % n.max(1));
    let mut g = LightFrame::default();
    for &i in &order {
        let (t, ref want) = keep[i];
        seeker.frame(t, &mut g);
        if &g != want {
            let what = if g.id_colors != want.id_colors {
                let id = (0..g.id_colors.len()).find(|&j| g.id_colors[j] != want.id_colors[j]).unwrap();
                format!("id {id}: {:?} vs {:?}", g.id_colors[id], want.id_colors[id])
            } else if g.transforms != want.transforms {
                let j = (0..g.transforms.len()).find(|&j| g.transforms[j] != want.transforms[j]).unwrap();
                format!("transform {j} {:?}: {:?} vs {:?}", seeker.rig().transforms[j], g.transforms[j], want.transforms[j])
            } else {
                "other fields".to_owned()
            };
            failures.push(format!("{} {}: seek to {t:.3} differs: {what}", e.score_id, e.glb));
            return None;
        }
    }
    let rig = show.rig();
    Some(Report {
        units: rig.units.len(),
        transforms: rig.transforms.len(),
        ids_set,
        lit_max,
        setup_ms,
        frames,
        us_mean: total / frames as f64,
        us_max: max,
        max_at,
        seeks: order.len(),
    })
}

fn run(entries: &[CatalogEntry], hz: f64) {
    let mut failures = Vec::new();
    let mut done = 0;
    let (mut worst_mean, mut worst_max, mut sum_mean) = (0.0f64, 0.0f64, 0.0f64);
    for e in entries {
        if let Some(r) = check(e, hz, &mut failures) {
            done += 1;
            sum_mean += r.us_mean;
            worst_mean = worst_mean.max(r.us_mean);
            worst_max = worst_max.max(r.us_max);
            println!(
                "{:>9} {:<17} units {:>5} transforms {:>5} ids {:>3} lit<= {:>3} setup {:>6.1} ms  {:>6} frames {:>6.1} us mean {:>7.1} max (at {:.2} s)  {} seeks",
                e.score_id, e.glb, r.units, r.transforms, r.ids_set, r.lit_max, r.setup_ms, r.frames, r.us_mean, r.us_max, r.max_at, r.seeks
            );
        }
    }
    println!("{done}/{} replays; frame mean {:.1} us (worst replay {:.1}), worst frame {:.1} us", entries.len(), sum_mean / done.max(1) as f64, worst_mean, worst_max);
    assert!(failures.is_empty(), "{} failure(s):\n{}", failures.len(), failures.join("\n"));
}

fn vanilla() -> Vec<CatalogEntry> {
    catalog().map_or(Vec::new(), |c| c.into_iter().filter(|e| e.category == "vanilla").collect())
}

/// `LightShow::from_tables` on the tables a renderer keeps (the node extras and lighting.json taken out of the nodes)
/// gives the frames `LightShow::new` gives on the whole pack, for every catalog replay.
#[test]
#[ignore]
fn split_tables_equal_whole_pack() {
    let Some(cat) = catalog() else { return };
    let mut checked = 0;
    for e in &cat {
        let Some((map, replay)) = load(e) else { continue };
        let Some(bytes) = pack_bytes(&e.glb) else { continue };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let mut taken = bsr_pack::Pack::read(&bytes).expect("pack");
        let extras: Vec<serde_json::Value> = taken.nodes.iter_mut().map(|n| std::mem::take(&mut n.extras)).collect();
        let lighting = taken.env_data["lighting"].take();
        let light_id_table = taken.env_data.get_mut("lightIdTable").map(serde_json::Value::take);
        let tables = bsr_game::lights::EnvTables { nodes: &taken.nodes, extras: Some(&extras), meshes: &taken.meshes, materials: &taken.materials, lighting: &lighting, light_id_table: light_id_table.as_ref() };
        let track = ReplayTrack::new(&replay);
        let options = LightOptions { time_scale: track.time_scale, ..LightOptions::default() };
        let mut whole = LightShow::new(&map, &pack, &track.times, &options);
        let mut split = LightShow::from_tables(&map, &tables, &track.times, &options);
        let (mut a, mut b) = (LightFrame::default(), LightFrame::default());
        for k in 0..12 {
            let t = e.duration * k as f64 / 11.0;
            whole.frame(t, &mut a);
            split.frame(t, &mut b);
            assert!(a == b, "{} {}: frames differ at {t:.2}", e.score_id, e.glb);
        }
        checked += 1;
    }
    println!("{checked} replays: split tables = whole pack");
}

/// The light show set up in the smallest steps (`LightShowSetup::step` with `more` always false) on the split tables
/// gives the frames `LightShow::new` gives on the whole pack, for every catalog replay.
#[test]
#[ignore]
fn sliced_setup_equals_whole() {
    let Some(cat) = catalog() else { return };
    let (mut checked, mut max_steps) = (0, 0);
    for e in &cat {
        let Some((map, replay)) = load(e) else { continue };
        let Some(bytes) = pack_bytes(&e.glb) else { continue };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let mut taken = bsr_pack::Pack::read(&bytes).expect("pack");
        let extras: Vec<serde_json::Value> = taken.nodes.iter_mut().map(|n| std::mem::take(&mut n.extras)).collect();
        let lighting = taken.env_data["lighting"].take();
        let light_id_table = taken.env_data.get_mut("lightIdTable").map(serde_json::Value::take);
        let tables = bsr_game::lights::EnvTables { nodes: &taken.nodes, extras: Some(&extras), meshes: &taken.meshes, materials: &taken.materials, lighting: &lighting, light_id_table: light_id_table.as_ref() };
        let track = ReplayTrack::new(&replay);
        let options = LightOptions { time_scale: track.time_scale, ..LightOptions::default() };
        let mut whole = LightShow::new(&map, &pack, &track.times, &options);
        let mut setup = bsr_game::LightShowSetup::new(&map, &track.times, &options);
        let mut steps = 1;
        while !setup.step(&map, &tables, &mut || false) {
            steps += 1;
        }
        max_steps = max_steps.max(steps);
        let mut sliced = setup.finish();
        let (mut a, mut b) = (LightFrame::default(), LightFrame::default());
        for k in 0..12 {
            let t = e.duration * k as f64 / 11.0;
            whole.frame(t, &mut a);
            sliced.frame(t, &mut b);
            assert!(a == b, "{} {}: frames differ at {t:.2} ({steps} steps)", e.score_id, e.glb);
        }
        checked += 1;
    }
    println!("{checked} replays: sliced setup = whole (up to {max_steps} steps)");
}

const CMP: &str = r"D:\bsq-perf\pcref\webparity\cmp";

/// Played-through (no Rewind) vanilla captures with freeze dumps.
const PCREF_RUNS: &[&str] = &[
    "bigmirror-vanilla-20261029-091858",
    "p18-billie-vanilla-plain-20261104-021414",
    "p18-queen-vanilla-plain-20261104-023413",
    "p18-thesecond-vanilla-plain-20261104-063329",
    "p18-lattice-vanilla-plain-20261104-064300",
    "p18-linkinpark2-vanilla-src-20261104-083534",
    "l11-o-kaleidoscope-vanilla-20261101-212148",
    "l11-o-skrillex-vanilla-20261101-212357",
    "l11-o-nice-vanilla-20261101-212607",
    "l11-o-gaga-vanilla-20261101-215411",
    "l11-o-glassdesert-vanilla-20261101-224713",
    "w8-tf-vanilla-order-20261101-053521",
    "m9-britney-vanilla-fog-20261101-130514",
    "p17-pyro-vanilla-fire-20261102-045735",
];

/// Older captures that dumped the bake-id globals; reported, not asserted (they may be rewound).
const PCREF_VEC_RUNS: &[(&str, &str)] = &[
    ("hmc-h2v-vec-20261020-005139", "halloween2"),
    ("linkinpark2-vanilla-20261018-124913", "linkinpark2"),
    ("lm-gamevec-interscope-vanilla-20261018-230022", "interscope"),
    ("lm-gamevec-linkinpark-vanilla-20261018-225602", "linkinpark"),
];

fn c4(v: &serde_json::Value) -> [f32; 4] {
    let f = |i: usize| v[i].as_f64().unwrap_or(0.0) as f32;
    [f(0), f(1), f(2), f(3)]
}

/// LightWithIdManager colors, the directional lights and the ring z of every freeze dump of a run, evaluated at the
/// crossing frame with the run's own frames: prints the differences, asserts loose bounds.
#[test]
fn pcref_light_dumps() {
    let Some(cat) = catalog() else { return };
    let mut totals = (0usize, 0usize, 0usize);
    let mut worst = 0.0f32;
    let runs = PCREF_RUNS.iter().map(|d| (*d, None)).chain(PCREF_VEC_RUNS.iter().map(|(d, e)| (*d, Some(*e))));
    for (dir, env) in runs {
        let probe = Path::new(CMP).join(dir).join("probe");
        if !probe.is_dir() {
            continue;
        }
        let steps = std::fs::read(probe.join("fixedsteps.json")).ok();
        let asserted = env.is_none();
        let Some(e) = cat.iter().find(|e| e.category == "vanilla" && env.map_or(dir.split('-').any(|p| p == e.glb), |g| g == e.glb)) else { continue };
        let Some((map, replay)) = load(e) else { continue };
        let Some(bytes) = pack_bytes(&e.glb) else { continue };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        // the run's own frames; without them (older runs) the replay's
        let frames: Vec<f32> = steps.map_or(Vec::new(), |b| {
            let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
            v["frames"].as_array().unwrap().iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect()
        });
        let track = ReplayTrack::new(&replay);
        let options = LightOptions { frame_times: (!frames.is_empty()).then(|| frames.clone()), time_scale: track.time_scale, ..LightOptions::default() };
        let mut show = LightShow::new(&map, &pack, &track.times, &options);
        let mut f = LightFrame::default();
        let mut dumps: Vec<_> = std::fs::read_dir(&probe).unwrap().flatten().filter(|d| {
            let n = d.file_name().to_string_lossy().to_string();
            n.starts_with("freeze-") && n.ends_with(".json")
        }).collect();
        dumps.sort_by_key(|d| d.file_name());
        for d in dumps {
            let v: serde_json::Value = serde_json::from_slice(&std::fs::read(d.path()).unwrap()).unwrap();
            let t: f32 = v["songTime"].as_str().and_then(|s| s.parse().ok()).unwrap();
            // the crossing frame: the first frame whose song time reaches the capture
            let frames = if frames.is_empty() { &track.times } else { &frames };
            let tc = frames.iter().copied().filter(|&x| x >= t - 1e-6).fold(f32::INFINITY, f32::min).min(t + 0.1);
            show.frame(tc as f64, &mut f);
            let (mut n, mut bad, mut max) = (0usize, 0usize, 0.0f32);
            let mut start_state = 0usize;
            let mut worst_id = (0i64, [0.0f32; 4], [0.0f32; 4]);
            for m in v["lightIds"].as_array().into_iter().flatten() {
                for id in m["ids"].as_array().into_iter().flatten() {
                    let i = id["id"].as_i64().unwrap();
                    if id["color"].is_null() || !(0..=550).contains(&i) {
                        continue;
                    }
                    let game = c4(&id["color"]);
                    let ours = f.id_colors[i as usize];
                    // still in the effect's constructor state (set at Start, never since)
                    if f.id_set[i as usize] && f.id_changed_at[i as usize] == f32::NEG_INFINITY && game[..3].iter().any(|&x| x != 0.0) {
                        start_state += 1;
                    }
                    let dd = (0..4).map(|k| (game[k] - ours[k]).abs()).fold(0.0f32, f32::max);
                    n += 1;
                    if dd > 2e-3 {
                        bad += 1;
                    }
                    if dd > max {
                        max = dd;
                        worst_id = (i, game, ours);
                    }
                }
            }
            // directional lights: (color * intensity).linear, matched as a multiset (paths repeat)
            let mut game_dir: Vec<[f32; 3]> = v["components"]["DirectionalLight"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|c| c["active"].as_bool() == Some(true) && c["enabled"].as_bool() != Some(false))
                .map(|c| {
                    let col = c4(&c["fields"]["color"]);
                    let it = c["fields"]["intensity"].as_f64().unwrap_or(0.0) as f32;
                    [gamma_to_linear(col[0] * it), gamma_to_linear(col[1] * it), gamma_to_linear(col[2] * it)]
                })
                .collect();
            let mut ours_dir: Vec<[f32; 3]> = f.dir_lights.iter().filter(|s| s.light >= 0).map(|s| s.color).collect();
            let key = |c: &[f32; 3]| (c[0] + c[1] * 3.0 + c[2] * 9.0) as f64;
            game_dir.sort_by(|a, b| key(a).total_cmp(&key(b)));
            ours_dir.sort_by(|a, b| key(a).total_cmp(&key(b)));
            let dir_max = if game_dir.len() == ours_dir.len() {
                game_dir.iter().zip(&ours_dir).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0f32, f32::max)).fold(0.0f32, f32::max)
            } else {
                f32::NAN
            };
            // ring z as sorted sets (the clones share a path); scene rings (no manager) by their path
            let rings: Vec<&serde_json::Value> = v["components"]["TrackLaneRing"].as_array().into_iter().flatten().collect();
            let mut game_z: Vec<f32> = rings.iter().map(|c| c["localPosition"][2].as_f64().unwrap() as f32).collect();
            let rig = show.rig();
            let mut ours_z: Vec<f32> = rig.transforms.iter().enumerate().filter(|(_, r)| r.instance != 0 && rig.instances[r.instance as usize - 1].template == r.node).map(|(i, _)| f.transforms[i].translation.z).collect();
            let scene_paths: Vec<String> = rings.iter().filter_map(|c| c["path"].as_str()).filter(|p| !p.starts_with("GameCore:")).map(|p| p.split_once(':').map_or(p, |x| x.1).to_owned()).collect();
            if !scene_paths.is_empty() {
                let path_of = |mut i: u32| {
                    let mut parts = Vec::new();
                    loop {
                        parts.push(pack.nodes[i as usize].name.clone());
                        match pack.nodes[i as usize].parent {
                            Some(p) => i = p,
                            None => break,
                        }
                    }
                    parts.reverse();
                    parts.join("/")
                };
                for i in 0..pack.nodes.len() as u32 {
                    if scene_paths.contains(&path_of(i)) {
                        let k = rig.transforms.iter().position(|r| *r == bsr_game::NodeRef::scene(i));
                        ours_z.push(k.map_or(pack.nodes[i as usize].translation[2], |k| f.transforms[k].translation.z));
                    }
                }
            }
            // tube world poses of scene nodes no random-driven effect moves; each dumped tube against the nearest of its
            // path's nodes
            let tube_pose = {
                let n = pack.nodes.len();
                let mut local: Vec<bsr_game::Trs> = pack
                    .nodes
                    .iter()
                    .map(|p| bsr_game::Trs { translation: glam::Vec3::from_array(p.translation), rotation: glam::Quat::from_array(p.rotation), scale: glam::Vec3::from_array(p.scale) })
                    .collect();
                for (k, r) in rig.transforms.iter().enumerate() {
                    if r.instance == 0 {
                        local[r.node as usize] = f.transforms[k];
                    }
                }
                let mut world: Vec<Option<bsr_game::Trs>> = vec![None; n];
                let mut random = vec![false; n];
                let mut names: Vec<String> = vec![String::new(); n];
                fn walk(i: usize, pack: &bsr_pack::Pack, local: &[bsr_game::Trs], world: &mut [Option<bsr_game::Trs>], random: &mut [bool], names: &mut [String], parent: Option<(bsr_game::Trs, bool, String)>) {
                    let node = &pack.nodes[i];
                    // drivers that are not a function of the map: IRandom stand-ins and the audio spectrogram
                    let spun = ["laserRot", "sinMove", "spec", "specRow"].iter().any(|k| !node.extras[*k].is_null());
                    let (w, r, p) = match parent {
                        Some((pw, pr, pp)) => (pw.then(&local[i]), pr || spun, format!("{pp}/{}", node.name)),
                        None => (local[i], spun, node.name.clone()),
                    };
                    world[i] = Some(w);
                    random[i] = r;
                    names[i] = p.clone();
                    for &c in &node.children {
                        walk(c as usize, pack, local, world, random, names, Some((w, r, p.clone())));
                    }
                }
                for i in 0..n {
                    if pack.nodes[i].parent.is_none() {
                        walk(i, &pack, &local, &mut world, &mut random, &mut names, None);
                    }
                }
                let (mut cnt, mut pmax, mut amax) = (0usize, 0.0f32, 0.0f32);
                let mut worst_path = String::new();
                for c in v["components"]["TubeBloomPrePassLight"].as_array().into_iter().flatten() {
                    let Some(path) = c["path"].as_str().filter(|p| !p.starts_with("GameCore:")).map(|p| p.split_once(':').map_or(p, |x| x.1)) else { continue };
                    let gp = glam::Vec3::new(c["position"][0].as_f64().unwrap() as f32, c["position"][1].as_f64().unwrap() as f32, c["position"][2].as_f64().unwrap() as f32);
                    let e = &c["euler"];
                    let gq = bsr_game::umath::euler_deg(e[0].as_f64().unwrap() as f32, e[1].as_f64().unwrap() as f32, e[2].as_f64().unwrap() as f32);
                    let best = (0..n)
                        .filter(|&i| names[i] == path && !random[i])
                        .map(|i| {
                            let w = world[i].unwrap();
                            (w.translation.distance(gp), (2.0 * w.rotation.normalize().dot(gq).abs().min(1.0).acos()).to_degrees())
                        })
                        // nearest by position; among co-located candidates (cube rows parked on one spot) the best rotation
                        .min_by(|a, b| if (a.0 - b.0).abs() < 1e-3 { a.1.total_cmp(&b.1) } else { a.0.total_cmp(&b.0) });
                    if let Some((dp, da)) = best {
                        cnt += 1;
                        if dp > pmax || da > amax.max(1.0) {
                            worst_path = format!("{path} game {gp:?}");
                        }
                        pmax = pmax.max(dp);
                        amax = amax.max(da);
                    }
                }
                (cnt, pmax, amax, worst_path)
            };
            println!("{:>46} tubes {} world pose max {:.4} m {:.3} deg {}", "", tube_pose.0, tube_pose.1, tube_pose.2, tube_pose.3);

            game_z.sort_by(f32::total_cmp);
            ours_z.sort_by(f32::total_cmp);
            let ring_max = if game_z.len() == ours_z.len() { game_z.iter().zip(&ours_z).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max) } else { f32::NAN };
            println!(
                "{dir:<46} t {tc:>8.3}: ids {n:>4} ({start_state} at their Start color), {bad:>3} off > 2e-3, max {max:.4} (id {} game {:?} ours {:?}); dir lights {}/{} max {:.4}; rings {}/{} z max {:.4}",
                worst_id.0, worst_id.1, worst_id.2, ours_dir.len(), game_dir.len(), dir_max, ours_z.len(), game_z.len(), ring_max
            );
            // bake-id globals, when dumped
            let mut bake = (0usize, 0.0f32);
            for g in v["globalTextures"].as_array().into_iter().flatten() {
                let name = g["name"].as_str().unwrap_or("");
                let (ours, letter) = if let Some(l) = name.strip_prefix("vec:_LightProbeLightBakeId") {
                    (&f.probe_bake_ids, l)
                } else if let Some(l) = name.strip_prefix("vec:_LightmapLightBakeId") {
                    (&f.lightmap_bake_ids, l)
                } else {
                    continue;
                };
                let k = (letter.as_bytes()[0] - b'A') as usize;
                let game = c4(&g["vector"]);
                // the lightmap weights' w is unused (rgb only)
                let n = if name.contains("Lightmap") { 3 } else { 4 };
                let dd = (0..n).map(|i| (game[i] - ours[k][i]).abs() / game[i].abs().max(1.0)).fold(0.0f32, f32::max);
                bake.0 += 1;
                bake.1 = bake.1.max(dd);
            }
            if bake.0 > 0 {
                println!("{:>46} bake ids {} max rel {:.5}", "", bake.0, bake.1);
            }
            if !asserted {
                continue;
            }
            totals.0 += n;
            totals.1 += bad;
            totals.2 += 1;
            worst = worst.max(max);
            // known gaps: pyro's FireEffect light ids (and the directional lights mixing them); kaleidoscope 6.0 is
            // mid-zoom (rings move ~2.5 m per fixed step; the step phase is per session)
            let known = |names: &[&str]| names.iter().any(|n| dir.contains(n));
            if !known(&["pyro"]) {
                assert!(bad == 0, "{dir} {tc}: {bad} light ids off");
                assert!(dir_max < 1e-3, "{dir} {tc}: directional lights {dir_max}");
            }
            if !known(&["kaleidoscope"]) {
                assert!(ring_max.is_nan() || ring_max < 1e-3, "{dir} {tc}: ring z {ring_max}");
            }
            assert!(tube_pose.1 < 1e-3 && tube_pose.2 < 0.1, "{dir} {tc}: tube poses {} m {} deg {}", tube_pose.1, tube_pose.2, tube_pose.3);
        }
    }
    println!("{} dumps: {} light ids compared, {} off by more than 2e-3, worst {:.4}", totals.2, totals.0, totals.1, worst);
}

/// 90 / 360 against the game's freeze dumps: EnvironmentSpawnRotation (`_prevRotation` / `_currentRotation` blended by
/// the interpolation factor, when dumped) and FlyingGameHUDRotation on LightWrapper2 (its DirectionalLights' world
/// euler y minus their local euler y).
#[test]
fn pcref_spawn_rotation() {
    let Some(cat) = catalog() else { return };
    let runs = [("w6-gd-c-spawnrot-game-20261101-042205", "chroma"), ("l11-o-glassdesert-vanilla-20261101-224713", "vanilla"), ("glassdesert-vanilla-20261029-013618", "vanilla")];
    let wrap = |a: f32| (a + 540.0).rem_euclid(360.0) - 180.0;
    let mut compared = 0;
    for (dir, category) in runs {
        let probe = Path::new(CMP).join(dir).join("probe");
        let Ok(steps) = std::fs::read(probe.join("fixedsteps.json")) else { continue };
        let Some(e) = cat.iter().find(|e| e.glb == "glassdesert" && e.category == category) else { continue };
        let Some((map, replay)) = load(e) else { continue };
        let Some(bytes) = pack_bytes(&e.glb) else { continue };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let v: serde_json::Value = serde_json::from_slice(&steps).unwrap();
        let frames: Vec<f32> = v["frames"].as_array().unwrap().iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect();
        let track = ReplayTrack::new(&replay);
        let level = bsr_game::Level::new(&map, &replay, &bsr_game::Options::default());
        let options = LightOptions { frame_times: Some(frames.clone()), time_scale: track.time_scale, ..LightOptions::default() };
        let mut show = LightShow::new(&map, &pack, &track.times, &options);
        show.set_level(&level);
        let hud = show.rig().transforms.iter().position(|r| r.instance == 0 && pack.nodes[r.node as usize].name == "LightWrapper2").expect("LightWrapper2 driven");
        let mut f = LightFrame::default();
        let mut dumps: Vec<PathBuf> = std::fs::read_dir(&probe).unwrap().flatten().map(|d| d.path()).filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("freeze-")).collect();
        dumps.sort();
        for d in dumps {
            let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&d).unwrap()).unwrap();
            let t: f32 = v["songTime"].as_str().and_then(|s| s.parse().ok()).or_else(|| v["songTime"].as_f64().map(|x| x as f32)).unwrap();
            let tc = frames.iter().copied().filter(|&x| x >= t - 1e-6).fold(f32::INFINITY, f32::min).min(t + 0.1);
            show.frame(tc as f64, &mut f);
            let ours_yaw = f.transforms[hud].rotation.to_euler(glam::EulerRot::YXZ).0.to_degrees();
            let game_yaw = v["components"]["DirectionalLight"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|c| c["path"].as_str().is_some_and(|p| p.contains("LightWrapper2")))
                .map(|c| c["euler"][1].as_f64().unwrap() as f32 - c["localEuler"][1].as_f64().unwrap() as f32);
            let game_env = v["components"]["EnvironmentSpawnRotation"].as_array().and_then(|a| a.first()).map(|c| {
                let fl = &c["fields"];
                let (prev, cur) = (fl["_prevRotation"].as_f64().unwrap() as f32, fl["_currentRotation"].as_f64().unwrap() as f32);
                let k = v["timeHelper"][0]["interpolationFactor"].as_f64().unwrap_or(1.0) as f32;
                prev + (cur - prev) * k
            });
            println!("{dir:<46} t {tc:>8.3}: hud yaw ours {ours_yaw:.3} game {game_yaw:?}; spawn rotation ours {:.4} game {game_env:?}", f.spawn_rotation);
            if let Some(g) = game_yaw {
                assert!(wrap(ours_yaw - g).abs() < 0.5, "{dir} {tc}: hud yaw {ours_yaw} vs {g}");
                compared += 1;
            }
            if let Some(g) = game_env {
                assert!((f.spawn_rotation - g).abs() < 0.5, "{dir} {tc}: spawn rotation {} vs {g}", f.spawn_rotation);
            }
        }
    }
    println!("{compared} hud yaws compared");
}

/// A few environments of each kind (v2 rings + lasers, v3 groups, v2 extras), at 30 Hz.
#[test]
fn vanilla_smoke() {
    let pick = ["bigmirror", "billie", "weave", "timbaland", "skrillex"];
    let entries: Vec<CatalogEntry> = vanilla().into_iter().filter(|e| pick.contains(&e.glb.as_str())).collect();
    run(&entries, 30.0);
}

/// Every vanilla replay of the catalog at 60 Hz.
#[test]
#[ignore]
fn vanilla_catalog() {
    run(&vanilla(), 60.0);
}

fn modded() -> Vec<CatalogEntry> {
    catalog().map_or(Vec::new(), |c| c.into_iter().filter(|e| e.category != "vanilla").collect())
}

/// Chroma light switches on a few maps (targeted lightIDs, gradients, v2 legacy colors), at 30 Hz.
#[test]
fn chroma_smoke() {
    let pick = [("billie", "chroma"), ("bigmirror", "chroma"), ("thefirst", "noodle"), ("monstercat", "chroma")];
    let entries: Vec<CatalogEntry> = modded().into_iter().filter(|e| pick.iter().any(|(g, c)| e.glb == *g && e.category == *c)).collect();
    run(&entries, 30.0);
}

/// Every Chroma / Noodle replay of the catalog at 60 Hz.
#[test]
#[ignore]
fn chroma_catalog() {
    run(&modded(), 60.0);
}

/// The latest played-through capture (2026-10-29 or later, with the run's frames) of a modded catalog entry.
fn chroma_run(e: &CatalogEntry) -> Option<PathBuf> {
    let mut best: Option<(String, PathBuf)> = None;
    for d in std::fs::read_dir(CMP).ok()?.flatten() {
        let name = d.file_name().to_string_lossy().to_string();
        let rest = name.strip_prefix("l11-o-").unwrap_or(&name);
        let Some(stamp) = rest.strip_prefix(&format!("{}-{}-", e.glb, e.category)) else { continue };
        if stamp.len() != 15 || !stamp.as_bytes()[..8].iter().all(u8::is_ascii_digit) || &stamp[..8] < "20261029" {
            continue;
        }
        if !d.path().join("probe").join("fixedsteps.json").is_file() {
            continue;
        }
        if best.as_ref().is_none_or(|b| stamp > b.0.as_str()) {
            best = Some((stamp.to_owned(), d.path()));
        }
    }
    best.map(|b| b.1)
}

/// Chroma's per-light colors against the game: every light of LightWithIdManager._lights (the last ColorWasSet color)
/// at each freeze dump against the slot's received color. Slot order is checked by class. Reported, not asserted.
#[test]
#[ignore]
fn pcref_chroma_light_dumps() {
    let entries = modded();
    // CHROMA_DEBUG=<run substring>[:id,id..] prints every compared light of those dumps.
    let debug: Option<(String, Vec<i64>)> = std::env::var("CHROMA_DEBUG").ok().map(|v| {
        let (r, ids) = v.split_once(':').unwrap_or((v.as_str(), ""));
        (r.to_owned(), ids.split(',').filter_map(|x| x.parse().ok()).collect())
    });
    let (mut all_n, mut all_bad, mut runs) = (0usize, 0usize, 0usize);
    for e in &entries {
        let Some(dir) = chroma_run(e) else { continue };
        let probe = dir.join("probe");
        let Some((map, replay)) = load(e) else { continue };
        let Some(bytes) = pack_bytes(&e.glb) else { continue };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(probe.join("fixedsteps.json")).unwrap()).unwrap();
        let frames: Vec<f32> = v["frames"].as_array().unwrap().iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect();
        let track = ReplayTrack::new(&replay);
        let options = LightOptions { frame_times: Some(frames.clone()), time_scale: track.time_scale, ..LightOptions::default() };
        let mut show = LightShow::new(&map, &pack, &track.times, &options);
        let mut f = LightFrame::default();
        let mut dumps: Vec<_> = std::fs::read_dir(&probe).unwrap().flatten().map(|d| d.path()).filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy().to_string();
            n.starts_with("freeze-") && n.ends_with(".json")
        }).collect();
        dumps.sort();
        runs += 1;
        for d in dumps {
            let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&d).unwrap()).unwrap();
            let t: f32 = v["songTime"].as_str().and_then(|s| s.parse().ok()).or_else(|| v["songTime"].as_f64().map(|x| x as f32)).unwrap();
            let tc = frames.iter().copied().filter(|&x| x >= t - 1e-6).fold(f32::INFINITY, f32::min).min(t + 0.1);
            show.frame(tc as f64, &mut f);
            if debug.as_ref().is_some_and(|(r, _)| dir.to_string_lossy().contains(r.as_str())) {
                println!("  boost {} at {tc}", f.boost);
            }
            let rig = show.rig();
            let (mut n, mut bad, mut order_bad, mut extra, mut inactive, mut max) = (0usize, 0usize, 0usize, 0usize, 0usize, 0.0f32);
            let mut worst = String::new();
            for m in v["lightIds"].as_array().into_iter().flatten() {
                for id in m["ids"].as_array().into_iter().flatten() {
                    let i = id["id"].as_i64().unwrap();
                    if !(0..=550).contains(&i) {
                        continue;
                    }
                    let slots = &rig.id_slots[i as usize];
                    let n_game = id["lights"].as_array().map_or(0, |a| a.len());
                    if n_game != slots.len() && debug.as_ref().is_some_and(|(r, ids)| dir.to_string_lossy().contains(r.as_str()) && (ids.is_empty() || ids.contains(&i))) {
                        println!("  id {i}: game {n_game} lights, ours {} slots", slots.len());
                        for (k, l) in id["lights"].as_array().into_iter().flatten().enumerate().skip(slots.len()) {
                            println!("    game-only {i}[{k}] {} {} active {:?}", l["type"].as_str().unwrap_or("?"), l["path"].as_str().unwrap_or(""), l["active"]);
                        }
                        for (k, s) in slots.iter().enumerate().skip(n_game) {
                            let what = match s {
                                Slot::Unit(u) => format!("{} reg {:?} target {:?}", rig.units[*u as usize].class, rig.units[*u as usize].reg, rig.units[*u as usize].target),
                                Slot::Entry(e) => format!("{:?}", rig.entries[*e as usize]),
                                Slot::Empty => "(empty)".into(),
                            };
                            println!("    ours-only {i}[{k}] {what}");
                        }
                    }
                    for (k, l) in id["lights"].as_array().into_iter().flatten().enumerate() {
                        let Some(slot) = slots.get(k) else {
                            extra += 1;
                            continue;
                        };
                        let ty = l["type"].as_str().unwrap_or("");
                        let kind_ok = match slot {
                            Slot::Unit(u) => {
                                let class = rig.units[*u as usize].class.as_str();
                                // a ColorArrayLightWithIds slot dumps as its entry class
                                class == ty || (ty == "SpriteArrayLightWithId" && class.starts_with("Sprite")) || (ty == "ColorArrayLightWithId" && class == "ColorArrayLightWithIds")
                            }
                            Slot::Entry(_) => ty == "LightIntensitiesWithId",
                            Slot::Empty => ty.is_empty(),
                        };
                        if !kind_ok {
                            order_bad += 1;
                        }
                        if l["last"].is_null() {
                            continue;
                        }
                        // an inactive light stops receiving colors and draws nothing
                        if l["active"].as_bool() == Some(false) {
                            inactive += 1;
                            continue;
                        }
                        let game = c4(&l["last"]);
                        let ours = match slot {
                            Slot::Unit(u) => f.unit_raw[*u as usize],
                            Slot::Entry(e) => f.entry_raw[*e as usize],
                            Slot::Empty => f.id_colors[i as usize],
                        };
                        let dd = (0..4).map(|c| (game[c] - ours[c]).abs()).fold(0.0f32, f32::max);
                        if debug.as_ref().is_some_and(|(r, ids)| dir.to_string_lossy().contains(r.as_str()) && (ids.is_empty() || ids.contains(&i))) {
                            let (class, reg) = match slot {
                                Slot::Unit(u) => (format!("{} {:?}", rig.units[*u as usize].class, rig.units[*u as usize].target), rig.units[*u as usize].reg),
                                Slot::Entry(e) => (format!("entry {} of", rig.entries[*e as usize].index), Some(rig.entries[*e as usize].reg)),
                                Slot::Empty => ("(empty)".to_owned(), None),
                            };
                            println!("  id {i}[{k}] {ty} ours {class} reg {reg:?} {} game {game:?} ours {ours:?} {}", l["path"].as_str().unwrap_or(""), if dd > 2e-3 { "OFF" } else { "" });
                        }
                        n += 1;
                        if dd > 2e-3 {
                            bad += 1;
                        }
                        if dd > max {
                            max = dd;
                            worst = format!("id {i}[{k}] {ty} game {game:?} ours {ours:?}");
                        }
                    }
                }
            }
            all_n += n;
            all_bad += bad;
            // the ring clones' z as sorted sets (Chroma's step overrides are deterministic)
            let mut game_z: Vec<f32> = v["components"]["TrackLaneRing"].as_array().into_iter().flatten().filter(|c| c["path"].as_str().is_some_and(|p| p.contains("(Clone)"))).map(|c| c["localPosition"][2].as_f64().unwrap() as f32).collect();
            let mut ours_z: Vec<f32> = rig.transforms.iter().enumerate().filter(|(_, r)| r.instance != 0 && rig.instances[r.instance as usize - 1].template == r.node).map(|(i, _)| f.transforms[i].translation.z).collect();
            game_z.sort_by(f32::total_cmp);
            ours_z.sort_by(f32::total_cmp);
            let ring = if game_z.len() == ours_z.len() && !game_z.is_empty() {
                format!("rings {} z max {:.4}", game_z.len(), game_z.iter().zip(&ours_z).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max))
            } else if game_z.is_empty() {
                String::new()
            } else {
                format!("rings {}/{}", ours_z.len(), game_z.len())
            };
            println!(
                "{:<46} t {tc:>8.3}: lights {n:>4}, {bad:>4} off > 2e-3, class order off {order_bad}, extra {extra}, inactive {inactive}, max {max:.4} {ring} {worst}",
                dir.file_name().unwrap().to_string_lossy()
            );
        }
    }
    println!("{runs} runs: {all_n} lights compared, {all_bad} off by more than 2e-3");
}

/// A show set up on the first part of the replay's frames and extended to all of them gives the frames of a show set up
/// on the whole timeline; prints the setup and extension costs.
#[test]
fn extend_frames_equals_rebuild() {
    let pick = [("grid", "vanilla"), ("billie", "vanilla"), ("weave", "vanilla"), ("bigmirror", "chroma"), ("thefirst", "noodle"), ("timbaland", "chroma")];
    let entries: Vec<CatalogEntry> = catalog().map_or(Vec::new(), |c| c.into_iter().filter(|e| pick.iter().any(|(g, k)| e.glb == *g && e.category == *k)).collect());
    for e in &entries {
        let Some((map, replay)) = load(e) else { continue };
        let Some(bytes) = pack_bytes(&e.glb) else { continue };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let track = ReplayTrack::new(&replay);
        let options = LightOptions { time_scale: track.time_scale, ..LightOptions::default() };
        let t0 = Instant::now();
        let mut full = LightShow::new(&map, &pack, &track.times, &options);
        let setup = t0.elapsed().as_secs_f64() * 1e3;
        let head = &track.times[..track.times.len() / 3];
        let mut grown = LightShow::new(&map, &pack, head, &options);
        let t1 = Instant::now();
        grown.extend_frames(&track.times);
        let extend = t1.elapsed().as_secs_f64() * 1e3;
        let (mut a, mut b) = (LightFrame::default(), LightFrame::default());
        let end = e.duration.max(30.0);
        let mut s = 0.0;
        while s < end {
            full.frame(s, &mut a);
            grown.frame(s, &mut b);
            assert!(a == b, "{} {}: extended show differs at {s:.3}", e.score_id, e.glb);
            s += 0.37;
        }
        println!("{:<10} {:<8} setup {setup:>7.1} ms, extend_frames {extend:>6.1} ms", e.glb, e.category);
    }
}

/// The game run of a probe cmp folder (`<label>-<date>-<time>`): `runs\<date>-<time>-wp-<label>`, started within a few
/// seconds of it.
fn game_run_of(cmp: &Path) -> Option<PathBuf> {
    let name = cmp.file_name()?.to_string_lossy().to_string();
    let (rest, time) = name.rsplit_once('-')?;
    let (label, date) = rest.rsplit_once('-')?;
    let secs = |hms: &str| -> Option<i64> {
        let v: i64 = hms.parse().ok()?;
        Some(v / 10000 * 3600 + v / 100 % 100 * 60 + v % 100)
    };
    let t0 = secs(time)?;
    let runs = Path::new(CMP).parent()?.parent()?.join("runs");
    std::fs::read_dir(&runs).ok()?.flatten().map(|d| d.path()).find(|p| {
        let n = p.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string());
        let mut parts = n.splitn(4, '-');
        matches!((parts.next(), parts.next(), parts.next(), parts.next()), (Some(d), Some(t), Some("wp"), Some(l)) if d == date && l == label && secs(t).is_some_and(|t| (t - t0).abs() <= 5))
    })
}

/// The entries Chroma's DelayedStart logged in bsipa.log as finding nothing, as (method, id).
fn game_lookup_failures(run: &Path) -> Option<Vec<(String, String)>> {
    let log = std::fs::read_to_string(run.join("bsipa.log")).ok()?;
    let mut out = Vec::new();
    for l in log.lines() {
        let Some(rest) = l.split_once("InvalidOperationException: ID [\"").map(|x| x.1) else { continue };
        let Some((id, rest)) = rest.rsplit_once("\"] using method [") else { continue };
        let Some(method) = rest.strip_suffix("] found nothing.") else { continue };
        out.push((method.to_owned(), id.to_owned()));
    }
    Some(out)
}

/// The catalog maps whose Chroma `duplicate`s copy ring managers with their rings: the copied managers, the copied
/// rings' light units, and finite ring poses over the song. `RING_COPIES_ZIP=<zip>;<characteristic>;<difficulty>;<env>`
/// adds one map.
#[test]
#[ignore]
fn ring_copies_catalog() {
    let mut maps: Vec<(String, LoadedMap, String)> = Vec::new();
    for e in &modded() {
        if let Some((map, _)) = load(e) {
            maps.push((format!("{} {} {}", e.glb, e.category, e.score_id), map, e.glb.clone()));
        }
    }
    if let Ok(spec) = std::env::var("RING_COPIES_ZIP") {
        let p: Vec<&str> = spec.split(';').collect();
        let files = MapFiles::from_entries(read_zip(&std::fs::read(p[0]).expect("zip")).expect("zip"));
        maps.push((format!("{} (RING_COPIES_ZIP)", p[3]), files.load(p[1], p[2]).expect("map").expect("complete"), p[3].to_string()));
    }
    let (mut with, mut scanned, mut failures) = (0, 0, Vec::new());
    for (name, map, glb) in &maps {
        let Some(bytes) = pack_bytes(glb) else { continue };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let frames: Vec<f32> = (0..(map_end(map) * 30.0) as usize).map(|i| i as f32 / 30.0).collect();
        let mut show = LightShow::new(map, &pack, &frames, &LightOptions::default());
        let rig = show.rig().clone();
        scanned += 1;
        let copied: Vec<usize> = (0..rig.instances.len()).filter(|&k| rig.instances[k].parent_instance != 0 && rig.instances[k].manager != u32::MAX).collect();
        let dups = rig.instances.iter().filter(|i| i.manager == u32::MAX && i.index == u32::MAX).count();
        if copied.is_empty() {
            if dups > 0 {
                println!("{name}: {dups} duplicates, no ring manager copied");
            }
            continue;
        }
        with += 1;
        let managers: std::collections::BTreeSet<u32> = copied.iter().map(|&k| rig.instances[k].manager).collect();
        let units = rig.units.iter().filter(|u| u.target.instance != 0 && copied.contains(&(u.target.instance as usize - 1))).count();
        let names: Vec<String> = managers.iter().take(4).map(|&m| pack.nodes[rig.ring_managers[m as usize].node as usize].name.clone()).collect();
        println!("{name}: {} copied managers ({} scene), {} copied rings, {units} light units in them; sources {names:?}", managers.len(), rig.ring_managers.len() - managers.len(), copied.len());
        let mut f = LightFrame::default();
        for &t in frames.iter().step_by(15) {
            show.frame(t as f64, &mut f);
            if let Some(i) = f.transforms.iter().position(|x| !x.is_finite()) {
                failures.push(format!("{name} t {t}: transform {i} {:?}", f.transforms[i]));
                break;
            }
        }
        // RING_COPIES_IDS=<the RING_COPIES_ZIP run's chroma-ids-freeze.tsv>: the game's GameObjects under a copied ring
        // that we list, and ours it lacks
        if let (Some(tsv), true) = (std::env::var("RING_COPIES_IDS").ok(), name.ends_with("(RING_COPIES_ZIP)")) {
            let text = std::fs::read_to_string(tsv).expect("tsv");
            let game: Vec<&str> = text.lines().skip(1).filter_map(|l| l.split('\t').next()).collect();
            let (objs, _) = show.env_objects();
            let ours: std::collections::HashSet<&str> = objs.iter().map(|o| o.id.as_str()).collect();
            let copied: Vec<&str> = objs.iter().filter(|o| o.node.instance != 0 && rig.instances.get(o.node.instance as usize - 1).is_some_and(|i| i.parent_instance != 0)).map(|o| o.id.as_str()).collect();
            let in_game: std::collections::HashSet<&str> = game.iter().copied().collect();
            let theirs: Vec<&&str> = game.iter().filter(|g| g.contains("TrackLaneRingsR") && g.matches("(Clone)").count() >= 2).collect();
            println!("  ids: ours {} under copied rings, {} of them in the game's list; the game's {} ring-copy ids, {} of them ours; first ours-only {:?}, first game-only {:?}",
                copied.len(), copied.iter().filter(|c| in_game.contains(*c)).count(), theirs.len(), theirs.iter().filter(|g| ours.contains(**g)).count(),
                copied.iter().find(|c| !in_game.contains(*c)), theirs.iter().find(|g| !ours.contains(**g)));
        }
    }
    println!("{scanned} maps scanned ({} loaded), {with} copy ring managers", maps.len());
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The song length a frame grid covers: the last basic event or note, plus 2 s.
fn map_end(map: &LoadedMap) -> f32 {
    let tl = bsr_format::BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
    let last = map.beatmap.basic_events.last().map_or(0.0, |e| e.beat).max(map.beatmap.notes.last().map_or(0.0, |n| n.beat));
    tl.beat_to_time(last) + 2.0
}

/// Chroma's GameObject ids against the game's (the probe's `chroma-ids-1.tsv` at DelayedStart): how many of the game's
/// ids we list and the reverse. The lookups that find nothing must be the ones the game's run logged.
#[test]
#[ignore]
fn pcref_chroma_object_ids() {
    let (mut tot_game, mut tot_hit) = (0usize, 0usize);
    let mut failures = Vec::new();
    for e in &modded() {
        let Some(dir) = chroma_run(e) else { continue };
        let Ok(tsv) = std::fs::read_to_string(dir.join("probe").join("chroma-ids-1.tsv")) else { continue };
        let game: Vec<&str> = tsv.lines().skip(1).filter_map(|l| l.split('\t').next()).collect();
        let Some((map, replay)) = load(e) else { continue };
        let Some(bytes) = pack_bytes(&e.glb) else { continue };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let track = ReplayTrack::new(&replay);
        let show = LightShow::new(&map, &pack, &track.times, &LightOptions::default());
        let (objs, errors) = show.env_objects();
        // the geometry objects are made after the list was taken
        let objs: Vec<&bsr_game::lights::environment::EnvObject> = objs.iter().filter(|o| o.node.instance != bsr_game::lights::GEOMETRY_INSTANCE).collect();
        if let Some(game_failed) = game_run_of(&dir).and_then(|r| game_lookup_failures(&r)) {
            let mut ours: Vec<(String, String)> = errors
                .iter()
                .filter_map(|m| {
                    let m = m.strip_suffix(" found nothing")?;
                    let (method, id) = m.split_once(' ')?;
                    Some((method.to_owned(), serde_json::from_str::<String>(id).ok()?))
                })
                .collect();
            let mut theirs = game_failed;
            ours.sort();
            theirs.sort();
            if ours != theirs {
                failures.push(format!("{} {}: lookups found nothing: ours {} game {} (first ours-only {:?}, game-only {:?})", e.glb, e.category, ours.len(), theirs.len(), ours.iter().find(|x| !theirs.contains(x)), theirs.iter().find(|x| !ours.contains(x))));
            }
        }
        let ours: std::collections::HashSet<&str> = objs.iter().map(|o| o.id.as_str()).collect();
        let gs: std::collections::HashSet<&str> = game.iter().copied().collect();
        let hit = game.iter().filter(|g| ours.contains(*g)).count();
        let extra = ours.iter().filter(|o| !gs.contains(*o)).count();
        tot_game += game.len();
        tot_hit += hit;
        // duplicates are made after the list was taken: look them up in the freeze-time list
        let freeze = std::fs::read_to_string(dir.join("probe").join("chroma-ids-freeze.tsv")).unwrap_or_default();
        let fz: std::collections::HashSet<&str> = freeze.lines().skip(1).filter_map(|l| l.split('\t').next()).collect();
        let extra_in_freeze = ours.iter().filter(|o| !gs.contains(*o) && fz.contains(*o)).count();
        println!("{:<10} {:<7} game {:>5} ours {:>5} matched {:>5} ours-only {:>4} (in the freeze list {extra_in_freeze}) entry errors {} {:?}", e.glb, e.category, game.len(), objs.len(), hit, extra, errors.len(), errors.iter().take(3).collect::<Vec<_>>());
        if std::env::var("CHROMA_IDS").is_ok_and(|v| e.glb == v) {
            for o in objs.iter().filter(|o| !gs.contains(o.id.as_str()) && !fz.contains(o.id.as_str())).take(6) {
                println!("  ours only: {}", o.id);
            }
            for g in fz.iter().filter(|g| g.contains("(Clone)") && !g.starts_with("GameCore") && !ours.contains(*g)).take(6) {
                println!("  freeze only: {g}");
            }
        }
    }
    println!("{tot_hit}/{tot_game} game ids listed");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
