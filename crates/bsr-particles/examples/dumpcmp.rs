//! The particles against a run's freeze dumps: `--pack <bsenv.gz> --run <cmp dir> [--gameclock f]`.

use bsr_particles::{ClockParams, FrameTimes, NodePose, NodeView, ParticleScene, SeedRef};
use glam::{Mat4, Quat, Vec3};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn read_json(p: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())))
        .unwrap()
}

fn r4(x: f64) -> f64 {
    (x * 10000.0).round() / 10000.0
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let pack_path = PathBuf::from(arg(&args, "--pack").expect("--pack"));
    let run = PathBuf::from(arg(&args, "--run").expect("--run"));
    let verbose = args.iter().any(|a| a == "--verbose");
    let bytes = std::fs::read(&pack_path).unwrap();
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw).unwrap();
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
    let mut world = vec![Mat4::IDENTITY; pack.nodes.len()];
    let mut order: Vec<usize> = (0..pack.nodes.len())
        .filter(|&i| pack.nodes[i].parent.is_none())
        .collect();
    let mut k = 0;
    while k < order.len() {
        let i = order[k];
        let n = &pack.nodes[i];
        let local = Mat4::from_scale_rotation_translation(
            Vec3::from(n.scale),
            Quat::from_array(n.rotation),
            Vec3::from(n.translation),
        );
        world[i] = n.parent.map_or(Mat4::IDENTITY, |p| world[p as usize]) * local;
        order.extend(n.children.iter().map(|&c| c as usize));
        k += 1;
    }
    let pose = |node: u32| NodePose {
        world: world[node as usize],
        local_scale: Vec3::from(pack.nodes[node as usize].scale),
        visible: true,
    };

    let mut dumps: Vec<(f64, Value)> = std::fs::read_dir(run.join("probe"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("freeze-"))
        })
        .map(|p| {
            let j = read_json(&p);
            let t = j["songTime"]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .or(j["songTime"].as_f64())
                .unwrap();
            (t, j)
        })
        .collect();
    dumps.sort_by(|a, b| a.0.total_cmp(&b.0));
    let shader_off = |d: &Value, t: f64| -> Option<f64> {
        Some(r4(d["clocks"]["timeSinceLevelLoad"].as_f64()?
            + d["clocks"]["timeHelperOffset"][1].as_f64()?
            - t))
    };
    let first_off = dumps.first().and_then(|(t, d)| shader_off(d, *t));
    let frames = arg(&args, "--gameclock").map(|p| {
        let c = read_json(Path::new(&p));
        let times: Vec<f64> = c["frames"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_f64)
            .collect();
        let mut dt_of = HashMap::new();
        for row in c["detail"].as_array().into_iter().flatten() {
            if let (Some(t), Some(dt)) = (
                row.get(0).and_then(Value::as_f64),
                row.get(1).and_then(Value::as_f64),
            ) {
                dt_of.insert((t as f32).to_bits(), dt);
            }
        }
        let dts = times
            .iter()
            .map(|t| {
                dt_of
                    .get(&(*t as f32).to_bits())
                    .copied()
                    .unwrap_or(f64::NAN)
            })
            .collect();
        FrameTimes {
            times,
            delta_times: dts,
            freeze_time: None,
        }
    });
    for (t, d) in &dumps {
        let systems: Vec<&Value> = d["components"]["ParticleSystem"]
            .as_array()
            .map(|a| a.iter().collect())
            .unwrap_or_default();
        let env: Vec<&&Value> = {
            let mut e: Vec<&&Value> = systems
                .iter()
                .filter(|s| {
                    let p = s["path"].as_str().unwrap_or("");
                    p.split(':').next().unwrap_or("").ends_with("Environment")
                        && s["particles"]["isPlaying"].as_bool() == Some(true)
                        && !p.contains("/SaberBurnMarksParticles/")
                })
                .collect();
            e.sort_by_key(|s| {
                if s["path"].as_str().unwrap_or("").ends_with("/BigSmokePS") {
                    0
                } else {
                    1
                }
            });
            e
        };
        let mut clock = ClockParams {
            shader_clock_offset: shader_off(d, *t),
            ..Default::default()
        };
        if let (Some(a), Some(b)) = (clock.shader_clock_offset, first_off) {
            clock.harness_drift = r4(a - b);
        }
        if let Some(e0) = env.first() {
            let phase = e0["particles"]["time"].as_f64().unwrap() - t;
            let scene_t = d["timeHelper"][0]["time"].as_f64().map_or(phase, |x| x - t);
            clock.particle_clock_offset = Some(r4(phase + 5.0 * ((scene_t - phase) / 5.0).round()));
            if let Some(rf) = env.iter().find(|s| {
                s["particles"]["list"]
                    .as_array()
                    .is_some_and(|l| !l.is_empty())
            }) {
                let name = rf["path"]
                    .as_str()
                    .unwrap()
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .to_string();
                let age = rf["particles"]["list"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|p| p["age"].as_f64())
                    .fold(f64::INFINITY, f64::min);
                clock.reference = Some((name, r4(age)));
            }
        }
        let mut seeds: HashMap<String, SeedRef> = HashMap::new();
        for s in &systems {
            let path = s["path"].as_str().unwrap_or("");
            let (scene_name, sys_path) = path.split_once(':').unwrap_or(("", path));
            let p = &s["particles"];
            let parts: Vec<[f64; 4]> = p["list"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|q| q.get("localPos").is_some() && q.get("rot").is_some())
                .map(|q| {
                    [
                        q["age"].as_f64().unwrap(),
                        q["life"].as_f64().unwrap(),
                        q["size"].as_f64().unwrap(),
                        q["rot"].as_f64().unwrap(),
                    ]
                })
                .collect();
            if !scene_name.ends_with("Environment")
                || p["isPlaying"].as_bool() != Some(true)
                || parts.is_empty()
                || seeds.contains_key(sys_path)
            {
                continue;
            }
            seeds.insert(
                sys_path.to_string(),
                SeedRef {
                    seed: p["randomSeed"].as_u64().map(|x| x as u32),
                    particles: parts,
                },
            );
        }
        let mut scene = ParticleScene::new(&views, true, 1);
        for i in 0..scene.systems.len() {
            scene.set_drawn(i, true);
        }
        scene.clock = clock.clone();
        let mut fr = frames.clone();
        if let Some(f) = &mut fr {
            f.freeze_time = Some(*t);
        }
        let log = scene.setup_game_random(*t, Some(&seeds), fr.as_ref());
        println!("== t {t:.3} clock {:?}", clock);
        for l in &log {
            println!("   {l}");
        }
        scene.debug = Some(Vec::new());
        let (mut out, mut ranges) = (Vec::new(), Vec::new());
        out.clear();
        scene.frame(*t, &pose, &mut out, &mut ranges);
        let dbg = scene.debug.take().unwrap();
        for s in &systems {
            let path = s["path"].as_str().unwrap_or("");
            let (scene_name, sys_path) = path.split_once(':').unwrap_or(("", path));
            if !scene_name.ends_with("Environment") || path.contains("SaberBurnMark") {
                continue;
            }
            let Some(si) = scene.systems.iter().position(|x| x.path == sys_path) else {
                println!("  {sys_path}: no simulated system");
                continue;
            };
            let space_world = s["particles"]["simulationSpace"].as_str() == Some("World");
            let ours: Vec<_> = dbg.iter().filter(|x| x.0 == si).collect();
            let list = s["particles"]["list"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let count = s["particles"]["particleCount"].as_u64().unwrap_or(0);
            let (mut matched, mut dpos, mut dsize, mut drot, mut dcol) =
                (0, 0f64, 0f64, 0f64, 0f64);
            for q in &list {
                let (age, life) = (q["age"].as_f64().unwrap(), q["life"].as_f64().unwrap());
                let best = ours.iter().min_by(|a, b| {
                    let da = (a.1.age - age).abs() + (a.1.life - life).abs();
                    let db = (b.1.age - age).abs() + (b.1.life - life).abs();
                    da.total_cmp(&db)
                });
                let Some(b) = best else { continue };
                if (b.1.age - age).abs() > 1e-3 || (b.1.life - life).abs() > 1e-3 {
                    if verbose {
                        println!(
                            "    unmatched age {age:.4} life {life:.4} (nearest {:.4} / {:.4})",
                            b.1.age, b.1.life
                        );
                    }
                    continue;
                }
                matched += 1;
                // a Local system's simulation-space position is the probe's `localPos`
                let key = if space_world { "pos" } else { "localPos" };
                let gp: Vec<f64> = q[key]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_f64().unwrap())
                    .collect();
                let mp = if space_world { b.3 } else { b.2.position };
                let e =
                    ((mp[0] - gp[0]).powi(2) + (mp[1] - gp[1]).powi(2) + (mp[2] - gp[2]).powi(2))
                        .sqrt();
                dpos = dpos.max(e);
                dsize = dsize.max((b.2.size[0] - q["size"].as_f64().unwrap()).abs());
                let rd = b.2.rotation.to_degrees() - q["rot"].as_f64().unwrap();
                drot = drot.max(((rd % 360.0 + 540.0) % 360.0 - 180.0).abs());
                let gc: Vec<f64> = q["color"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_f64().unwrap())
                    .collect();
                for c in 0..4 {
                    dcol = dcol.max((b.2.color[c] - gc[c]).abs());
                }
                if verbose {
                    println!(
                        "    age {age:.4} life {life:.4}: pos ours {:.4?} game {:.4?} |d| {e:.5}",
                        mp, gp
                    );
                }
            }
            println!(
                "  {sys_path}: game {count} alive ({} dumped), ours {}; matched {matched}/{}: max |pos| {dpos:.5} m, size {dsize:.5}, rot {drot:.3}°, color {dcol:.4}",
                list.len(),
                ours.len(),
                list.len()
            );
        }
    }
}
