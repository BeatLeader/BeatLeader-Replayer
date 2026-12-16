//! `--example scene -- <windows> [<android>] [--prefab <n> ...] [--material <n> ...] [--out
//! <file>]`.
use bsr_vivify::pack::{Pack, Request};
use bsr_vivify::{class, AssetBundle};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let win_bytes = std::fs::read(&args[1]).unwrap();
    let android_bytes = args
        .get(2)
        .filter(|a| !a.starts_with("--"))
        .map(|p| std::fs::read(p).unwrap());
    let flag = |name: &str| -> Vec<String> {
        args.windows(2)
            .filter(|w| w[0] == name)
            .map(|w| w[1].to_ascii_lowercase())
            .collect()
    };
    let mut req = Request {
        prefabs: flag("--prefab"),
        materials: flag("--material"),
        ..Default::default()
    };
    if req.prefabs.is_empty() && req.materials.is_empty() {
        let win = AssetBundle::parse(&win_bytes).unwrap();
        req.prefabs = win
            .container
            .iter()
            .filter(|(_, f, p)| win.class_of((*f, *p)) == class::GAME_OBJECT)
            .map(|(n, _, _)| n.clone())
            .collect();
        req.materials = win
            .container
            .iter()
            .filter(|(_, f, p)| win.class_of((*f, *p)) == class::MATERIAL)
            .map(|(n, _, _)| n.clone())
            .collect();
    }
    let start = std::time::Instant::now();
    let now = move || start.elapsed().as_secs_f64() * 1000.0;
    let t0 = now();
    let bytes =
        bsr_vivify::convert::convert(&win_bytes, android_bytes.as_deref(), &req, &now).unwrap();
    let total = now() - t0;
    if let Some(i) = args.iter().position(|a| a == "--out") {
        std::fs::write(&args[i + 1], &bytes).unwrap();
    }
    let len = bytes.len();
    let t1 = now();
    let mut p = Pack::from_vec(bytes).unwrap();
    let mut read = vec![format!("header {:.1} ms", now() - t1)];
    for s in bsr_vivify::pack::SECTIONS {
        let t2 = now();
        p.load_section(s).unwrap();
        read.push(format!(
            "{s} {} KB {:.1} ms",
            p.tables.sections[*s].len / 1024,
            now() - t2
        ));
    }
    println!("pack read: {}", read.join(", "));
    let t = &p.tables;
    let wgsl: u64 = t
        .programs
        .iter()
        .map(|p| p.vertex.len + p.fragment.len)
        .sum();
    let mesh: u64 = t
        .meshes
        .iter()
        .map(|m| m.vertices.len + m.indices.len)
        .sum();
    let tex: u64 = t
        .textures
        .iter()
        .flat_map(|x| &x.levels)
        .map(|l| l.data.len)
        .sum();
    let keys: u64 = t
        .clips
        .iter()
        .flat_map(|c| &c.curves)
        .map(|c| c.keys.len)
        .sum();
    println!(
        "convert {total:.0} ms {:?}\npack {} KB: wgsl {} KB, meshes {} KB, textures {} KB, curves {} KB ({} clips, {} controllers); stats {:?}",
        t.stats.timings,
        len / 1024,
        wgsl / 1024,
        mesh / 1024,
        tex / 1024,
        keys / 1024,
        t.clips.len(),
        t.controllers.len(),
        bsr_vivify::pack::Stats { timings: Default::default(), ..t.stats.clone() }
    );
    for (i, m) in t.materials.iter().enumerate() {
        println!(
            "  material {:40} shader {:50} queue {} passes {} {}",
            m.name,
            p.shader_name(i),
            m.queue,
            m.passes.len(),
            m.problem.clone().unwrap_or_default()
        );
    }
    for c in &t.clips {
        let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
        for cv in &c.curves {
            *kinds
                .entry(
                    format!("{:?}", cv.target)
                        .split('(')
                        .next()
                        .unwrap()
                        .to_string(),
                )
                .or_default() += 1;
        }
        println!(
            "  clip {:24} {:.2}-{:.2} s loop {} curves {:?} pptr {:?}",
            c.name, c.start, c.stop, c.looped, kinds, c.pptr
        );
    }
    for (prefab, nodes) in &t.prefabs {
        for n in nodes.iter().filter(|n| n.position_only) {
            for r in &n.renderers {
                let mesh = match &r.mesh {
                    Some(bsr_vivify::pack::MeshRef::Bundle(i)) => {
                        let m = &t.meshes[*i];
                        format!(
                            "{} vertices, {} KB",
                            m.vertex_count,
                            (m.vertices.len + m.indices.len) / 1024
                        )
                    }
                    m => format!("{m:?}"),
                };
                println!(
                    "  {prefab} {:?} under {:?}: {} {mesh}, materials {:?}, enabled {}, shadows {}",
                    n.name, n.parent, r.kind, r.materials, r.enabled, r.cast_shadows
                );
            }
            for c in &n.colliders {
                println!(
                    "  {prefab} {:?}: collider class {} enabled {} heightfield {:?}",
                    n.name,
                    c.class,
                    c.enabled,
                    c.heightfield.as_ref().map(|f| (f.resolution, f.spacing))
                );
            }
        }
    }
    for l in t.log.iter().take(60) {
        println!("  log: {l}");
    }
}
