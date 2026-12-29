//! Particle cost: `--example psys_bench -- <windows bundle> <prefab> <time>[,<time>...]`.
use bsr_vivify::pack::{Pack, Request};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let prefab = args[2].to_ascii_lowercase();
    let times: Vec<f64> = args[3].split(',').map(|t| t.parse().unwrap()).collect();
    let req = Request {
        prefabs: vec![prefab.clone()],
        ..Default::default()
    };
    let start = std::time::Instant::now();
    let now = move || start.elapsed().as_secs_f64() * 1000.0;
    let win = std::fs::read(&args[1]).unwrap();
    let mut p =
        Pack::from_vec(bsr_vivify::convert::convert(&win, None, &req, &now).unwrap()).unwrap();
    p.load_all().unwrap();
    let nodes = &p.tables.prefabs[&prefab];
    let extras: Vec<serde_json::Value> = nodes
        .iter()
        .map(|n| {
            n.particle.as_ref().map_or(
                serde_json::Value::Null,
                |pt| serde_json::json!({"psys": pt.tag}),
            )
        })
        .collect();
    let views: Vec<bsr_particles::NodeView> = nodes
        .iter()
        .zip(&extras)
        .map(|(n, e)| bsr_particles::NodeView {
            name: &n.name,
            parent: n.parent.map(|p| p as u32),
            extras: e,
        })
        .collect();
    let drawn: Vec<usize> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            n.particle.as_ref().is_some_and(|pt| {
                (pt.material.is_some() && pt.tag["renderer"]["m_RenderMode"].as_i64() != Some(5))
                    || pt.trail_material.is_some()
            })
        })
        .map(|(i, _)| i)
        .collect();
    let pose = |_n: u32| bsr_particles::NodePose {
        world: glam::Mat4::IDENTITY,
        local_scale: glam::Vec3::ONE,
        visible: true,
    };
    let t = &p.tables;
    let activation = |ni: usize, x: f32| -> f32 {
        let mut best = 0f32;
        let mut k = Some(ni);
        while let Some(n) = k {
            for a in nodes.iter().filter_map(|nd| nd.animator.as_ref()) {
                let Some(hash) = a.paths.iter().find(|(_, m)| *m == n).map(|(h, _)| *h) else {
                    continue;
                };
                let Some(c) = a.controller else { continue };
                for l in &t.controllers[c].layers {
                    let st = &l.states[l.default_state];
                    let Some(ci) = st.clip else { continue };
                    let clip = &t.clips[ci];
                    for cv in clip.curves.iter().filter(|cv| {
                        cv.path == hash && cv.target == bsr_vivify::pack::AnimTarget::Active
                    }) {
                        if let Some(r) =
                            bsr_vivify::runtime::clip::last_rise(clip, st, &p.floats(cv.keys), x)
                        {
                            best = best.max(r);
                        }
                    }
                }
            }
            k = nodes[n].parent;
        }
        best
    };
    for &x in &times {
        let acts: Vec<String> = drawn
            .iter()
            .map(|&ni| format!("{}@{:.2}", nodes[ni].name, activation(ni, x as f32)))
            .collect();
        println!("t {x}: activation {acts:?}");
    }
    if args.iter().any(|a| a == "--curves") {
        for &ni in &drawn {
            let mut k = Some(ni);
            while let Some(n) = k {
                for a in nodes.iter().filter_map(|nd| nd.animator.as_ref()) {
                    let Some(hash) = a.paths.iter().find(|(_, m)| *m == n).map(|(h, _)| *h) else {
                        continue;
                    };
                    let Some(c) = a.controller else { continue };
                    for l in &t.controllers[c].layers {
                        let st = &l.states[l.default_state];
                        let Some(ci) = st.clip else { continue };
                        let clip = &t.clips[ci];
                        for cv in clip.curves.iter().filter(|cv| {
                            cv.path == hash && cv.target == bsr_vivify::pack::AnimTarget::Active
                        }) {
                            let keys = p.floats(cv.keys);
                            let kv: Vec<String> = keys
                                .chunks(5)
                                .map(|q| format!("({:.2},{})", q[0], q[4]))
                                .collect();
                            println!("  {} <- node {} {:?}: state {:?} speed {} looped {} clip {:?} {:.2}-{:.2} looped {}: {}", nodes[ni].name, n, nodes[n].name, st.name, st.speed, st.looped, clip.name, clip.start, clip.stop, clip.looped, kv.join(" "));
                        }
                    }
                }
                k = nodes[n].parent;
            }
        }
    }
    for &t in &times {
        let mut scene = bsr_particles::ParticleScene::new(&views, false, 12345);
        scene.set_death_subemitters(true);
        scene.set_orbital(!args.iter().any(|a| a == "--no-orbital"));
        scene.set_limit_velocity(!args.iter().any(|a| a == "--no-limit"));
        for &ni in &drawn {
            if let Some(&s) = scene.systems_of(ni as u32).first() {
                scene.set_drawn(s, true);
                let pt = nodes[ni].particle.as_ref().unwrap();
                scene.set_trails(
                    s,
                    pt.trail_material.is_some() && !args.iter().any(|a| a == "--no-trails"),
                );
                if scene.systems[s].render.custom_streams.is_some() {
                    scene.set_stream_data(s, true);
                }
            }
        }
        let (mut recs, mut ranges) = (Vec::new(), Vec::new());
        for (pass, tt) in [("cold", t), ("warm", t + 1.0 / 90.0)] {
            for &ni in &drawn {
                scene.set_control_time(ni as u32, Some(tt));
            }
            recs.clear();
            let t0 = std::time::Instant::now();
            scene.frame(tt, &pose, &mut recs, &mut ranges);
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let counts: Vec<String> = drawn
                .iter()
                .filter_map(|&ni| scene.systems_of(ni as u32).first().map(|&s| (ni, s)))
                .map(|(ni, s)| {
                    format!(
                        "{}#{ni}={}{}",
                        nodes[ni].name,
                        ranges.get(s).map_or(0, |r| r.1),
                        scene
                            .trail_ranges
                            .get(s)
                            .filter(|r| r.1 > 0)
                            .map_or(String::new(), |r| format!("+{} trails", r.1))
                    )
                })
                .collect();
            println!(
                "t {tt:.3} {pass}: {ms:.1} ms, {} records, {} trail vec4s, {counts:?}",
                recs.len(),
                scene.trail_out.len()
            );
            if args.iter().any(|a| a == "--dump-trails") && pass == "cold" {
                for (s, &(first, n)) in scene.trail_ranges.iter().enumerate() {
                    if n == 0 {
                        continue;
                    }
                    let rec = &scene.trail_out
                        [first as usize..(first + bsr_particles::trail::TRAIL_STRIDE) as usize];
                    let pts: Vec<String> = rec
                        .chunks(2)
                        .map(|p| {
                            format!(
                                "({:.2},{:.2},{:.2} w{:.3} c{:08x} u{:.2})",
                                p[0][0],
                                p[0][1],
                                p[0][2],
                                p[0][3],
                                p[1][0].to_bits(),
                                p[1][1]
                            )
                        })
                        .collect();
                    println!(
                        "  trail of {} ({n} trails): {}",
                        scene.systems[s].name,
                        pts.join(" ")
                    );
                }
            }
        }
    }
    let history = |_n: u32, _t: f64| {
        Some(bsr_particles::NodePose {
            world: glam::Mat4::IDENTITY,
            local_scale: glam::Vec3::ONE,
            visible: true,
        })
    };
    if args.iter().any(|a| a == "--per-system") {
        let repeat: usize = args
            .iter()
            .position(|a| a == "--repeat")
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(3);
        for &t in &times {
            for &ni in &drawn {
                let (mut cold, mut warm_max, mut recs_n) = (f64::INFINITY, 0.0f64, 0usize);
                let mut warm_best = f64::INFINITY;
                for _ in 0..repeat {
                    let mut scene = bsr_particles::ParticleScene::new(&views, false, 12345);
                    scene.set_death_subemitters(true);
                    scene.set_orbital(!args.iter().any(|a| a == "--no-orbital"));
                    scene.set_limit_velocity(!args.iter().any(|a| a == "--no-limit"));
                    let Some(&s) = scene.systems_of(ni as u32).first() else {
                        continue;
                    };
                    scene.set_drawn(s, true);
                    let pt = nodes[ni].particle.as_ref().unwrap();
                    scene.set_trails(
                        s,
                        pt.trail_material.is_some() && !args.iter().any(|a| a == "--no-trails"),
                    );
                    if scene.systems[s].render.custom_streams.is_some() {
                        scene.set_stream_data(s, true);
                    }
                    let (mut recs, mut ranges) = (Vec::new(), Vec::new());
                    let mut ws = 0.0f64;
                    let mut wm = 0.0f64;
                    for f in 0..31 {
                        let tt = t + f as f64 / 90.0;
                        scene.set_control_time(ni as u32, Some(tt));
                        recs.clear();
                        let t0 = std::time::Instant::now();
                        scene.frame_history(tt, &pose, Some(&history), &mut recs, &mut ranges);
                        let ms = t0.elapsed().as_secs_f64() * 1000.0;
                        if f == 0 {
                            cold = cold.min(ms);
                        } else {
                            ws += ms;
                            wm = wm.max(ms);
                        }
                        recs_n = recs.len();
                    }
                    if ws / 30.0 < warm_best {
                        warm_best = ws / 30.0;
                        warm_max = wm;
                    }
                }
                println!("per-system t {t}: {}#{ni} cold {cold:.2} ms, warm mean {warm_best:.3} max {warm_max:.3} ms, {recs_n} records", nodes[ni].name);
            }
        }
    }
}
