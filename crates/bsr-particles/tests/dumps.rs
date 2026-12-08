//! The simulation against the pcref runs' freeze dumps (skipped without D:\bsq-perf\pcref).

use bsr_particles::{ClockParams, FrameTimes, NodePose, NodeView, ParticleScene, SeedRef};
use glam::{Mat4, Quat, Vec3};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

fn r4(x: f64) -> f64 {
    (x * 10000.0).round() / 10000.0
}

fn load_pack(env: &str) -> Option<Vec<u8>> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/envs")
        .join(format!("{env}.bsenv.gz"));
    let bytes = std::fs::read(p).ok()?;
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw).ok()?;
    Some(raw)
}

fn rest_worlds(pack: &bsr_pack::Pack) -> Vec<Mat4> {
    let mut world = vec![Mat4::IDENTITY; pack.nodes.len()];
    let mut order: Vec<usize> = (0..pack.nodes.len())
        .filter(|&i| pack.nodes[i].parent.is_none())
        .collect();
    let mut k = 0;
    while k < order.len() {
        let i = order[k];
        let n = &pack.nodes[i];
        world[i] = n.parent.map_or(Mat4::IDENTITY, |p| world[p as usize])
            * Mat4::from_scale_rotation_translation(
                Vec3::from(n.scale),
                Quat::from_array(n.rotation),
                Vec3::from(n.translation),
            );
        order.extend(n.children.iter().map(|&c| c as usize));
        k += 1;
    }
    world
}

/// (env, the run's cmp folder, a pair's folder with gameclock.json)
const RUNS: &[(&str, &str, &str)] = &[
    (
        "metallica",
        "metallica-vanilla-20261029-035759",
        "w10-rz7-metallica-vanilla-20261104-042138",
    ),
    (
        "queen",
        "queen-vanilla-20261029-053402",
        "w8-vre-queen-vanilla-20261101-141119",
    ),
    (
        "britney",
        "britney-vanilla-20261028-231727",
        "w8-vre-britney-vanilla-20261101-141452",
    ),
    (
        "lizzo",
        "lizzo-vanilla-20261029-034600",
        "w7-sc-lizzo-vanilla-20261101-040547",
    ),
];

