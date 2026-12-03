//! Light state at the pcref shots against the game: a pcref pair's LightShow evaluated with bsr-shot's clocks (the run's
//! frames and fixed steps, the crossing frame of each capture, fixed random 0.25, lane rotation, Chroma tracks;
//! `--no-steps`: the song-time grid, `--no-freeze-rule`: no LightOptions::freezes), compared with
//! - the capture run's probe freeze dumps: colors per id (`ids`) and per registered light (`lights`), tube colors
//!   (`tubes`), Chroma's tube multipliers (`tube-mul`), activeInHierarchy (`active`), world poses (`poses`), ring poses
//!   (`rings`), laser rotations (`rot`), directional lights (`dir`);
//! - without a probe dump: the summary.json game light ids (`sum-ids`);
//! - the JS player's eval dumps (`js-ids`).
//!
//! `cargo run --release -p bsr-game --example lightcmp -- [--pairs <list>] [<pair> ...] [--only env-cat,..] [--detail]
//! [--tol 0.02] [--envs <dir>]`
//!
//! One `PAIR` line per pair (compared / off counts per kind); `--detail` lists every offending item per shot time.
//! Colors are off past `--tol` in any channel, poses past 1 cm / 0.5 deg.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};

use bsr_format::package::{LoadedMap, MapFiles};
use bsr_format::zip::read_zip;
use bsr_game::lights::scheme::{beatmap_scheme, gamma_to_linear, songcore_colors, Color};
use bsr_game::lights::{Slot, UnitKind};
use bsr_game::umath::euler_deg;
use bsr_game::{FrameState, Game, LightFrame, LightOptions, LightShow, Level, NodeRef, Options, ReplayTrack, Trs};
use glam::{Quat, Vec3};
use serde_json::Value;

const CMP: &str = r"D:\bsq-perf\pcref\webparity\cmp";
const CATALOG: &str = r"D:\bsq-perf\pcref\webparity";

fn read_json(p: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

fn c4(v: &Value) -> Option<[f32; 4]> {
    let a = v.as_array()?;
    let f = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    (a.len() >= 3).then(|| [f(0), f(1), f(2), if a.len() > 3 { f(3) } else { 1.0 }])
}

fn v3(v: &Value) -> Option<Vec3> {
    let a = v.as_array()?;
    Some(Vec3::new(a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32, a.get(2)?.as_f64()? as f32))
}

/// The largest channel difference; two colors at alpha 0 (lights switched off) count as equal.
fn cdiff(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    if a[3].abs() < 1e-4 && b[3].abs() < 1e-4 {
        return 0.0;
    }
    (0..4).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}

fn qdeg(a: Quat, b: Quat) -> f32 {
    (2.0 * a.normalize().dot(b.normalize()).abs().min(1.0).acos()).to_degrees()
}

/// BeatmapLevel.GetEnvironmentName, as bsr-shot resolves it.
fn environment_scene(map: &LoadedMap) -> String {
    let info = &map.info;
    if let Some(idx) = map.difficulty.environment_name_idx {
        if let Some(name) = info.environment_names.get(idx.max(0) as usize) {
            return name.clone();
        }
    }
    if map.characteristic == "360Degree" || map.characteristic == "90Degree" {
        return if info.all_directions_environment_name.is_empty() { "GlassDesertEnvironment".into() } else { info.all_directions_environment_name.clone() };
    }
    info.environment_name.clone()
}

/// The capture run's probe freeze dumps: the cmp folder `<label>-<date>-<time>` within 5 s of the run id.
fn probe_freezes(run_dir: &Path) -> Vec<(f64, Value)> {
    let name = run_dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut parts = name.splitn(4, '-');
    let (Some(date), Some(time), Some(_), Some(label)) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return Vec::new() };
    let secs = |hms: &str| -> Option<i64> {
        let v: i64 = hms.parse().ok()?;
        Some(v / 10000 * 3600 + v / 100 % 100 * 60 + v % 100)
    };
    let Some(t0) = secs(time) else { return Vec::new() };
    let Ok(dir) = std::fs::read_dir(CMP) else { return Vec::new() };
    for e in dir.filter_map(|e| e.ok()) {
        let d = e.file_name().to_string_lossy().to_string();
        let Some(rest) = d.strip_prefix(&format!("{label}-{date}-")) else { continue };
        if !secs(rest).is_some_and(|t| (t - t0).abs() <= 5) {
            continue;
        }
        let Ok(files) = std::fs::read_dir(e.path().join("probe")) else { continue };
        let mut out = Vec::new();
        for f in files.filter_map(|f| f.ok()).map(|f| f.path()) {
            if !f.file_name().is_some_and(|n| n.to_string_lossy().starts_with("freeze-")) {
                continue;
            }
            let Some(j) = read_json(&f) else { continue };
            let Some(song) = j["songTime"].as_str().and_then(|s| s.parse::<f64>().ok()).or(j["songTime"].as_f64()) else { continue };
            out.push((song, j));
        }
        if !out.is_empty() {
            out.sort_by(|a, b| a.0.total_cmp(&b.0));
            return out;
        }
    }
    Vec::new()
}

