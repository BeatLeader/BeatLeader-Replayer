//! Default-state curves: `--example clipeval -- <windows bundle> <prefab> <seconds> [--keys]`.
use bsr_vivify::pack::{Pack, Request};
use bsr_vivify::runtime::clip::{clip_time, eval_curve};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let win = std::fs::read(&args[1]).unwrap();
    let req = Request {
        prefabs: vec![args[2].to_ascii_lowercase()],
        ..Default::default()
    };
    let t: f32 = args[3].parse().unwrap();
    let start = std::time::Instant::now();
    let now = move || start.elapsed().as_secs_f64() * 1000.0;
    let mut p =
        Pack::from_vec(bsr_vivify::convert::convert(&win, None, &req, &now).unwrap()).unwrap();
    p.load_all().unwrap();
    let nodes = &p.tables.prefabs[&req.prefabs[0]];
    for (ni, n) in nodes.iter().enumerate() {
        let Some(a) = &n.animator else { continue };
        let Some(ci) = a.controller else { continue };
        let ctrl = &p.tables.controllers[ci];
        println!(
            "animator on {ni} {:?}: controller {:?} enabled {}",
            n.name, ctrl.name, a.enabled
        );
        for layer in &ctrl.layers {
            let st = &layer.states[layer.default_state];
            let Some(c) = st.clip else { continue };
            let clip = &p.tables.clips[c];
            let ct = clip_time(clip, st, t);
            println!(
                "  state {:?} clip {:?} {:.2}-{:.2} loop {} -> clip time {ct:.3}",
                st.name, clip.name, clip.start, clip.stop, clip.looped
            );
            for cv in &clip.curves {
                let keys = p.floats(cv.keys);
                let node = a.paths.iter().find(|(h, _)| *h == cv.path).map(|(_, i)| *i);
                let v = eval_curve(&keys, ct);
                println!(
                    "    {:>4} {:32} {:?}[{}] = {v:.4} ({} keys, first t {:.3})",
                    node.map(|i| i.to_string()).unwrap_or("?".into()),
                    node.map(|i| nodes[i].name.as_str()).unwrap_or(""),
                    cv.target,
                    cv.comp,
                    keys.len() / 5,
                    keys.first().copied().unwrap_or(0.0)
                );
                if args.iter().any(|a| a.starts_with("--keys")) {
                    let n = if args.iter().any(|a| a == "--keys-all") {
                        usize::MAX
                    } else {
                        4
                    };
                    for k in keys.chunks(5).take(n) {
                        println!("         key {k:?}");
                    }
                }
            }
        }
    }
}
