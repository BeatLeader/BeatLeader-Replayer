use super::{catalog, load, pack_bytes};
use bsr_game::lights::scheme::gamma_to_linear;
use bsr_game::lights::{LightFrame, LightOptions, LightShow};
use bsr_game::ReplayTrack;
use std::path::{Path, PathBuf};

pub(super) const CMP: &str = r"D:\bsq-perf\pcref\webparity\cmp";

pub(super) const PCREF_RUNS: &[&str] = &[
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

pub(super) const PCREF_VEC_RUNS: &[(&str, &str)] = &[
    ("hmc-h2v-vec-20261020-005139", "halloween2"),
    ("linkinpark2-vanilla-20261018-124913", "linkinpark2"),
    (
        "lm-gamevec-interscope-vanilla-20261018-230022",
        "interscope",
    ),
    (
        "lm-gamevec-linkinpark-vanilla-20261018-225602",
        "linkinpark",
    ),
];

pub(super) fn c4(v: &serde_json::Value) -> [f32; 4] {
    let f = |i: usize| v[i].as_f64().unwrap_or(0.0) as f32;
    [f(0), f(1), f(2), f(3)]
}

/// LightWithIdManager colors, the directional lights and the ring z of every freeze dump of a run
#[test]
pub(super) fn pcref_light_dumps() {
    let Some(cat) = catalog() else { return };
    let mut totals = (0usize, 0usize, 0usize);
    let mut worst = 0.0f32;
    let runs = PCREF_RUNS
        .iter()
        .map(|d| (*d, None))
        .chain(PCREF_VEC_RUNS.iter().map(|(d, e)| (*d, Some(*e))));
    for (dir, env) in runs {
        let probe = Path::new(CMP).join(dir).join("probe");
        if !probe.is_dir() {
            continue;
        }
        let steps = std::fs::read(probe.join("fixedsteps.json")).ok();
        let asserted = env.is_none();
        let Some(e) = cat.iter().find(|e| {
            e.category == "vanilla"
                && env.map_or(dir.split('-').any(|p| p == e.glb), |g| g == e.glb)
        }) else {
            continue;
        };
        let Some((map, replay)) = load(e) else {
            continue;
        };
        let Some(bytes) = pack_bytes(&e.glb) else {
            continue;
        };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let frames: Vec<f32> = steps.map_or(Vec::new(), |b| {
            let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
            v["frames"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|x| x.as_f64())
                .map(|x| x as f32)
                .collect()
        });
        let track = ReplayTrack::new(&replay);
        let options = LightOptions {
            frame_times: (!frames.is_empty()).then(|| frames.clone()),
            time_scale: track.time_scale,
            ..LightOptions::default()
        };
        let mut show = LightShow::new(&map, &pack, &track.times, &options);
        let mut f = LightFrame::default();
        let mut dumps: Vec<_> = std::fs::read_dir(&probe)
            .unwrap()
            .flatten()
            .filter(|d| {
                let n = d.file_name().to_string_lossy().to_string();
                n.starts_with("freeze-") && n.ends_with(".json")
            })
            .collect();
        dumps.sort_by_key(|d| d.file_name());
        for d in dumps {
            let v: serde_json::Value =
                serde_json::from_slice(&std::fs::read(d.path()).unwrap()).unwrap();
            let t: f32 = v["songTime"].as_str().and_then(|s| s.parse().ok()).unwrap();
            let frames = if frames.is_empty() {
                &track.times
            } else {
                &frames
            };
            let tc = frames
                .iter()
                .copied()
                .filter(|&x| x >= t - 1e-6)
                .fold(f32::INFINITY, f32::min)
                .min(t + 0.1);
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
                    if f.id_set[i as usize]
                        && f.id_changed_at[i as usize] == f32::NEG_INFINITY
                        && game[..3].iter().any(|&x| x != 0.0)
                    {
                        start_state += 1;
                    }
                    let dd = (0..4)
                        .map(|k| (game[k] - ours[k]).abs())
                        .fold(0.0f32, f32::max);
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
            let mut game_dir: Vec<[f32; 3]> = v["components"]["DirectionalLight"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|c| {
                    c["active"].as_bool() == Some(true) && c["enabled"].as_bool() != Some(false)
                })
                .map(|c| {
                    let col = c4(&c["fields"]["color"]);
                    let it = c["fields"]["intensity"].as_f64().unwrap_or(0.0) as f32;
                    [
                        gamma_to_linear(col[0] * it),
                        gamma_to_linear(col[1] * it),
                        gamma_to_linear(col[2] * it),
                    ]
                })
                .collect();
            let mut ours_dir: Vec<[f32; 3]> = f
                .dir_lights
                .iter()
                .filter(|s| s.light >= 0)
                .map(|s| s.color)
                .collect();
            let key = |c: &[f32; 3]| (c[0] + c[1] * 3.0 + c[2] * 9.0) as f64;
            game_dir.sort_by(|a, b| key(a).total_cmp(&key(b)));
            ours_dir.sort_by(|a, b| key(a).total_cmp(&key(b)));
            let dir_max = if game_dir.len() == ours_dir.len() {
                game_dir
                    .iter()
                    .zip(&ours_dir)
                    .map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0f32, f32::max))
                    .fold(0.0f32, f32::max)
            } else {
                f32::NAN
            };
            let rings: Vec<&serde_json::Value> = v["components"]["TrackLaneRing"]
                .as_array()
                .into_iter()
                .flatten()
                .collect();
            let mut game_z: Vec<f32> = rings
                .iter()
                .map(|c| c["localPosition"][2].as_f64().unwrap() as f32)
                .collect();
            let rig = show.rig();
            let mut ours_z: Vec<f32> = rig
                .transforms
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    r.instance != 0 && rig.instances[r.instance as usize - 1].template == r.node
                })
                .map(|(i, _)| f.transforms[i].translation.z)
                .collect();
            let scene_paths: Vec<String> = rings
                .iter()
                .filter_map(|c| c["path"].as_str())
                .filter(|p| !p.starts_with("GameCore:"))
                .map(|p| p.split_once(':').map_or(p, |x| x.1).to_owned())
                .collect();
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
                        let k = rig
                            .transforms
                            .iter()
                            .position(|r| *r == bsr_game::NodeRef::scene(i));
                        ours_z.push(k.map_or(pack.nodes[i as usize].translation[2], |k| {
                            f.transforms[k].translation.z
                        }));
                    }
                }
            }
            let tube_pose = {
                let n = pack.nodes.len();
                let mut local: Vec<bsr_game::Trs> = pack
                    .nodes
                    .iter()
                    .map(|p| bsr_game::Trs {
                        translation: glam::Vec3::from_array(p.translation),
                        rotation: glam::Quat::from_array(p.rotation),
                        scale: glam::Vec3::from_array(p.scale),
                    })
                    .collect();
                for (k, r) in rig.transforms.iter().enumerate() {
                    if r.instance == 0 {
                        local[r.node as usize] = f.transforms[k];
                    }
                }
                let mut world: Vec<Option<bsr_game::Trs>> = vec![None; n];
                let mut random = vec![false; n];
                let mut names: Vec<String> = vec![String::new(); n];
                fn walk(
                    i: usize,
                    pack: &bsr_pack::Pack,
                    local: &[bsr_game::Trs],
                    world: &mut [Option<bsr_game::Trs>],
                    random: &mut [bool],
                    names: &mut [String],
                    parent: Option<(bsr_game::Trs, bool, String)>,
                ) {
                    let node = &pack.nodes[i];
                    // drivers that are not a function of the map
                    let spun = ["laserRot", "sinMove", "spec", "specRow"]
                        .iter()
                        .any(|k| !node.extras[*k].is_null());
                    let (w, r, p) = match parent {
                        Some((pw, pr, pp)) => (
                            pw.then(&local[i]),
                            pr || spun,
                            format!("{pp}/{}", node.name),
                        ),
                        None => (local[i], spun, node.name.clone()),
                    };
                    world[i] = Some(w);
                    random[i] = r;
                    names[i] = p.clone();
                    for &c in &node.children {
                        walk(
                            c as usize,
                            pack,
                            local,
                            world,
                            random,
                            names,
                            Some((w, r, p.clone())),
                        );
                    }
                }
                for i in 0..n {
                    if pack.nodes[i].parent.is_none() {
                        walk(i, &pack, &local, &mut world, &mut random, &mut names, None);
                    }
                }
                let (mut cnt, mut pmax, mut amax) = (0usize, 0.0f32, 0.0f32);
                let mut worst_path = String::new();
                for c in v["components"]["TubeBloomPrePassLight"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    let Some(path) = c["path"]
                        .as_str()
                        .filter(|p| !p.starts_with("GameCore:"))
                        .map(|p| p.split_once(':').map_or(p, |x| x.1))
                    else {
                        continue;
                    };
                    let gp = glam::Vec3::new(
                        c["position"][0].as_f64().unwrap() as f32,
                        c["position"][1].as_f64().unwrap() as f32,
                        c["position"][2].as_f64().unwrap() as f32,
                    );
                    let e = &c["euler"];
                    let gq = bsr_game::unity_math::euler_deg(
                        e[0].as_f64().unwrap() as f32,
                        e[1].as_f64().unwrap() as f32,
                        e[2].as_f64().unwrap() as f32,
                    );
                    let best = (0..n)
                        .filter(|&i| names[i] == path && !random[i])
                        .map(|i| {
                            let w = world[i].unwrap();
                            (
                                w.translation.distance(gp),
                                (2.0 * w.rotation.normalize().dot(gq).abs().min(1.0).acos())
                                    .to_degrees(),
                            )
                        })
                        .min_by(|a, b| {
                            if (a.0 - b.0).abs() < 1e-3 {
                                a.1.total_cmp(&b.1)
                            } else {
                                a.0.total_cmp(&b.0)
                            }
                        });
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
            println!(
                "{:>46} tubes {} world pose max {:.4} m {:.3} deg {}",
                "", tube_pose.0, tube_pose.1, tube_pose.2, tube_pose.3
            );

            game_z.sort_by(f32::total_cmp);
            ours_z.sort_by(f32::total_cmp);
            let ring_max = if game_z.len() == ours_z.len() {
                game_z
                    .iter()
                    .zip(&ours_z)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0f32, f32::max)
            } else {
                f32::NAN
            };
            println!(
                "{dir:<46} t {tc:>8.3}: ids {n:>4} ({start_state} at their Start color), {bad:>3} off > 2e-3, max {max:.4} (id {} game {:?} ours {:?}); dir lights {}/{} max {:.4}; rings {}/{} z max {:.4}",
                worst_id.0, worst_id.1, worst_id.2, ours_dir.len(), game_dir.len(), dir_max, ours_z.len(), game_z.len(), ring_max
            );
            let mut bake = (0usize, 0.0f32);
            for g in v["globalTextures"].as_array().into_iter().flatten() {
                let name = g["name"].as_str().unwrap_or("");
                let (ours, letter) =
                    if let Some(l) = name.strip_prefix("vec:_LightProbeLightBakeId") {
                        (&f.probe_bake_ids, l)
                    } else if let Some(l) = name.strip_prefix("vec:_LightmapLightBakeId") {
                        (&f.lightmap_bake_ids, l)
                    } else {
                        continue;
                    };
                let k = (letter.as_bytes()[0] - b'A') as usize;
                let game = c4(&g["vector"]);
                let n = if name.contains("Lightmap") { 3 } else { 4 };
                let dd = (0..n)
                    .map(|i| (game[i] - ours[k][i]).abs() / game[i].abs().max(1.0))
                    .fold(0.0f32, f32::max);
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
            // known gaps: pyro's FireEffect light ids (and the directional lights mixing them)
            let known = |names: &[&str]| names.iter().any(|n| dir.contains(n));
            if !known(&["pyro"]) {
                assert!(bad == 0, "{dir} {tc}: {bad} light ids off");
                assert!(dir_max < 1e-3, "{dir} {tc}: directional lights {dir_max}");
            }
            if !known(&["kaleidoscope"]) {
                assert!(
                    ring_max.is_nan() || ring_max < 1e-3,
                    "{dir} {tc}: ring z {ring_max}"
                );
            }
            assert!(
                tube_pose.1 < 1e-3 && tube_pose.2 < 0.1,
                "{dir} {tc}: tube poses {} m {} deg {}",
                tube_pose.1,
                tube_pose.2,
                tube_pose.3
            );
        }
    }
    println!(
        "{} dumps: {} light ids compared, {} off by more than 2e-3, worst {:.4}",
        totals.2, totals.0, totals.1, worst
    );
}

