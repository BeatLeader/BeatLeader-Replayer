//! Force fields per prefab: `--example ffields -- <windows bundle> [--colliders]`.
use bsr_vivify::assets::Prefab;
use bsr_vivify::{class, AssetBundle};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse(&std::fs::read(&args[1]).unwrap()).unwrap();
    let colliders = args.iter().any(|a| a == "--colliders");
    for (name, f, p) in &ab.container {
        if ab.class_of((*f, *p)) != class::GAME_OBJECT {
            continue;
        }
        let Ok(pf) = Prefab::load(&ab, (*f, *p)) else {
            continue;
        };
        let path = |mut i: usize| {
            let mut parts = vec![pf.nodes[i].name.clone()];
            while let Some(q) = pf.nodes[i].parent {
                parts.push(pf.nodes[q].name.clone());
                i = q;
            }
            parts.reverse();
            parts.join("/")
        };
        let root_pose = |mut i: usize| {
            let (mut p, mut s) = ([0.0f64; 3], 1.0f64);
            loop {
                let n = &pf.nodes[i];
                let q = n.rotation.map(|x| x as f64);
                let v = [
                    p[0] * n.scale[0] as f64,
                    p[1] * n.scale[1] as f64,
                    p[2] * n.scale[2] as f64,
                ];
                let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
                let r = [
                    (1.0 - 2.0 * (y * y + z * z)) * v[0]
                        + 2.0 * (x * y - z * w) * v[1]
                        + 2.0 * (x * z + y * w) * v[2],
                    2.0 * (x * y + z * w) * v[0]
                        + (1.0 - 2.0 * (x * x + z * z)) * v[1]
                        + 2.0 * (y * z - x * w) * v[2],
                    2.0 * (x * z - y * w) * v[0]
                        + 2.0 * (y * z + x * w) * v[1]
                        + (1.0 - 2.0 * (x * x + y * y)) * v[2],
                ];
                p = [
                    r[0] + n.position[0] as f64,
                    r[1] + n.position[1] as f64,
                    r[2] + n.position[2] as f64,
                ];
                s *= n.scale[0] as f64;
                match n.parent {
                    Some(q) if pf.nodes[q].parent.is_some() => i = q,
                    _ => break,
                }
            }
            format!(
                "under the root: pos [{:.3}, {:.3}, {:.3}] scale {:.4}",
                p[0], p[1], p[2], s
            )
        };
        let mut lines = Vec::new();
        for (ni, n) in pf.nodes.iter().enumerate() {
            for (c, r) in &n.components {
                if *c == class::PARTICLE_SYSTEM_FORCE_FIELD {
                    let v = ab.read(*r).unwrap();
                    let pm = v
                        .get("m_Parameters")
                        .cloned()
                        .unwrap_or(bsr_vivify::Value::Obj(Vec::new()));
                    let g = pm.get("m_GravityCurve");
                    lines.push(format!(
                        "  field node {ni} {:?} active {} layer {} enabled {} shape {} range {}..{} length {} focus {} gravity state {} scalar {} | path id {}",
                        path(ni),
                        n.active,
                        n.layer,
                        v.int("m_Enabled"),
                        pm.int("m_Shape"),
                        pm.get("m_StartRange").map_or(0.0, |x| x.as_f64()),
                        pm.get("m_EndRange").map_or(0.0, |x| x.as_f64()),
                        pm.get("m_Length").map_or(0.0, |x| x.as_f64()),
                        pm.get("m_GravityFocus").map_or(0.0, |x| x.as_f64()),
                        g.map_or(-1, |g| g.int("minMaxState")),
                        g.and_then(|g| g.get("scalar")).map_or(0.0, |x| x.as_f64()),
                        r.1
                    ));
                    lines.push(format!("      {}", root_pose(ni)));
                }
                if colliders && [64, 65, 135, 136].contains(c) {
                    let v = ab.read(*r).unwrap();
                    let mesh = v
                        .get("m_Mesh")
                        .and_then(|m| ab.resolve(r.0, m))
                        .and_then(|m| ab.read(m).ok());
                    lines.push(format!(
                        "  collider node {ni} {:?} {} active {} layer {} enabled {} trigger {} convex {} center {:?} size {:?} radius {:?} height {:?} mesh {:?} | {}",
                        path(ni),
                        class::name(*c),
                        n.active,
                        n.layer,
                        v.int("m_Enabled"),
                        v.int("m_IsTrigger"),
                        v.int("m_Convex"),
                        v.get("m_Center").map(|x| (x.get("x").map(|a| a.as_f64()), x.get("y").map(|a| a.as_f64()), x.get("z").map(|a| a.as_f64()))),
                        v.get("m_Size").map(|x| (x.get("x").map(|a| a.as_f64()), x.get("y").map(|a| a.as_f64()), x.get("z").map(|a| a.as_f64()))),
                        v.get("m_Radius").map(|x| x.as_f64()),
                        v.get("m_Height").map(|x| x.as_f64()),
                        mesh.as_ref().map(|m| m.string("m_Name").to_string()),
                        root_pose(ni)
                    ));
                }
                if colliders && *c == class::PARTICLE_SYSTEM {
                    let v = ab.read(*r).unwrap();
                    if let Some(cm) = v
                        .get("CollisionModule")
                        .filter(|m| m.get("enabled").map_or(0, |e| e.as_i64()) != 0)
                    {
                        let subs: Vec<String> = v
                            .get("SubModule")
                            .filter(|m| m.get("enabled").map_or(0, |e| e.as_i64()) != 0)
                            .map(|m| {
                                m.array("subEmitters")
                                    .iter()
                                    .map(|s| {
                                        format!(
                                            "type {} -> {}",
                                            s.int("type"),
                                            s.get("emitter")
                                                .and_then(|e| ab.resolve(r.0, e))
                                                .and_then(|t| pf.nodes.iter().position(|m| m
                                                    .components
                                                    .iter()
                                                    .any(|(_, cr)| *cr == t)))
                                                .map_or("outside".into(), path)
                                        )
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        lines.push(format!(
                            "  colliding system node {ni} {:?} active {} space {} | type {} mode {} collidesWith {:?} radiusScale {} quality {} | subs {subs:?} | {}",
                            path(ni),
                            n.active,
                            v.int("moveWithTransform"),
                            cm.int("type"),
                            cm.int("collisionMode"),
                            cm.get("collidesWith").and_then(|m| m.get("m_Bits")).map(|b| b.as_i64()),
                            cm.get("radiusScale").map_or(0.0, |x| x.as_f64()),
                            cm.int("quality"),
                            root_pose(ni)
                        ));
                    }
                }
                if *c == class::PARTICLE_SYSTEM {
                    let v = ab.read(*r).unwrap();
                    let Some(ef) = v.get("ExternalForcesModule") else {
                        continue;
                    };
                    if ef.get("enabled").map_or(0, |e| e.as_i64()) == 0 {
                        continue;
                    }
                    let list: Vec<String> = ef
                        .array("influenceList")
                        .iter()
                        .map(|x| match ab.resolve(r.0, x) {
                            Some(t) => pf
                                .nodes
                                .iter()
                                .position(|m| m.components.iter().any(|(_, cr)| *cr == t))
                                .map_or(format!("outside {}", t.1), path),
                            None => "null".into(),
                        })
                        .collect();
                    let mult = ef.get("multiplierCurve");
                    lines.push(format!(
                        "  system node {ni} {:?} active {} space {} speed {} | multiplier state {} scalar {} filter {} mask {:?} list {list:?}",
                        path(ni),
                        n.active,
                        v.int("moveWithTransform"),
                        v.get("simulationSpeed").map_or(1.0, |x| x.as_f64()),
                        mult.map_or(-1, |m| m.int("minMaxState")),
                        mult.and_then(|m| m.get("scalar")).map_or(0.0, |x| x.as_f64()),
                        ef.int("influenceFilter"),
                        ef.get("influenceMask").and_then(|m| m.get("m_Bits")).map(|b| b.as_i64()),
                    ));
                    lines.push(format!("      {}", root_pose(ni)));
                }
            }
        }
        if !lines.is_empty() {
            println!("PREFAB {name} ({} nodes)", pf.nodes.len());
            for l in lines {
                println!("{l}");
            }
        }
    }
}
