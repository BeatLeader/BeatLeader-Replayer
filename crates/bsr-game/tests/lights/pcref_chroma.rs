use super::catalog::modded;
use super::pcref::{c4, CMP};
use super::{load, pack_bytes, CatalogEntry};
use bsr_format::LoadedMap;
use bsr_game::lights::{LightFrame, LightOptions, LightShow, Slot};
use bsr_game::ReplayTrack;
use std::path::{Path, PathBuf};

pub(super) fn chroma_run(e: &CatalogEntry) -> Option<PathBuf> {
    let mut best: Option<(String, PathBuf)> = None;
    for d in std::fs::read_dir(CMP).ok()?.flatten() {
        let name = d.file_name().to_string_lossy().to_string();
        let rest = name.strip_prefix("l11-o-").unwrap_or(&name);
        let Some(stamp) = rest.strip_prefix(&format!("{}-{}-", e.glb, e.category)) else {
            continue;
        };
        if stamp.len() != 15
            || !stamp.as_bytes()[..8].iter().all(u8::is_ascii_digit)
            || &stamp[..8] < "20261029"
        {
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

/// Chroma's per-light colors against the game: every light of LightWithIdManager._lights
#[test]
#[ignore]
pub(super) fn pcref_chroma_light_dumps() {
    let entries = modded();
    let debug: Option<(String, Vec<i64>)> = std::env::var("CHROMA_DEBUG").ok().map(|v| {
        let (r, ids) = v.split_once(':').unwrap_or((v.as_str(), ""));
        (
            r.to_owned(),
            ids.split(',').filter_map(|x| x.parse().ok()).collect(),
        )
    });
    let (mut all_n, mut all_bad, mut runs) = (0usize, 0usize, 0usize);
    for e in &entries {
        let Some(dir) = chroma_run(e) else { continue };
        let probe = dir.join("probe");
        let Some((map, replay)) = load(e) else {
            continue;
        };
        let Some(bytes) = pack_bytes(&e.glb) else {
            continue;
        };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(probe.join("fixedsteps.json")).unwrap()).unwrap();
        let frames: Vec<f32> = v["frames"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| x.as_f64())
            .map(|x| x as f32)
            .collect();
        let track = ReplayTrack::new(&replay);
        let options = LightOptions {
            frame_times: Some(frames.clone()),
            time_scale: track.time_scale,
            ..LightOptions::default()
        };
        let mut show = LightShow::new(&map, &pack, &track.times, &options);
        let mut f = LightFrame::default();
        let mut dumps: Vec<_> = std::fs::read_dir(&probe)
            .unwrap()
            .flatten()
            .map(|d| d.path())
            .filter(|p| {
                let n = p.file_name().unwrap().to_string_lossy().to_string();
                n.starts_with("freeze-") && n.ends_with(".json")
            })
            .collect();
        dumps.sort();
        runs += 1;
        for d in dumps {
            let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&d).unwrap()).unwrap();
            let t: f32 = v["songTime"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .or_else(|| v["songTime"].as_f64().map(|x| x as f32))
                .unwrap();
            let tc = frames
                .iter()
                .copied()
                .filter(|&x| x >= t - 1e-6)
                .fold(f32::INFINITY, f32::min)
                .min(t + 0.1);
            show.frame(tc as f64, &mut f);
            if debug
                .as_ref()
                .is_some_and(|(r, _)| dir.to_string_lossy().contains(r.as_str()))
            {
                println!("  boost {} at {tc}", f.boost);
            }
            let rig = show.rig();
            let (mut n, mut bad, mut order_bad, mut extra, mut inactive, mut max) =
                (0usize, 0usize, 0usize, 0usize, 0usize, 0.0f32);
            let mut worst = String::new();
            for m in v["lightIds"].as_array().into_iter().flatten() {
                for id in m["ids"].as_array().into_iter().flatten() {
                    let i = id["id"].as_i64().unwrap();
                    if !(0..=550).contains(&i) {
                        continue;
                    }
                    let slots = &rig.id_slots[i as usize];
                    let n_game = id["lights"].as_array().map_or(0, |a| a.len());
                    if n_game != slots.len()
                        && debug.as_ref().is_some_and(|(r, ids)| {
                            dir.to_string_lossy().contains(r.as_str())
                                && (ids.is_empty() || ids.contains(&i))
                        })
                    {
                        println!("  id {i}: game {n_game} lights, ours {} slots", slots.len());
                        for (k, l) in id["lights"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .enumerate()
                            .skip(slots.len())
                        {
                            println!(
                                "    game-only {i}[{k}] {} {} active {:?}",
                                l["type"].as_str().unwrap_or("?"),
                                l["path"].as_str().unwrap_or(""),
                                l["active"]
                            );
                        }
                        for (k, s) in slots.iter().enumerate().skip(n_game) {
                            let what = match s {
                                Slot::Unit(u) => format!(
                                    "{} reg {:?} target {:?}",
                                    rig.units[*u as usize].class,
                                    rig.units[*u as usize].reg,
                                    rig.units[*u as usize].target
                                ),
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
                                class == ty
                                    || (ty == "SpriteArrayLightWithId"
                                        && class.starts_with("Sprite"))
                                    || (ty == "ColorArrayLightWithId"
                                        && class == "ColorArrayLightWithIds")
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
                        let dd = (0..4)
                            .map(|c| (game[c] - ours[c]).abs())
                            .fold(0.0f32, f32::max);
                        if debug.as_ref().is_some_and(|(r, ids)| {
                            dir.to_string_lossy().contains(r.as_str())
                                && (ids.is_empty() || ids.contains(&i))
                        }) {
                            let (class, reg) = match slot {
                                Slot::Unit(u) => (
                                    format!(
                                        "{} {:?}",
                                        rig.units[*u as usize].class, rig.units[*u as usize].target
                                    ),
                                    rig.units[*u as usize].reg,
                                ),
                                Slot::Entry(e) => (
                                    format!("entry {} of", rig.entries[*e as usize].index),
                                    Some(rig.entries[*e as usize].reg),
                                ),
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
            let mut game_z: Vec<f32> = v["components"]["TrackLaneRing"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|c| c["path"].as_str().is_some_and(|p| p.contains("(Clone)")))
                .map(|c| c["localPosition"][2].as_f64().unwrap() as f32)
                .collect();
            let mut ours_z: Vec<f32> = rig
                .transforms
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    r.instance != 0 && rig.instances[r.instance as usize - 1].template == r.node
                })
                .map(|(i, _)| f.transforms[i].translation.z)
                .collect();
            game_z.sort_by(f32::total_cmp);
            ours_z.sort_by(f32::total_cmp);
            let ring = if game_z.len() == ours_z.len() && !game_z.is_empty() {
                format!(
                    "rings {} z max {:.4}",
                    game_z.len(),
                    game_z
                        .iter()
                        .zip(&ours_z)
                        .map(|(a, b)| (a - b).abs())
                        .fold(0.0f32, f32::max)
                )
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

/// The game run of a probe cmp folder (`<label>-<date>-<time>`): `runs\<date>-<time>-wp-<label>`
pub(super) fn game_run_of(cmp: &Path) -> Option<PathBuf> {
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
pub(super) fn game_lookup_failures(run: &Path) -> Option<Vec<(String, String)>> {
    let log = std::fs::read_to_string(run.join("bsipa.log")).ok()?;
    let mut out = Vec::new();
    for l in log.lines() {
        let Some(rest) = l
            .split_once("InvalidOperationException: ID [\"")
            .map(|x| x.1)
        else {
            continue;
        };
        let Some((id, rest)) = rest.rsplit_once("\"] using method [") else {
            continue;
        };
        let Some(method) = rest.strip_suffix("] found nothing.") else {
            continue;
        };
        out.push((method.to_owned(), id.to_owned()));
    }
    Some(out)
}

pub(super) fn map_end(map: &LoadedMap) -> f32 {
    let tl = bsr_format::BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
    let last = map
        .beatmap
        .basic_events
        .last()
        .map_or(0.0, |e| e.beat)
        .max(map.beatmap.notes.last().map_or(0.0, |n| n.beat));
    tl.beat_to_time(last) + 2.0
}

/// Chroma's GameObject ids against the game's (the probe's `chroma-ids-1.tsv` at DelayedStart)
#[test]
#[ignore]
pub(super) fn pcref_chroma_object_ids() {
    let (mut tot_game, mut tot_hit) = (0usize, 0usize);
    let mut failures = Vec::new();
    for e in &modded() {
        let Some(dir) = chroma_run(e) else { continue };
        let Ok(tsv) = std::fs::read_to_string(dir.join("probe").join("chroma-ids-1.tsv")) else {
            continue;
        };
        let game: Vec<&str> = tsv
            .lines()
            .skip(1)
            .filter_map(|l| l.split('\t').next())
            .collect();
        let Some((map, replay)) = load(e) else {
            continue;
        };
        let Some(bytes) = pack_bytes(&e.glb) else {
            continue;
        };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let track = ReplayTrack::new(&replay);
        let show = LightShow::new(&map, &pack, &track.times, &LightOptions::default());
        let (objs, errors) = show.env_objects();
        let objs: Vec<&bsr_game::lights::environment::EnvObject> = objs
            .iter()
            .filter(|o| o.node.instance != bsr_game::lights::GEOMETRY_INSTANCE)
            .collect();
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
        let freeze = std::fs::read_to_string(dir.join("probe").join("chroma-ids-freeze.tsv"))
            .unwrap_or_default();
        let fz: std::collections::HashSet<&str> = freeze
            .lines()
            .skip(1)
            .filter_map(|l| l.split('\t').next())
            .collect();
        let extra_in_freeze = ours
            .iter()
            .filter(|o| !gs.contains(*o) && fz.contains(*o))
            .count();
        println!("{:<10} {:<7} game {:>5} ours {:>5} matched {:>5} ours-only {:>4} (in the freeze list {extra_in_freeze}) entry errors {} {:?}", e.glb, e.category, game.len(), objs.len(), hit, extra, errors.len(), errors.iter().take(3).collect::<Vec<_>>());
        if std::env::var("CHROMA_IDS").is_ok_and(|v| e.glb == v) {
            for o in objs
                .iter()
                .filter(|o| !gs.contains(o.id.as_str()) && !fz.contains(o.id.as_str()))
                .take(6)
            {
                println!("  ours only: {}", o.id);
            }
            for g in fz
                .iter()
                .filter(|g| {
                    g.contains("(Clone)") && !g.starts_with("GameCore") && !ours.contains(*g)
                })
                .take(6)
            {
                println!("  freeze only: {g}");
            }
        }
    }
    println!("{tot_hit}/{tot_game} game ids listed");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
