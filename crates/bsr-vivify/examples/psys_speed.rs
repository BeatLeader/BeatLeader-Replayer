//! `--example psys_speed -- <windows bundle> <prefab> <since> <time>[,<time>...]`.
use bsr_vivify::pack::{AnimTarget, Pack, Request};
use std::collections::HashMap;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let prefab = args[2].to_ascii_lowercase();
    let since: f64 = args[3].parse().unwrap();
    let times: Vec<f64> = args[4].split(',').map(|t| t.parse().unwrap()).collect();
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
    let t = &p.tables;
    let nodes = &t.prefabs[&prefab];
    let horizon = times.iter().cloned().fold(since, f64::max) as f32 + 1.0;
    for (ni, n) in nodes.iter().enumerate() {
        let Some(a) = &n.animator else { continue };
        let Some(ci) = a.controller else { continue };
        let ctrl = &t.controllers[ci];
        let plan = bsr_vivify::runtime::animator::Plan::new(ctrl, &t.clips, &[], horizon);
        let paths: HashMap<u32, usize> = a.paths.iter().cloned().collect();
        let mut targets: Vec<usize> = Vec::new();
        for st in ctrl.layers.iter().flat_map(|l| l.states.iter()) {
            let Some(c) = st.clip.map(|c| &t.clips[c]) else {
                continue;
            };
            for cv in c.curves.iter().filter(
                |cv| matches!(&cv.target, AnimTarget::Particle(x) if x == "simulationSpeed"),
            ) {
                if let Some(&m) = paths.get(&cv.path) {
                    if !targets.contains(&m) {
                        targets.push(m);
                    }
                }
            }
        }
        for m in targets {
            let keys: HashMap<usize, Vec<f32>> = ctrl
                .layers
                .iter()
                .flat_map(|l| l.states.iter())
                .filter_map(|st| st.clip)
                .filter_map(|c| {
                    let cv = t.clips[c].curves.iter().find(|cv| {
                        matches!(&cv.target, AnimTarget::Particle(x) if x == "simulationSpeed")
                            && paths.get(&cv.path) == Some(&m)
                    })?;
                    Some((c, p.floats(cv.keys)))
                })
                .collect();
            let base = nodes[m]
                .particle
                .as_ref()
                .and_then(|pt| pt.tag["simulationSpeed"].as_f64())
                .unwrap_or(1.0);
            let steps = (horizon * 60.0).ceil() as usize;
            let v = plan.sample_property(ctrl, &t.clips, &keys, base, 60.0, steps);
            let mut prefix = vec![0.0f64; v.len()];
            for i in 1..v.len() {
                prefix[i] = prefix[i - 1] + 0.5 * (v[i - 1] + v[i]) / 60.0;
            }
            let at = |x: f64| -> f64 {
                let f = (x * 60.0).max(0.0);
                let j = (f.floor() as usize).min(prefix.len() - 2);
                prefix[j] + (prefix[j + 1] - prefix[j]) * (f - j as f64)
            };
            let dur = nodes[m]
                .particle
                .as_ref()
                .and_then(|pt| pt.tag["lengthInSec"].as_f64())
                .unwrap_or(5.0);
            for &x in &times {
                let s = (x * 60.0).round() as usize;
                let clock = at(x) - at(since);
                println!("animator on {ni} {:?} -> {m} {:?}: base {base}, at {x}: speed {:.3}, clock since {since}: {clock:.3} s (mod {dur}: {:.3})", n.name, nodes[m].name, v.get(s).copied().unwrap_or(f64::NAN), clock.rem_euclid(dur));
            }
        }
    }
}
