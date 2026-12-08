//! Particle tags: `--example psys_tags -- <windows bundle>...`.
use bsr_vivify::{class, AssetBundle};

fn main() {
    let emission = std::env::args().any(|a| a == "--emission");
    for path in std::env::args().skip(1).filter(|a| !a.starts_with("--")) {
        let ab =
            AssetBundle::parse_nodes(&std::fs::read(&path).unwrap(), &bsr_vivify::keep_drawable)
                .unwrap();
        println!("== {path}");
        let name_of = |fi: usize, go: &bsr_vivify::unity::value::Value| {
            ab.resolve(fi, go)
                .and_then(|g| ab.read(g).ok())
                .and_then(|g| g.get("m_Name").and_then(|n| n.as_str().map(str::to_string)))
                .unwrap_or_default()
        };
        let mut renderers = std::collections::HashMap::new();
        for (fi, o) in ab.objects() {
            if o.class_id == class::PARTICLE_SYSTEM_RENDERER {
                let r = ab.read((fi, o.path_id)).unwrap();
                if let Some(go) = r.get("m_GameObject").and_then(|g| ab.resolve(fi, g)) {
                    renderers.insert(go, (fi, r));
                }
            }
        }
        for (fi, o) in ab.objects() {
            if o.class_id != class::PARTICLE_SYSTEM {
                continue;
            }
            let ps = ab.read((fi, o.path_id)).unwrap();
            let Some(gor) = ps.get("m_GameObject") else {
                continue;
            };
            if emission {
                let init = ps.get("InitialModule");
                let pv = |v: Option<&bsr_vivify::unity::value::Value>| {
                    v.map_or(
                        serde_json::Value::Null,
                        bsr_vivify::assets::particles::psys_value,
                    )
                };
                println!(
                    "{}: emission {} max {} life {} duration {} looping {} prewarm {}",
                    name_of(fi, gor),
                    pv(ps.get("EmissionModule")),
                    pv(init.and_then(|i| i.get("maxNumParticles"))),
                    pv(init.and_then(|i| i.get("startLifetime"))),
                    pv(ps.get("lengthInSec")),
                    pv(ps.get("looping")),
                    pv(ps.get("prewarm"))
                );
                continue;
            }
            if let Some(name) =
                std::env::args().find_map(|a| a.strip_prefix("--module=").map(str::to_string))
            {
                let pv = |v: Option<&bsr_vivify::unity::value::Value>| {
                    v.map_or(
                        serde_json::Value::Null,
                        bsr_vivify::assets::particles::psys_value,
                    )
                };
                println!(
                    "{}: space {} {name} {}",
                    name_of(fi, gor),
                    pv(ps.get("moveWithTransform")),
                    pv(ps.get(&name))
                );
                continue;
            }
            if std::env::args().any(|a| a == "--collision") {
                let Some(c) = ps.get("CollisionModule").filter(|c| c.int("enabled") != 0) else {
                    continue;
                };
                let pv = |v: Option<&bsr_vivify::unity::value::Value>| {
                    v.map_or(
                        serde_json::Value::Null,
                        bsr_vivify::assets::particles::psys_value,
                    )
                };
                println!(
                    "{}: collision {} sub {}",
                    name_of(fi, gor),
                    bsr_vivify::assets::particles::psys_value(c),
                    pv(ps.get("SubModule"))
                );
                continue;
            }
            let go = ab.resolve(fi, gor);
            let trail = ps.get("TrailModule").filter(|t| t.int("enabled") != 0);
            let rend = go.and_then(|g| renderers.get(&g));
            let custom = rend.is_some_and(|(_, r)| r.int("m_UseCustomVertexStreams") != 0);
            if trail.is_none() && !custom {
                continue;
            }
            let mut line = format!("{}:", name_of(fi, gor));
            if let Some(t) = trail {
                line += &format!(" trail {}", bsr_vivify::assets::particles::psys_value(t));
            }
            if let Some((rfi, r)) = rend {
                let streams = bsr_vivify::assets::particles::psys_value(
                    r.get("m_VertexStreams")
                        .unwrap_or(&bsr_vivify::unity::value::Value::Int(0)),
                );
                let shaders: Vec<String> = r
                    .array("m_Materials")
                    .iter()
                    .map(|m| {
                        ab.resolve(*rfi, m)
                            .and_then(|m| ab.read(m).ok().map(|mv| (m, mv)))
                            .map(|(m, mv)| {
                                let sh = mv
                                    .get("m_Shader")
                                    .and_then(|s| ab.resolve(m.0, s))
                                    .and_then(|s| ab.read(s).ok());
                                let sn = sh
                                    .as_ref()
                                    .and_then(|s| s.get("m_ParsedForm"))
                                    .and_then(|p| p.get("m_Name"))
                                    .and_then(|n| n.as_str().map(str::to_string));
                                format!(
                                    "{} ({})",
                                    mv.get("m_Name").and_then(|n| n.as_str()).unwrap_or("?"),
                                    sn.unwrap_or_else(|| "?".into())
                                )
                            })
                            .unwrap_or_else(|| "null".into())
                    })
                    .collect();
                line += &format!(
                    " custom {} streams {streams} mode {} materials {shaders:?}",
                    custom as i32,
                    r.int("m_RenderMode")
                );
            }
            println!("{line}");
        }
    }
}
