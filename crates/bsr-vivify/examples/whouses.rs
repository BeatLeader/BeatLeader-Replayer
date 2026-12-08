//! `--example whouses -- <windows> <android> <material> --prefab <name> ... [--material <name>
//! ...]`.
use bsr_vivify::pack::{Pack, Request};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let flag = |name: &str| -> Vec<String> {
        args.windows(2)
            .filter(|w| w[0] == name)
            .map(|w| w[1].to_ascii_lowercase())
            .collect()
    };
    let req = Request {
        prefabs: flag("--prefab"),
        materials: flag("--material"),
        ..Default::default()
    };
    let start = std::time::Instant::now();
    let now = move || start.elapsed().as_secs_f64() * 1000.0;
    let win = std::fs::read(&args[1]).unwrap();
    let android = std::fs::read(&args[2]).unwrap();
    let mut p =
        Pack::from_vec(bsr_vivify::convert::convert(&win, Some(&android), &req, &now).unwrap())
            .unwrap();
    p.load_all().unwrap();
    let t = &p.tables;
    for (mi, m) in t.materials.iter().enumerate() {
        if !m.name.eq_ignore_ascii_case(&args[3]) {
            continue;
        }
        println!(
            "material {mi} {:?} shader {:?} passes {} problem {:?}",
            m.name,
            p.shader_name(mi),
            m.passes.len(),
            m.problem
        );
        for (name, nodes) in &t.prefabs {
            for n in nodes {
                for r in &n.renderers {
                    if r.materials.contains(&Some(mi)) {
                        println!("  prefab {name} node {:?} ({})", n.name, r.kind);
                    }
                }
            }
        }
        for c in &t.clips {
            if c.pptr.contains(&Some(mi)) {
                println!("  clip {:?} swaps it in", c.name);
            }
        }
        for (n, &i) in &t.material_names {
            if i == mi {
                println!("  container name {n}");
            }
        }
    }
}