#[test]
fn particles_match_game_dumps() {
    let cmp = Path::new(r"D:\bsq-perf\pcref\webparity\cmp");
    if !cmp.exists() {
        eprintln!("no pcref data: skipped");
        return;
    }
    for &(env, run, pair) in RUNS {
        let Some(raw) = load_pack(env) else { continue };
        let pack = bsr_pack::Pack::read(&raw).unwrap();
        let views: Vec<NodeView> = pack
            .nodes
            .iter()
            .map(|n| NodeView {
                name: &n.name,
                parent: n.parent,
                extras: &n.extras,
            })
            .collect();
        let world = rest_worlds(&pack);
        let pose = |node: u32| NodePose {
            world: world[node as usize],
            local_scale: Vec3::from(pack.nodes[node as usize].scale),
            visible: true,
        };
        let clock: Value =
            serde_json::from_slice(&std::fs::read(cmp.join(pair).join("gameclock.json")).unwrap())
                .unwrap();
        let times: Vec<f64> = clock["frames"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_f64)
            .collect();
        let mut dt_of = HashMap::new();
        for row in clock["detail"].as_array().into_iter().flatten() {
            if let (Some(t), Some(dt)) = (
                row.get(0).and_then(Value::as_f64),
                row.get(1).and_then(Value::as_f64),
            ) {
                dt_of.insert((t as f32).to_bits(), dt);
            }
        }
        let dts: Vec<f64> = times
            .iter()
            .map(|t| {
                dt_of
                    .get(&(*t as f32).to_bits())
                    .copied()
                    .unwrap_or(f64::NAN)
            })
            .collect();
        let mut dumps: Vec<(f64, Value)> = std::fs::read_dir(cmp.join(run).join("probe"))
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("freeze-"))
            })
            .map(|p| {
                let j: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
                (
                    j["songTime"]
                        .as_str()
                        .and_then(|s| s.parse().ok())
                        .or(j["songTime"].as_f64())
                        .unwrap(),
                    j,
                )
            })
            .collect();
        dumps.sort_by(|a, b| a.0.total_cmp(&b.0));
        let off = |d: &Value, t: f64| {
            r4(d["clocks"]["timeSinceLevelLoad"].as_f64().unwrap()
                + d["clocks"]["timeHelperOffset"][1].as_f64().unwrap()
                - t)
        };
        let first = off(&dumps[0].1, dumps[0].0);
        for (t, d) in &dumps {
            let systems = d["components"]["ParticleSystem"].as_array().unwrap();
            let mut env_sys: Vec<&Value> = systems
                .iter()
                .filter(|s| {
                    let p = s["path"].as_str().unwrap_or("");
                    p.split(':').next().unwrap().ends_with("Environment")
                        && s["particles"]["isPlaying"].as_bool() == Some(true)
                        && !p.contains("/SaberBurnMarksParticles/")
                })
                .collect();
            env_sys.sort_by_key(|s| {
                if s["path"].as_str().unwrap().ends_with("/BigSmokePS") {
                    0
                } else {
                    1
                }
            });
            let shader = off(d, *t);
            let mut c = ClockParams {
                shader_clock_offset: Some(shader),
                harness_drift: r4(shader - first),
                ..Default::default()
            };
            let e0 = env_sys[0];
            let phase = e0["particles"]["time"].as_f64().unwrap() - t;
            let scene_t = d["timeHelper"][0]["time"].as_f64().map_or(phase, |x| x - t);
            c.particle_clock_offset = Some(r4(phase + 5.0 * ((scene_t - phase) / 5.0).round()));
            let rf = env_sys
                .iter()
                .find(|s| {
                    s["particles"]["list"]
                        .as_array()
                        .is_some_and(|l| !l.is_empty())
                })
                .unwrap();
            let age = rf["particles"]["list"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|p| p["age"].as_f64())
                .fold(f64::INFINITY, f64::min);
            c.reference = Some((
                rf["path"]
                    .as_str()
                    .unwrap()
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .to_string(),
                r4(age),
            ));
            let mut seeds = HashMap::new();
            for s in systems {
                let (scene_name, path) = s["path"].as_str().unwrap().split_once(':').unwrap();
                let parts: Vec<[f64; 4]> = s["particles"]["list"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|q| q.get("localPos").is_some())
                    .map(|q| {
                        [
                            q["age"].as_f64().unwrap(),
                            q["life"].as_f64().unwrap(),
                            q["size"].as_f64().unwrap(),
                            q["rot"].as_f64().unwrap(),
                        ]
                    })
                    .collect();
                if scene_name.ends_with("Environment")
                    && s["particles"]["isPlaying"].as_bool() == Some(true)
                    && !parts.is_empty()
                    && !seeds.contains_key(path)
                {
                    seeds.insert(
                        path.to_string(),
                        SeedRef {
                            seed: s["particles"]["randomSeed"].as_u64().map(|x| x as u32),
                            particles: parts,
                        },
                    );
                }
            }
            let mut scene = ParticleScene::new(&views, true, 1);
            for i in 0..scene.systems.len() {
                scene.set_drawn(i, true);
            }
            scene.clock = c;
            let ft = FrameTimes {
                times: times.clone(),
                delta_times: dts.clone(),
                freeze_time: Some(*t),
            };
            scene.setup_game_random(*t, Some(&seeds), Some(&ft));
            scene.debug = Some(Vec::new());
            let (mut out, mut ranges) = (Vec::new(), Vec::new());
            scene.frame(*t, &pose, &mut out, &mut ranges);
            let dbg = scene.debug.take().unwrap();
            for s in &env_sys {
                let path = s["path"].as_str().unwrap().split_once(':').unwrap().1;
                let Some(si) = scene.systems.iter().position(|x| x.path == path) else {
                    continue;
                };
                let world_space = s["particles"]["simulationSpace"].as_str() == Some("World");
                let ours: Vec<_> = dbg.iter().filter(|x| x.0 == si).collect();
                let list = s["particles"]["list"].as_array().unwrap();
                let mut matched = 0;
                for q in list {
                    let (age, life) = (q["age"].as_f64().unwrap(), q["life"].as_f64().unwrap());
                    let Some(b) = ours
                        .iter()
                        .find(|o| (o.1.age - age).abs() <= 1e-3 && (o.1.life - life).abs() <= 1e-3)
                    else {
                        continue;
                    };
                    let key = if world_space { "pos" } else { "localPos" };
                    let gp: Vec<f64> = q[key]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|v| v.as_f64().unwrap())
                        .collect();
                    let mp = if world_space { b.3 } else { b.2.position };
                    let e = ((mp[0] - gp[0]).powi(2)
                        + (mp[1] - gp[1]).powi(2)
                        + (mp[2] - gp[2]).powi(2))
                    .sqrt();
                    // 0.02 m on 150 m star shells (float32 game positions)
                    let tol = 2e-3_f64.max(1e-4 * gp.iter().map(|v| v.abs()).fold(0.0, f64::max));
                    assert!(e < tol, "{env} {t} {path}: particle age {age} off by {e} m");
                    matched += 1;
                }
                assert!(
                    matched == list.len(),
                    "{env} {t} {path}: {matched}/{} dumped particles found",
                    list.len()
                );
                let count = s["particles"]["particleCount"].as_u64().unwrap() as usize;
                assert!(
                    ours.len().abs_diff(count) <= 1,
                    "{env} {t} {path}: {} alive vs the game's {count}",
                    ours.len()
                );
            }
        }
    }
}

#[test]
fn seek_pure() {
    for env in ["daftpunk", "billie", "bts", "dragons2"] {
        let Some(raw) = load_pack(env) else { continue };
        let pack = bsr_pack::Pack::read(&raw).unwrap();
        let views: Vec<NodeView> = pack
            .nodes
            .iter()
            .map(|n| NodeView {
                name: &n.name,
                parent: n.parent,
                extras: &n.extras,
            })
            .collect();
        let world = rest_worlds(&pack);
        let pose = |node: u32| NodePose {
            world: world[node as usize],
            local_scale: Vec3::from(pack.nodes[node as usize].scale),
            visible: true,
        };
        let mut scene = ParticleScene::new(&views, false, 7);
        for i in 0..scene.systems.len() {
            scene.set_drawn(i, true);
        }
        let (mut out, mut ranges) = (Vec::new(), Vec::new());
        let mut at = |t: f64, scene: &mut ParticleScene| -> Vec<[u32; 4]> {
            out.clear();
            scene.frame(t, &pose, &mut out, &mut ranges);
            out.iter().map(|r| r.map(f32::to_bits)).collect()
        };
        let mut played = Vec::new();
        for f in 0..180 {
            let r = at(40.0 + f as f64 / 90.0, &mut scene);
            if f == 90 {
                played = r;
            }
        }
        at(130.0, &mut scene);
        assert!(
            at(41.0, &mut scene) == played,
            "{env}: a seek back differs from the played frame"
        );
        let mut fresh = ParticleScene::new(&views, false, 7);
        for i in 0..fresh.systems.len() {
            fresh.set_drawn(i, true);
        }
        assert!(
            at(41.0, &mut fresh) == played,
            "{env}: a fresh scene differs from the played frame"
        );
    }
}
