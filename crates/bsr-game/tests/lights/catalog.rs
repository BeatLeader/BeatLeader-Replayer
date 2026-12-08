use super::pcref_chroma::map_end;
use super::{catalog, finite, load, pack_bytes, CatalogEntry};
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::LoadedMap;
use bsr_game::lights::{LightFrame, LightOptions, LightShow};
use bsr_game::ReplayTrack;
use std::time::Instant;

pub(super) struct Report {
    pub(super) units: usize,
    pub(super) transforms: usize,
    pub(super) ids_set: usize,
    pub(super) lit_max: usize,
    pub(super) setup_ms: f64,
    pub(super) frames: usize,
    pub(super) us_mean: f64,
    pub(super) us_max: f64,
    pub(super) max_at: f64,
    pub(super) seeks: usize,
}

pub(super) fn check(e: &CatalogEntry, hz: f64, failures: &mut Vec<String>) -> Option<Report> {
    let (map, replay) = load(e)?;
    let bytes = pack_bytes(&e.glb)?;
    let pack = bsr_pack::Pack::read(&bytes).expect("pack");
    let track = ReplayTrack::new(&replay);
    let options = LightOptions {
        time_scale: track.time_scale,
        ..LightOptions::default()
    };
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
        if frames > 0 && us > max {
            max = us;
            max_at = s;
        }
        frames += 1;
        if let Err(err) = finite(&f) {
            failures.push(format!(
                "{} {}: non-finite at {s:.3}: {err}",
                e.score_id, e.glb
            ));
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
    let n = keep.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| (i * 7919) % n.max(1));
    let mut g = LightFrame::default();
    for &i in &order {
        let (t, ref want) = keep[i];
        seeker.frame(t, &mut g);
        if &g != want {
            let what = if g.id_colors != want.id_colors {
                let id = (0..g.id_colors.len())
                    .find(|&j| g.id_colors[j] != want.id_colors[j])
                    .unwrap();
                format!("id {id}: {:?} vs {:?}", g.id_colors[id], want.id_colors[id])
            } else if g.transforms != want.transforms {
                let j = (0..g.transforms.len())
                    .find(|&j| g.transforms[j] != want.transforms[j])
                    .unwrap();
                format!(
                    "transform {j} {:?}: {:?} vs {:?}",
                    seeker.rig().transforms[j],
                    g.transforms[j],
                    want.transforms[j]
                )
            } else {
                "other fields".to_owned()
            };
            failures.push(format!(
                "{} {}: seek to {t:.3} differs: {what}",
                e.score_id, e.glb
            ));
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

pub(super) fn run(entries: &[CatalogEntry], hz: f64) {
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
    println!(
        "{done}/{} replays; frame mean {:.1} us (worst replay {:.1}), worst frame {:.1} us",
        entries.len(),
        sum_mean / done.max(1) as f64,
        worst_mean,
        worst_max
    );
    assert!(
        failures.is_empty(),
        "{} failure(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

pub(super) fn vanilla() -> Vec<CatalogEntry> {
    catalog().map_or(Vec::new(), |c| {
        c.into_iter().filter(|e| e.category == "vanilla").collect()
    })
}

#[test]
#[ignore]
pub(super) fn split_tables_equal_whole_pack() {
    let Some(cat) = catalog() else { return };
    let mut checked = 0;
    for e in &cat {
        let Some((map, replay)) = load(e) else {
            continue;
        };
        let Some(bytes) = pack_bytes(&e.glb) else {
            continue;
        };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let mut taken = bsr_pack::Pack::read(&bytes).expect("pack");
        let extras: Vec<serde_json::Value> = taken
            .nodes
            .iter_mut()
            .map(|n| std::mem::take(&mut n.extras))
            .collect();
        let lighting = taken.env_data["lighting"].take();
        let light_id_table = taken
            .env_data
            .get_mut("lightIdTable")
            .map(serde_json::Value::take);
        let tables = bsr_game::lights::EnvTables {
            nodes: &taken.nodes,
            extras: Some(&extras),
            meshes: &taken.meshes,
            materials: &taken.materials,
            lighting: &lighting,
            light_id_table: light_id_table.as_ref(),
        };
        let track = ReplayTrack::new(&replay);
        let options = LightOptions {
            time_scale: track.time_scale,
            ..LightOptions::default()
        };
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

#[test]
#[ignore]
pub(super) fn sliced_setup_equals_whole() {
    let Some(cat) = catalog() else { return };
    let (mut checked, mut max_steps) = (0, 0);
    for e in &cat {
        let Some((map, replay)) = load(e) else {
            continue;
        };
        let Some(bytes) = pack_bytes(&e.glb) else {
            continue;
        };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let mut taken = bsr_pack::Pack::read(&bytes).expect("pack");
        let extras: Vec<serde_json::Value> = taken
            .nodes
            .iter_mut()
            .map(|n| std::mem::take(&mut n.extras))
            .collect();
        let lighting = taken.env_data["lighting"].take();
        let light_id_table = taken
            .env_data
            .get_mut("lightIdTable")
            .map(serde_json::Value::take);
        let tables = bsr_game::lights::EnvTables {
            nodes: &taken.nodes,
            extras: Some(&extras),
            meshes: &taken.meshes,
            materials: &taken.materials,
            lighting: &lighting,
            light_id_table: light_id_table.as_ref(),
        };
        let track = ReplayTrack::new(&replay);
        let options = LightOptions {
            time_scale: track.time_scale,
            ..LightOptions::default()
        };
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
            assert!(
                a == b,
                "{} {}: frames differ at {t:.2} ({steps} steps)",
                e.score_id,
                e.glb
            );
        }
        checked += 1;
    }
    println!("{checked} replays: sliced setup = whole (up to {max_steps} steps)");
}

#[test]
pub(super) fn vanilla_smoke() {
    let pick = ["bigmirror", "billie", "weave", "timbaland", "skrillex"];
    let entries: Vec<CatalogEntry> = vanilla()
        .into_iter()
        .filter(|e| pick.contains(&e.glb.as_str()))
        .collect();
    run(&entries, 30.0);
}

#[test]
#[ignore]
pub(super) fn vanilla_catalog() {
    run(&vanilla(), 60.0);
}

pub(super) fn modded() -> Vec<CatalogEntry> {
    catalog().map_or(Vec::new(), |c| {
        c.into_iter().filter(|e| e.category != "vanilla").collect()
    })
}

/// Chroma light switches on a few maps (targeted lightIDs, gradients, v2 legacy colors), at 30 Hz.
#[test]
pub(super) fn chroma_smoke() {
    let pick = [
        ("billie", "chroma"),
        ("bigmirror", "chroma"),
        ("thefirst", "noodle"),
        ("monstercat", "chroma"),
    ];
    let entries: Vec<CatalogEntry> = modded()
        .into_iter()
        .filter(|e| pick.iter().any(|(g, c)| e.glb == *g && e.category == *c))
        .collect();
    run(&entries, 30.0);
}

/// Every Chroma / Noodle replay of the catalog at 60 Hz.
#[test]
#[ignore]
pub(super) fn chroma_catalog() {
    run(&modded(), 60.0);
}

#[test]
pub(super) fn extend_frames_equals_rebuild() {
    let pick = [
        ("grid", "vanilla"),
        ("billie", "vanilla"),
        ("weave", "vanilla"),
        ("bigmirror", "chroma"),
        ("thefirst", "noodle"),
        ("timbaland", "chroma"),
    ];
    let entries: Vec<CatalogEntry> = catalog().map_or(Vec::new(), |c| {
        c.into_iter()
            .filter(|e| pick.iter().any(|(g, k)| e.glb == *g && e.category == *k))
            .collect()
    });
    for e in &entries {
        let Some((map, replay)) = load(e) else {
            continue;
        };
        let Some(bytes) = pack_bytes(&e.glb) else {
            continue;
        };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let track = ReplayTrack::new(&replay);
        let options = LightOptions {
            time_scale: track.time_scale,
            ..LightOptions::default()
        };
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
            assert!(
                a == b,
                "{} {}: extended show differs at {s:.3}",
                e.score_id,
                e.glb
            );
            s += 0.37;
        }
        println!(
            "{:<10} {:<8} setup {setup:>7.1} ms, extend_frames {extend:>6.1} ms",
            e.glb, e.category
        );
    }
}

/// The catalog maps whose Chroma `duplicate`s copy ring managers with their rings
#[test]
#[ignore]
pub(super) fn ring_copies_catalog() {
    let mut maps: Vec<(String, LoadedMap, String)> = Vec::new();
    for e in &modded() {
        if let Some((map, _)) = load(e) {
            maps.push((
                format!("{} {} {}", e.glb, e.category, e.score_id),
                map,
                e.glb.clone(),
            ));
        }
    }
    if let Ok(spec) = std::env::var("RING_COPIES_ZIP") {
        let p: Vec<&str> = spec.split(';').collect();
        let files =
            MapFiles::from_entries(read_zip(&std::fs::read(p[0]).expect("zip")).expect("zip"));
        maps.push((
            format!("{} (RING_COPIES_ZIP)", p[3]),
            files.load(p[1], p[2]).expect("map").expect("complete"),
            p[3].to_string(),
        ));
    }
    let (mut with, mut scanned, mut failures) = (0, 0, Vec::new());
    for (name, map, glb) in &maps {
        let Some(bytes) = pack_bytes(glb) else {
            continue;
        };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let frames: Vec<f32> = (0..(map_end(map) * 30.0) as usize)
            .map(|i| i as f32 / 30.0)
            .collect();
        let mut show = LightShow::new(map, &pack, &frames, &LightOptions::default());
        let rig = show.rig().clone();
        scanned += 1;
        let copied: Vec<usize> = (0..rig.instances.len())
            .filter(|&k| {
                rig.instances[k].parent_instance != 0 && rig.instances[k].manager != u32::MAX
            })
            .collect();
        let dups = rig
            .instances
            .iter()
            .filter(|i| i.manager == u32::MAX && i.index == u32::MAX)
            .count();
        if copied.is_empty() {
            if dups > 0 {
                println!("{name}: {dups} duplicates, no ring manager copied");
            }
            continue;
        }
        with += 1;
        let managers: std::collections::BTreeSet<u32> =
            copied.iter().map(|&k| rig.instances[k].manager).collect();
        let units = rig
            .units
            .iter()
            .filter(|u| {
                u.target.instance != 0 && copied.contains(&(u.target.instance as usize - 1))
            })
            .count();
        let names: Vec<String> = managers
            .iter()
            .take(4)
            .map(|&m| {
                pack.nodes[rig.ring_managers[m as usize].node as usize]
                    .name
                    .clone()
            })
            .collect();
        println!("{name}: {} copied managers ({} scene), {} copied rings, {units} light units in them; sources {names:?}", managers.len(), rig.ring_managers.len() - managers.len(), copied.len());
        let mut f = LightFrame::default();
        for &t in frames.iter().step_by(15) {
            show.frame(t as f64, &mut f);
            if let Some(i) = f.transforms.iter().position(|x| !x.is_finite()) {
                failures.push(format!("{name} t {t}: transform {i} {:?}", f.transforms[i]));
                break;
            }
        }
        // RING_COPIES_IDS=<the RING_COPIES_ZIP run's chroma-ids-freeze.tsv>
        if let (Some(tsv), true) = (
            std::env::var("RING_COPIES_IDS").ok(),
            name.ends_with("(RING_COPIES_ZIP)"),
        ) {
            let text = std::fs::read_to_string(tsv).expect("tsv");
            let game: Vec<&str> = text
                .lines()
                .skip(1)
                .filter_map(|l| l.split('\t').next())
                .collect();
            let (objs, _) = show.env_objects();
            let ours: std::collections::HashSet<&str> =
                objs.iter().map(|o| o.id.as_str()).collect();
            let copied: Vec<&str> = objs
                .iter()
                .filter(|o| {
                    o.node.instance != 0
                        && rig
                            .instances
                            .get(o.node.instance as usize - 1)
                            .is_some_and(|i| i.parent_instance != 0)
                })
                .map(|o| o.id.as_str())
                .collect();
            let in_game: std::collections::HashSet<&str> = game.iter().copied().collect();
            let theirs: Vec<&&str> = game
                .iter()
                .filter(|g| g.contains("TrackLaneRingsR") && g.matches("(Clone)").count() >= 2)
                .collect();
            println!("  ids: ours {} under copied rings, {} of them in the game's list; the game's {} ring-copy ids, {} of them ours; first ours-only {:?}, first game-only {:?}",
                copied.len(), copied.iter().filter(|c| in_game.contains(*c)).count(), theirs.len(), theirs.iter().filter(|g| ours.contains(**g)).count(),
                copied.iter().find(|c| !in_game.contains(*c)), theirs.iter().find(|g| !ours.contains(**g)));
        }
    }
    println!(
        "{scanned} maps scanned ({} loaded), {with} copy ring managers",
        maps.len()
    );
    assert!(failures.is_empty(), "{failures:#?}");
}