/// Heck's ColorBaseProvider values as bsr-shot sets them (the environment scheme + the beatmap / SongCore overrides).
fn provider_colors(map: &LoadedMap, lighting: &Value, show: &LightShow, left_handed: bool) -> [[f32; 4]; 11] {
    let cs = &lighting["colorScheme"];
    let d = |v: &Value, def: Color| bsr_game::lights::scheme::color_of(v).unwrap_or(def);
    let (mut a, mut b, mut o) = (d(&cs["saberA"], [0.784_313_7, 0.078_431_38, 0.078_431_38, 1.0]), d(&cs["saberB"], [0.156_862_7, 0.556_862_7, 0.823_529_4, 1.0]), d(&cs["obstacle"], [1.0, 0.188_235_3, 0.188_235_3, 1.0]));
    let gc = |c: &bsr_format::info::SchemeColor| [c.r, c.g, c.b, c.a.unwrap_or(0.0)];
    if let Some(s) = beatmap_scheme(&map.info, &map.difficulty).filter(|s| s.override_notes) {
        a = gc(&s.saber_a);
        b = gc(&s.saber_b);
        o = gc(&s.obstacles);
    }
    let sc = songcore_colors(&map.info, &map.difficulty);
    a = sc.color_left.unwrap_or(a);
    b = sc.color_right.unwrap_or(b);
    o = sc.obstacle.unwrap_or(o);
    let s = show.scheme();
    let boost = |x: Color, n: Color| if s.supports_boost { x } else { n };
    let (n0, n1) = if left_handed { (b, a) } else { (a, b) };
    [n0, n1, o, a, b, s.color0, s.color1, s.color_w, boost(s.color0_boost, s.color0), boost(s.color1_boost, s.color1), boost(s.color_w_boost, s.color_w)]
}

#[derive(Default, Clone, Copy)]
struct Count {
    n: usize,
    off: usize,
}

impl Count {
    fn add(&mut self, off: bool) {
        self.n += 1;
        self.off += off as usize;
    }
}

const KINDS: [&str; 11] = ["ids", "lights", "tubes", "tube-mul", "active", "poses", "rings", "rot", "dir", "js-ids", "sum-ids"];

struct PairOut {
    counts: BTreeMap<&'static str, Count>,
    detail: Vec<String>,
}

