//! `--example text_times -- <windows bundle> <prefab> [step] [--curves <node> <time>]`.
use bsr_vivify::pack::{AnimTarget, Pack, Request};
use bsr_vivify::runtime::clip::{clip_time, eval_curve};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let prefab = args[2].to_ascii_lowercase();
    let step: f32 = args.get(3).map_or(0.25, |s| s.parse().unwrap());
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
    let mut len = 0f32;
    for n in nodes.iter() {
        if let Some(c) = n.animator.as_ref().and_then(|a| a.controller) {
            for l in &t.controllers[c].layers {
                if let Some(ci) = l.states[l.default_state].clip {
                    len = len.max(t.clips[ci].stop);
                }
            }
        }
    }
    let active = |ni: usize, x: f32| -> bool {
        let mut on = nodes[ni].active;
        for a in nodes.iter().filter_map(|n| n.animator.as_ref()) {
            let Some(hash) = a.paths.iter().find(|(_, n)| *n == ni).map(|(h, _)| *h) else {
                continue;
            };
            let Some(c) = a.controller else { continue };
            for l in &t.controllers[c].layers {
                let st = &l.states[l.default_state];
                let Some(ci) = st.clip else { continue };
                let clip = &t.clips[ci];
                for cv in clip
                    .curves
                    .iter()
                    .filter(|cv| cv.path == hash && cv.target == AnimTarget::Active)
                {
                    on = eval_curve(&p.floats(cv.keys), clip_time(clip, st, x)) > 0.5;
                }
            }
        }
        on
    };
    let shown = |ni: usize, x: f32| -> bool {
        let mut i = Some(ni);
        while let Some(k) = i {
            if !active(k, x) {
                return false;
            }
            i = nodes[k].parent;
        }
        true
    };
    for (ni, n) in nodes.iter().enumerate() {
        if !n.renderers.iter().any(|r| r.kind == "text") {
            continue;
        }
        let mut spans = Vec::new();
        let mut from: Option<f32> = None;
        let mut x = 0.0;
        while x <= len + step {
            let s = shown(ni, x);
            match (s, from) {
                (true, None) => from = Some(x),
                (false, Some(f)) => {
                    spans.push((f, x));
                    from = None;
                }
                _ => {}
            }
            x += step;
        }
        if let Some(f) = from {
            spans.push((f, x));
        }
        println!(
            "{ni} {:?}: {:?}",
            n.name,
            spans
                .iter()
                .map(|(a, b)| format!("{a:.2}-{b:.2}"))
                .collect::<Vec<_>>()
        );
    }
    println!(
        "clip length {len:.2}, texts {}, log {:?}",
        t.stats.texts, t.log
    );
    if let Some(i) = args.iter().position(|a| a == "--curves") {
        let target: usize = args[i + 1].parse().unwrap();
        let x: f32 = args[i + 2].parse().unwrap();
        let mut chain = vec![target];
        while let Some(pn) = nodes[*chain.last().unwrap()].parent {
            chain.push(pn);
        }
        for &ni in &chain {
            println!(
                "node {ni} {:?} rest pos {:?} scale {:?} active {}",
                nodes[ni].name, nodes[ni].position, nodes[ni].scale, nodes[ni].active
            );
            for a in nodes.iter().filter_map(|n| n.animator.as_ref()) {
                let Some(hash) = a.paths.iter().find(|(_, n)| *n == ni).map(|(h, _)| *h) else {
                    continue;
                };
                let Some(c) = a.controller else { continue };
                for l in &t.controllers[c].layers {
                    let st = &l.states[l.default_state];
                    let Some(ci) = st.clip else { continue };
                    let clip = &t.clips[ci];
                    for cv in clip.curves.iter().filter(|cv| cv.path == hash) {
                        println!(
                            "   {:?}.{} = {}",
                            cv.target,
                            cv.comp,
                            eval_curve(&p.floats(cv.keys), clip_time(clip, st, x))
                        );
                    }
                }
            }
        }
    }
}
