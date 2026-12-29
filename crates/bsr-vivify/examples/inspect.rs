//! `--example inspect -- <windows> <android> <prefab> [--material <name>] [--wgsl]
//! [--game-version <version>]`.
use bsr_vivify::pack::{Pack, Request};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let flag = |name: &str| -> Vec<String> {
        args.windows(2)
            .filter(|w| w[0] == name)
            .map(|w| w[1].to_ascii_lowercase())
            .collect()
    };
    let prefab = args[3].to_ascii_lowercase();
    let req = Request {
        prefabs: vec![prefab.clone()],
        materials: flag("--material"),
        game_version: flag("--game-version").into_iter().next(),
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
    let wgsl = args.iter().any(|a| a == "--wgsl");
    let print_material = |mi: usize| {
        let m = &t.materials[mi];
        println!(
            "    material {mi} {:?} shader {:?} queue {} keywords {:?} problem {:?}",
            m.name,
            p.shader_name(mi),
            m.queue,
            m.keywords,
            m.problem
        );
        for tv in &m.textures {
            let tex = tv.texture.map(|i| &t.textures[i]);
            let def = p
                .props(mi)
                .iter()
                .find(|pr| pr.name == tv.name)
                .map(|pr| pr.default_texture.clone());
            println!(
                "      tex {} -> {:?} default {def:?}",
                tv.name,
                tex.map(|x| (x.name.clone(), x.width, x.height, x.format, x.faces))
            );
        }
        for pass in &m.passes {
            let prog = &t.programs[pass.program];
            println!(
                "      pass light_mode {:?} keywords {:?} state {:?}",
                pass.light_mode, pass.keywords, pass.state
            );
            println!(
                "        switches {:?} variants {:?}",
                m.switches,
                pass.variants
                    .iter()
                    .map(|v| (v.on.clone(), v.program))
                    .collect::<Vec<_>>()
            );
            let mut names: Vec<String> = prog
                .reflection
                .blocks
                .iter()
                .flat_map(|b| b.members.iter().map(|m| m.name.clone()))
                .collect();
            names.sort();
            names.dedup();
            println!("        uniforms {names:?}");
            println!(
                "        textures {:?}",
                prog.reflection
                    .textures
                    .iter()
                    .map(|t| t.name.clone())
                    .collect::<Vec<_>>()
            );
            if wgsl {
                let (v, f) = p.wgsl(prog);
                println!("=== vertex\n{v}\n=== fragment\n{f}");
            }
        }
    };
    if let Some(nodes) = t.prefabs.get(&prefab) {
        for (i, n) in nodes.iter().enumerate() {
            println!(
                "node {i} {:?} parent {:?} active {} other {:?}",
                n.name, n.parent, n.active, n.other
            );
            for l in &n.lights {
                println!("    light {l:?}");
            }
            if let Some(ps) = &n.particle {
                let tg = &ps.tag;
                let i = &tg["modules"]["InitialModule"];
                let mods: Vec<&String> = tg["modules"]
                    .as_object()
                    .map(|o| o.keys().collect())
                    .unwrap_or_default();
                println!(
                    "    particles material {:?} meshes {:?} sim {} scaling {} looping {} prewarm {} playOnAwake {} duration {} renderer {} modules {mods:?}",
                    ps.material.map(|m| t.materials[m].name.clone()),
                    ps.meshes,
                    tg["moveWithTransform"],
                    tg["scalingMode"],
                    tg["looping"],
                    tg["prewarm"],
                    tg["playOnAwake"],
                    tg["lengthInSec"],
                    tg["renderer"]
                );
                println!(
                    "      life {} speed {} size {} max {} rate {} shape {}",
                    i["startLifetime"],
                    i["startSpeed"],
                    i["startSize"],
                    i["maxNumParticles"],
                    tg["modules"]["EmissionModule"]["rateOverTime"],
                    tg["modules"]["ShapeModule"]
                );
                if let Some(mi) = ps.material {
                    print_material(mi);
                }
            }
            for r in &n.renderers {
                println!(
                    "  renderer {} enabled {} mesh {:?} canvas {:?} graphic {:?}",
                    r.kind, r.enabled, r.mesh, r.canvas, r.graphic
                );
                for mi in r.materials.iter().flatten() {
                    print_material(*mi);
                }
            }
        }
    }
    for (name, &mi) in &t.material_names {
        if req.materials.contains(name) {
            println!("material asset {name}");
            print_material(mi);
        }
    }
    for l in &t.log {
        println!("log: {l}");
    }
}