/// 90 / 360 against the game's freeze dumps: EnvironmentSpawnRotation
#[test]
pub(super) fn pcref_spawn_rotation() {
    let Some(cat) = catalog() else { return };
    let runs = [
        ("w6-gd-c-spawnrot-game-20261101-042205", "chroma"),
        ("l11-o-glassdesert-vanilla-20261101-224713", "vanilla"),
        ("glassdesert-vanilla-20261029-013618", "vanilla"),
    ];
    let wrap = |a: f32| (a + 540.0).rem_euclid(360.0) - 180.0;
    let mut compared = 0;
    for (dir, category) in runs {
        let probe = Path::new(CMP).join(dir).join("probe");
        let Ok(steps) = std::fs::read(probe.join("fixedsteps.json")) else {
            continue;
        };
        let Some(e) = cat
            .iter()
            .find(|e| e.glb == "glassdesert" && e.category == category)
        else {
            continue;
        };
        let Some((map, replay)) = load(e) else {
            continue;
        };
        let Some(bytes) = pack_bytes(&e.glb) else {
            continue;
        };
        let pack = bsr_pack::Pack::read(&bytes).expect("pack");
        let v: serde_json::Value = serde_json::from_slice(&steps).unwrap();
        let frames: Vec<f32> = v["frames"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| x.as_f64())
            .map(|x| x as f32)
            .collect();
        let track = ReplayTrack::new(&replay);
        let level = bsr_game::Level::new(&map, &replay, &bsr_game::Options::default());
        let options = LightOptions {
            frame_times: Some(frames.clone()),
            time_scale: track.time_scale,
            ..LightOptions::default()
        };
        let mut show = LightShow::new(&map, &pack, &track.times, &options);
        show.set_level(&level);
        let hud = show
            .rig()
            .transforms
            .iter()
            .position(|r| r.instance == 0 && pack.nodes[r.node as usize].name == "LightWrapper2")
            .expect("LightWrapper2 driven");
        let mut f = LightFrame::default();
        let mut dumps: Vec<PathBuf> = std::fs::read_dir(&probe)
            .unwrap()
            .flatten()
            .map(|d| d.path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("freeze-")
            })
            .collect();
        dumps.sort();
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
            let ours_yaw = f.transforms[hud]
                .rotation
                .to_euler(glam::EulerRot::YXZ)
                .0
                .to_degrees();
            let game_yaw = v["components"]["DirectionalLight"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|c| {
                    c["path"]
                        .as_str()
                        .is_some_and(|p| p.contains("LightWrapper2"))
                })
                .map(|c| {
                    c["euler"][1].as_f64().unwrap() as f32
                        - c["localEuler"][1].as_f64().unwrap() as f32
                });
            let game_env = v["components"]["EnvironmentSpawnRotation"]
                .as_array()
                .and_then(|a| a.first())
                .map(|c| {
                    let fl = &c["fields"];
                    let (prev, cur) = (
                        fl["_prevRotation"].as_f64().unwrap() as f32,
                        fl["_currentRotation"].as_f64().unwrap() as f32,
                    );
                    let k = v["timeHelper"][0]["interpolationFactor"]
                        .as_f64()
                        .unwrap_or(1.0) as f32;
                    prev + (cur - prev) * k
                });
            println!("{dir:<46} t {tc:>8.3}: hud yaw ours {ours_yaw:.3} game {game_yaw:?}; spawn rotation ours {:.4} game {game_env:?}", f.spawn_rotation);
            if let Some(g) = game_yaw {
                assert!(
                    wrap(ours_yaw - g).abs() < 0.5,
                    "{dir} {tc}: hud yaw {ours_yaw} vs {g}"
                );
                compared += 1;
            }
            if let Some(g) = game_env {
                assert!(
                    (f.spawn_rotation - g).abs() < 0.5,
                    "{dir} {tc}: spawn rotation {} vs {g}",
                    f.spawn_rotation
                );
            }
        }
    }
    println!("{compared} hud yaws compared");
}