fn run_pair(pair: &str, envs: &Path, tol: f32, detail: bool, no_steps: bool, no_freeze: bool) -> Result<PairOut, String> {
    let dir = Path::new(CMP).join(pair);
    let summary = read_json(&dir.join("summary.json")).ok_or("summary.json")?;
    let run_dir = PathBuf::from(summary["gameRun"].as_str().ok_or("gameRun")?);
    let run = read_json(&run_dir.join("run.json")).ok_or("run.json")?;
    let replay_path = PathBuf::from(run["replay"].as_str().ok_or("run.json replay")?);
    let hash = summary["replay"]["hash"].as_str().ok_or("hash")?;
    let replay = bsr_format::bsor::decode(&std::fs::read(&replay_path).map_err(|e| e.to_string())?).map_err(|e| format!("{e:?}"))?;
    let zip = std::fs::read(Path::new(CATALOG).join("maps").join(format!("{hash}.zip"))).map_err(|e| e.to_string())?;
    let files = MapFiles::from_entries(read_zip(&zip).map_err(|e| format!("{e:?}"))?);
    let map = files.load(&replay.info.mode, &replay.info.difficulty).map_err(|e| format!("{e:?}"))?.ok_or("difficulty")?;
    let scene = environment_scene(&map);
    let scenes = read_json(&envs.join("scenes.json")).ok_or("scenes.json")?;
    let stem = scenes[&scene].as_str().unwrap_or("weave").to_string();
    let gz = std::fs::read(envs.join(format!("{stem}.bsenv.gz"))).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(&gz[..]).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let pack = bsr_pack::Pack::read(&bytes).map_err(|e| format!("{e:?}"))?;

    // bsr-shot's setup
    let level = Level::new(&map, &replay, &Options::default());
    let mut game = Game::new(level);
    let track = ReplayTrack::new(&replay);
    let clock = read_json(&dir.join("gameclock.json"));
    let frames: Vec<f32> = clock.as_ref().and_then(|c| c["frames"].as_array()).map_or(Vec::new(), |a| a.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect());
    let freezes = probe_freezes(&run_dir);
    // the run's fixed steps (gameclock.json cuts) and the InterpolationFactor of each capture's freeze dump
    let fixed_steps = clock.as_ref().filter(|_| !no_steps).and_then(bsr_game::lights::FixedSteps::from_gameclock).map(|mut s| {
        s.interp = freezes.iter().filter_map(|(t, v)| Some((*t as f32, v["timeHelper"][0]["interpolationFactor"].as_f64()? as f32))).collect();
        s
    });
    // TimeHelper.Time at each freeze
    let time_helper = freezes.iter().filter_map(|(t, v)| Some((*t as f32, v["timeHelper"][0]["time"].as_f64()?))).collect();
    // the capture times the harness froze at
    let freeze_times: Vec<f32> = if no_freeze { Vec::new() } else { summary["shots"].as_array().into_iter().flatten().filter_map(|s| s["songTime"].as_f64()).map(|t| t as f32).collect() };
    let options = LightOptions { time_scale: track.time_scale, fixed_random: Some(0.25), frame_times: (!frames.is_empty()).then(|| frames.clone()), fixed_steps, time_helper, freezes: freeze_times, ..LightOptions::default() };
    let mut show = LightShow::new(&map, &pack, &track.times, &options);
    show.set_level(game.level());
    let mirrored = game.level().mirrored;
    game.set_provider_colors(provider_colors(&map, &pack.env_data["lighting"], &show, mirrored));

    // node paths (scene nodes) and the units by target
    let n_nodes = pack.nodes.len();
    let mut paths = vec![String::new(); n_nodes];
    for i in 0..n_nodes {
        let mut parts = Vec::new();
        let mut k = i as u32;
        loop {
            parts.push(pack.nodes[k as usize].name.as_str());
            match pack.nodes[k as usize].parent {
                Some(p) => k = p,
                None => break,
            }
        }
        parts.reverse();
        paths[i] = parts.join("/");
    }
    let mut by_path: HashMap<&str, Vec<u32>> = HashMap::new();
    for (i, p) in paths.iter().enumerate() {
        by_path.entry(p.as_str()).or_default().push(i as u32);
    }
    let strip = |p: &str| p.split_once(':').map_or(p.to_string(), |x| x.1.to_string());

    // the spectrogram as bsr-shot feeds it: channel 0, the run's frames, the crossing frame reading the paused source
    let mut spectrogram = bsr_game::spectrogram::Spectrogram::new();
    if let Some(entry) = files.song_entry(&map.info) {
        if let Ok(mut r) = lewton::inside_ogg::OggStreamReader::new(std::io::Cursor::new(&entry.data[..])) {
            let channels = r.ident_hdr.audio_channels.max(1) as usize;
            let rate = r.ident_hdr.audio_sample_rate as f32;
            let mut pcm = Vec::new();
            while let Ok(Some(packet)) = r.read_dec_packet_itl() {
                pcm.extend(packet.iter().step_by(channels).map(|&s| s as f32 / 32768.0));
            }
            spectrogram.set_pcm(pcm, rate, true);
        }
    }
    let mut out = PairOut { counts: KINDS.iter().map(|k| (*k, Count::default())).collect(), detail: Vec::new() };
    let mut fs = FrameState::default();
    let mut lf = LightFrame::default();
    let shots = summary["shots"].as_array().cloned().unwrap_or_default();
    let mut done_times: Vec<f64> = Vec::new();
    for (k, shot) in shots.iter().enumerate() {
        let t_shot = shot["songTime"].as_f64().unwrap_or(f64::NAN);
        let first_of_time = !done_times.iter().any(|t| (t - t_shot).abs() < 1e-6);
        // the crossing frame
        let t = frames.iter().copied().filter(|&x| x as f64 >= t_shot - 1e-4).fold(f32::INFINITY, f32::min).min((t_shot + 0.1) as f32) as f64;
        let t = if t.is_finite() { t } else { t_shot };
        game.frame(t, &mut fs);
        if spectrogram.has_pcm() {
            let bands = *spectrogram.at_paused(t as f32, &frames, track.time_scale, Some(t as f32));
            show.set_spectrum(&bands);
        }
        show.frame(t, &mut lf);
        if let Some(heck) = game.level().heck.as_deref() {
            show.frame_tracks(heck, game.track_frame(), &mut lf);
        }
        let rig = show.rig();
        let mut det = |s: String| {
            if detail {
                out.detail.push(format!("  t {t_shot:.2} {s}"));
            }
        };

        // JS eval ids (the eval is per capture)
        let web = dir.join("web");
        if let Some(ev) = std::fs::read_dir(&web).ok().and_then(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(&format!("-cap-{}.eval.json", k + 1)))).and_then(|p| read_json(&p)) {
            if first_of_time {
                for (id, c) in ev["lightIds"].as_object().into_iter().flatten() {
                    let Ok(i) = id.parse::<usize>() else { continue };
                    let (Some(js), Some(ours)) = (c4(c), lf.id_colors.get(i)) else { continue };
                    let d = cdiff(&js, ours);
                    out.counts.get_mut("js-ids").unwrap().add(d > tol);
                    if d > tol {
                        det(format!("js-id {i}: js {js:.3?} ours {ours:.3?}"));
                    }
                }
            }
        }
        if !first_of_time {
            continue;
        }
        done_times.push(t_shot);
        let Some((_, v)) = freezes.iter().find(|(s, _)| (s - t_shot).abs() < 0.01) else {
            // compare.py's copy of the game ids
            for row in shot["lightIds"].as_array().into_iter().flatten() {
                let (Some(i), Some(g)) = (row["id"].as_u64(), c4(&row["game"])) else { continue };
                let Some(ours) = lf.id_colors.get(i as usize) else { continue };
                let d = cdiff(&g, ours);
                out.counts.get_mut("sum-ids").unwrap().add(d > tol);
                if d > tol {
                    det(format!("sum-id {i}: game {g:.3?} ours {ours:.3?}"));
                }
            }
            continue;
        };

        // ids + lights
        for m in v["lightIds"].as_array().into_iter().flatten() {
            for id in m["ids"].as_array().into_iter().flatten() {
                let i = id["id"].as_i64().unwrap_or(-1);
                if !(0..=550).contains(&i) {
                    continue;
                }
                if let Some(g) = c4(&id["color"]) {
                    let ours = lf.id_colors[i as usize];
                    let d = cdiff(&g, &ours);
                    out.counts.get_mut("ids").unwrap().add(d > tol);
                    if d > tol {
                        det(format!("id {i}: game {g:.3?} ours {ours:.3?} (set {} at {:.3})", lf.id_set[i as usize], lf.id_changed_at[i as usize]));
                    }
                }
                let slots = &rig.id_slots[i as usize];
                for (s, l) in id["lights"].as_array().into_iter().flatten().enumerate() {
                    let Some(g) = c4(&l["last"]) else { continue };
                    if l["active"].as_bool() == Some(false) {
                        continue;
                    }
                    let path = l["path"].as_str().unwrap_or("");
                    let ours = match slots.get(s) {
                        Some(Slot::Unit(u)) => lf.unit_raw[*u as usize],
                        Some(Slot::Entry(e)) => lf.entry_raw[*e as usize],
                        Some(Slot::Empty) => lf.id_colors[i as usize],
                        None => {
                            out.counts.get_mut("lights").unwrap().add(true);
                            det(format!("light {i}[{s}] {} {path}: game-only slot (ours {} slots)", l["type"].as_str().unwrap_or("?"), slots.len()));
                            continue;
                        }
                    };
                    let d = cdiff(&g, &ours);
                    out.counts.get_mut("lights").unwrap().add(d > tol);
                    if d > tol {
                        let ours_name = match slots[s] {
                            Slot::Unit(u) => {
                                let t = rig.units[u as usize].target;
                                format!("{} inst {}", if t.instance == 0 { paths.get(t.node as usize).map_or("?", |p| p.as_str()) } else { pack.nodes.get(t.node as usize).map_or("?", |n| n.name.as_str()) }, t.instance)
                            }
                            Slot::Entry(e) => {
                                let en = rig.entries[e as usize];
                                format!("LightWithIds entry {} of {} ({}) inst {}", en.index, en.reg, en.node.and_then(|n| paths.get(n as usize)).map_or("?", |p| p.as_str()), en.instance)
                            }
                            Slot::Empty => "an empty slot".into(),
                        };
                        det(format!("light {i}[{s}] {} {path}: game {g:.3?} ours {ours:.3?} ({ours_name})", l["type"].as_str().unwrap_or("?")));
                    }
                }
            }
        }

        // world poses of the scene nodes
        let mut local: Vec<Trs> = pack.nodes.iter().map(|p| Trs { translation: Vec3::from_array(p.translation), rotation: Quat::from_array(p.rotation), scale: Vec3::from_array(p.scale) }).collect();
        let mut tf_of: HashMap<NodeRef, usize> = HashMap::new();
        for (k, r) in rig.transforms.iter().enumerate() {
            tf_of.insert(*r, k);
            if r.instance == 0 {
                if let Some(x) = lf.transforms.get(k) {
                    local[r.node as usize] = *x;
                }
            }
        }
        let mut world: Vec<Option<Trs>> = vec![None; n_nodes];
        fn walk(i: usize, pack: &bsr_pack::Pack, local: &[Trs], world: &mut [Option<Trs>], parent: Option<Trs>) {
            // Transform.rotation under a parent with negative scale: the child's local rotation conjugated by the
            // parent's scale signs
            let w = parent.map_or(local[i], |p| {
                let s = p.scale.signum();
                let q = local[i].rotation;
                let child = Trs { rotation: Quat::from_xyzw(s.y * s.z * q.x, s.x * s.z * q.y, s.x * s.y * q.z, q.w), ..local[i] };
                let mut w = p.then(&local[i]);
                w.rotation = p.rotation * child.rotation;
                w
            });
            world[i] = Some(w);
            for &c in &pack.nodes[i].children {
                walk(c as usize, pack, local, world, Some(w));
            }
        }
        for i in 0..n_nodes {
            if pack.nodes[i].parent.is_none() {
                walk(i, &pack, &local, &mut world, None);
            }
        }
        // activeInHierarchy of the scene nodes: the serialized state and this frame's GameObject toggles
        let mut self_active: Vec<bool> = pack.nodes.iter().map(|n| n.extras["inactive"].as_bool() != Some(true)).collect();
        for (k, tg) in rig.toggles.iter().enumerate() {
            if tg.target.instance == 0 && tg.kind == bsr_game::lights::ToggleKind::GameObject {
                if let Some(&on) = lf.active.get(k) {
                    self_active[tg.target.node as usize] = on;
                }
            }
        }
        let active_in_hierarchy = |mut n: u32| loop {
            if !self_active[n as usize] {
                break false;
            }
            match pack.nodes[n as usize].parent {
                Some(p) => n = p,
                None => break true,
            }
        };
        let mut units_of: HashMap<u32, Vec<u32>> = HashMap::new();
        for (u, unit) in rig.units.iter().enumerate() {
            if unit.target.instance == 0 {
                units_of.entry(unit.target.node).or_default().push(u as u32);
            }
        }

        // tubes: color and world pose
        let mut tube_seen: HashMap<u32, Vec<u32>> = HashMap::new();
        for c in v["components"]["TubeBloomPrePassLight"].as_array().into_iter().flatten() {
            let Some(full) = c["path"].as_str() else { continue };
            if full.starts_with("GameCore:") {
                continue;
            }
            let path = strip(full);
            let Some(cands) = by_path.get(path.as_str()) else { continue };
            let gp = v3(&c["position"]).unwrap_or(Vec3::ZERO);
            let ge = v3(&c["euler"]).unwrap_or(Vec3::ZERO);
            let gq = euler_deg(ge.x, ge.y, ge.z);
            // the candidate nearest the dumped pose; among co-located ones the closest rotation
            let key = |n: u32| world[n as usize].map_or((f32::MAX, f32::MAX), |w| (w.translation.distance(gp), qdeg(w.rotation, gq)));
            let best = cands.iter().copied().min_by(|a, b| {
                let (ka, kb) = (key(*a), key(*b));
                if (ka.0 - kb.0).abs() < 1e-3 {
                    ka.1.total_cmp(&kb.1)
                } else {
                    ka.0.total_cmp(&kb.0)
                }
            });
            let Some(node) = best else { continue };
            let w = world[node as usize].unwrap();
            let (dp, da) = (w.translation.distance(gp), qdeg(w.rotation, gq));
            let off = dp > 0.01 || da > 0.5;
            out.counts.get_mut("poses").unwrap().add(off);
            if off {
                det(format!("pose {path}: game {:.2?} euler {:.1?} ours {:.2?} ({dp:.3} m, {da:.2} deg)", gp.to_array(), ge.to_array(), w.translation.to_array()));
            }
            if let Some(ga) = c["active"].as_bool() {
                let oa = active_in_hierarchy(node);
                out.counts.get_mut("active").unwrap().add(ga != oa);
                if ga != oa {
                    det(format!("active {path}: game {ga} ours {oa}"));
                }
            }
            if c["active"].as_bool() == Some(false) {
                continue;
            }
            let Some(g) = c4(&c["fields"]["_color"]) else { continue };
            // a GameObject with several tubes (dumped in another order than the units): the closest unpaired tube unit
            let used = tube_seen.entry(node).or_default();
            let Some(u) = units_of
                .get(&node)
                .and_then(|us| us.iter().copied().filter(|u| matches!(rig.units[*u as usize].kind, UnitKind::Tube | UnitKind::StaticTube) && !used.contains(u)).min_by(|a, b| cdiff(&g, &lf.units[*a as usize].color).total_cmp(&cdiff(&g, &lf.units[*b as usize].color))))
            else {
                continue;
            };
            used.push(u);
            // Chroma's tube multipliers (None = the tube's own, unknown here)
            if let Some(&(_, am, fm)) = lf.tube_multipliers.iter().find(|x| x.0 == u) {
                let ga = c["fields"]["_colorAlphaMultiplier"].as_f64().map(|x| x as f32);
                let gf = c["fields"]["_bloomFogIntensityMultiplier"].as_f64().map(|x| x as f32);
                let off = |o: Option<f32>, g: Option<f32>| matches!((o, g), (Some(a), Some(b)) if (a - b).abs() > 1e-3);
                let bad = off(am, ga) || off(fm, gf);
                out.counts.get_mut("tube-mul").unwrap().add(bad);
                if bad {
                    det(format!("tube multipliers {path}: game alpha {ga:?} fog {gf:?} ours {am:?} {fm:?}"));
                }
            }
            let ours = lf.units[u as usize].color;
            let d = cdiff(&g, &ours);
            out.counts.get_mut("tubes").unwrap().add(d > tol);
            if d > tol {
                let all: Vec<String> = units_of[&node].iter().map(|&x| format!("{} {:?} {:.3?} changed {:?}", rig.units[x as usize].class, rig.units[x as usize].light_ids, lf.units[x as usize].color, rig.units[x as usize].light_ids.iter().map(|&i| lf.id_changed_at.get(i as usize).copied().unwrap_or(f32::NAN)).collect::<Vec<_>>())).collect();
                det(format!("tube {path}: game {g:.3?} ours {ours:.3?} (visible {}; units {all:?})", lf.units[u as usize].visible));
            }
        }

        // rings: per prefab, each game ring paired with the nearest unpaired one of ours (rings can share a z)
        let mut game_rings: BTreeMap<String, Vec<(Vec3, Quat, Vec3)>> = BTreeMap::new();
        for c in v["components"]["TrackLaneRing"].as_array().into_iter().flatten() {
            let Some(full) = c["path"].as_str() else { continue };
            let name = full.rsplit('/').next().unwrap_or(full).rsplit(':').next().unwrap_or(full).trim_end_matches("(Clone)").to_string();
            let (Some(p), Some(e), Some(s)) = (v3(&c["position"]), v3(&c["euler"]), v3(&c["localScale"])) else { continue };
            game_rings.entry(name).or_default().push((p, euler_deg(e.x, e.y, e.z), s));
        }
        let mut our_rings: BTreeMap<String, Vec<(Vec3, Quat, Vec3)>> = BTreeMap::new();
        for (k, inst) in rig.instances.iter().enumerate() {
            let Some(&i) = tf_of.get(&NodeRef { instance: k as u32 + 1, node: inst.template }) else { continue };
            let Some(x) = lf.transforms.get(i) else { continue };
            let w = match inst.parent.and_then(|p| world[p as usize]) {
                Some(pw) => pw.then(x),
                None => *x,
            };
            our_rings.entry(pack.nodes[inst.template as usize].name.clone()).or_default().push((w.translation, w.rotation, x.scale));
        }
        for (name, g) in &mut game_rings {
            let Some(o) = our_rings.get_mut(name) else {
                // scene rings (no manager)
                continue;
            };
            g.sort_by(|a, b| a.0.z.total_cmp(&b.0.z));
            if g.len() != o.len() {
                out.counts.get_mut("rings").unwrap().add(true);
                det(format!("rings {name}: game {} ours {}", g.len(), o.len()));
                continue;
            }
            let mut pool: Vec<(Vec3, Quat, Vec3)> = o.clone();
            let paired: Vec<(Vec3, Quat, Vec3)> = g
                .iter()
                .map(|a| {
                    let k = (0..pool.len()).min_by(|&x, &y| {
                        let c = |b: &(Vec3, Quat, Vec3)| a.0.distance(b.0) + qdeg(a.1, b.1) / 10.0;
                        c(&pool[x]).total_cmp(&c(&pool[y]))
                    });
                    pool.swap_remove(k.unwrap())
                })
                .collect();
            for (j, (a, b)) in g.iter().zip(paired.iter()).enumerate() {
                let (dp, da, ds) = (a.0.distance(b.0), qdeg(a.1, b.1), (a.2 - b.2).abs().max_element());
                let off = dp > 0.01 || da > 0.5 || ds > 1e-3;
                out.counts.get_mut("rings").unwrap().add(off);
                if off {
                    let ez = |q: Quat| q.to_euler(glam::EulerRot::YXZ).2.to_degrees();
                    det(format!("ring {name}[{j}]: game z {:.3} rotZ {:.2} scale {:.2} ours z {:.3} rotZ {:.2} scale {:.2} ({dp:.3} m, {da:.2} deg)", a.0.z, ez(a.1), a.2.x, b.0.z, ez(b.1), b.2.x));
                }
            }
        }

        // laser spins
        for c in v["components"]["LightRotationEventEffect"].as_array().into_iter().flatten() {
            let Some(full) = c["path"].as_str() else { continue };
            let path = strip(full);
            let Some(cands) = by_path.get(path.as_str()) else { continue };
            let Some(e) = v3(&c["localEuler"]) else { continue };
            let gq = euler_deg(e.x, e.y, e.z);
            let ours = cands.iter().map(|&n| local[n as usize].rotation).min_by(|a, b| qdeg(*a, gq).total_cmp(&qdeg(*b, gq))).unwrap();
            let da = qdeg(ours, gq);
            out.counts.get_mut("rot").unwrap().add(da > 0.5);
            if da > 0.5 {
                let oe = ours.to_euler(glam::EulerRot::YXZ);
                det(format!("rot {path} ({}, speed {}): game euler {:.2?} ours yxz {:.2?} ({da:.2} deg)", c["fields"]["_event"], c["fields"]["_rotationSpeed"], e.to_array(), [oe.0.to_degrees(), oe.1.to_degrees(), oe.2.to_degrees()]));
            }
        }
        for c in v["components"]["LightPairRotationEventEffect"].as_array().into_iter().flatten() {
            let f = &c["fields"];
            let Some(axis) = v3(&f["_rotationVector"]) else { continue };
            for side in ["_rotationDataL", "_rotationDataR"] {
                let r = &f[side];
                if r["enabled"].as_bool() != Some(true) {
                    continue;
                }
                let Some(tp) = r["transform"].as_str() else { continue };
                let path = strip(tp);
                let Some(cands) = by_path.get(path.as_str()) else { continue };
                let Some(sq) = r["startRotation"]["xyzw"].as_array().and_then(|a| Some(Quat::from_xyzw(a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32, a[3].as_f64()? as f32))) else { continue };
                let ang = r["rotationAngle"].as_f64().unwrap_or(0.0) as f32;
                let e = axis * ang;
                let gq = sq * euler_deg(e.x, e.y, e.z);
                let ours = cands.iter().map(|&n| local[n as usize].rotation).min_by(|a, b| qdeg(*a, gq).total_cmp(&qdeg(*b, gq))).unwrap();
                let da = qdeg(ours, gq);
                out.counts.get_mut("rot").unwrap().add(da > 0.5);
                if da > 0.5 {
                    // ours as an angle about the axis from the start rotation
                    let rel = sq.inverse() * ours;
                    let an = axis.normalize_or_zero();
                    let ours_ang = (2.0 * Vec3::new(rel.x, rel.y, rel.z).dot(an).atan2(rel.w)).to_degrees() / axis.length().max(1e-6);
                    det(format!("pair {path}: game angle {ang:.2} speed {} ours angle {ours_ang:.2} ({da:.2} deg off; override {})", r["rotationSpeed"], f["_overrideRandomValues"]));
                }
            }
        }

        // directional lights: (color * intensity).linear as a multiset
        let mut game_dir: Vec<[f32; 3]> = v["components"]["DirectionalLight"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["active"].as_bool() == Some(true) && c["enabled"].as_bool() != Some(false))
            .filter_map(|c| {
                let col = c4(&c["fields"]["color"])?;
                let it = c["fields"]["intensity"].as_f64().unwrap_or(0.0) as f32;
                Some([gamma_to_linear(col[0] * it), gamma_to_linear(col[1] * it), gamma_to_linear(col[2] * it)])
            })
            .collect();
        if v["components"]["DirectionalLight"].is_array() {
            let mut ours_dir: Vec<[f32; 3]> = lf.dir_lights.iter().filter(|s| s.light >= 0).map(|s| s.color).collect();
            let key = |c: &[f32; 3]| (c[0] + c[1] * 3.0 + c[2] * 9.0) as f64;
            game_dir.sort_by(|a, b| key(a).total_cmp(&key(b)));
            ours_dir.sort_by(|a, b| key(a).total_cmp(&key(b)));
            if game_dir.len() != ours_dir.len() {
                out.counts.get_mut("dir").unwrap().add(true);
                det(format!("dir lights: game {} {game_dir:.3?} ours {} {ours_dir:.3?}", game_dir.len(), ours_dir.len()));
            } else {
                for (a, b) in game_dir.iter().zip(&ours_dir) {
                    let d = (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0f32, f32::max);
                    out.counts.get_mut("dir").unwrap().add(d > tol);
                    if d > tol {
                        det(format!("dir light: game {a:.3?} ours {b:.3?}"));
                    }
                }
            }
        }
    }
    Ok(out)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut pairs: Vec<String> = Vec::new();
    let mut only: Option<Vec<String>> = None;
    let mut detail = false;
    let mut no_steps = false;
    let mut no_freeze = false;
    let mut tol = 0.02f32;
    let mut envs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/envs");
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--pairs" => {
                i += 1;
                pairs.extend(std::fs::read_to_string(&args[i]).expect("pair list").lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string));
            }
            "--only" => {
                i += 1;
                only = Some(args[i].split(',').map(str::to_string).collect());
            }
            "--detail" => detail = true,
            "--no-steps" => no_steps = true,
            "--no-freeze-rule" => no_freeze = true,
            "--tol" => {
                i += 1;
                tol = args[i].parse().expect("--tol");
            }
            "--envs" => {
                i += 1;
                envs = PathBuf::from(&args[i]);
            }
            p => pairs.push(p.to_string()),
        }
        i += 1;
    }
    if let Some(o) = &only {
        pairs.retain(|p| o.iter().any(|k| p.rsplitn(3, '-').nth(2) == Some(k.as_str())));
    }
    let mut totals: BTreeMap<&str, Count> = KINDS.iter().map(|k| (*k, Count::default())).collect();
    for p in &pairs {
        let t0 = std::time::Instant::now();
        match run_pair(p, &envs, tol, detail, no_steps, no_freeze) {
            Ok(o) => {
                let mut line = format!("PAIR {p:<44}");
                for k in KINDS {
                    let c = o.counts[k];
                    if c.n > 0 {
                        line += &format!(" {k} {}/{}", c.off, c.n);
                    }
                    let tk = totals.get_mut(k).unwrap();
                    tk.n += c.n;
                    tk.off += c.off;
                }
                println!("{line}  ({:.1} s)", t0.elapsed().as_secs_f64());
                for d in &o.detail {
                    println!("{d}");
                }
            }
            Err(e) => println!("PAIR {p:<44} failed: {e}"),
        }
    }
    let mut line = "TOTAL".to_string();
    for k in KINDS {
        line += &format!(" {k} {}/{}", totals[k].off, totals[k].n);
    }
    println!("{line}");
}
