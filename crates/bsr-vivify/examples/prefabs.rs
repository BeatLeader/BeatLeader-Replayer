//! Prefab / mesh / material / texture survey: `--example prefabs -- <bundle> [--tree]`.
use bsr_vivify::assets::{texture_format_name, MaterialData, MeshData, Prefab, TextureData};
use bsr_vivify::shader::ShaderDesc;
use bsr_vivify::{class, AssetBundle};
use std::collections::BTreeMap;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&args[1]).expect("read");
    let tree = args.iter().any(|a| a == "--tree");
    let ab = AssetBundle::parse(&bytes).expect("parse");
    let mut tex_formats: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (fi, o) in ab.objects() {
        if o.class_id == class::TEXTURE_2D {
            if let Ok(t) = TextureData::load(&ab, (fi, o.path_id)) {
                let e = tex_formats
                    .entry(format!("{}({})", texture_format_name(t.format), t.format))
                    .or_default();
                e.0 += 1;
                e.1 += t.data.len();
            }
        }
    }
    println!("textures: {tex_formats:?}");
    let mut mesh_fail = 0;
    let mut meshes = 0;
    let mut verts = 0;
    for (fi, o) in ab.objects() {
        if o.class_id == class::MESH {
            meshes += 1;
            match MeshData::load(&ab, (fi, o.path_id)) {
                Ok(m) => {
                    verts += m.vertex_count;
                    if m.positions.len() != m.vertex_count {
                        mesh_fail += 1;
                    }
                }
                Err(e) => {
                    mesh_fail += 1;
                    println!("  mesh fail {}: {e}", o.path_id);
                }
            }
        }
    }
    println!("meshes {meshes} vertices {verts} failures {mesh_fail}");
    for (name, f, p) in &ab.container {
        let cid = ab.class_of((*f, *p));
        if cid == class::GAME_OBJECT {
            let pf = Prefab::load(&ab, (*f, *p)).expect("prefab");
            let mut comps: BTreeMap<&str, usize> = BTreeMap::new();
            let mut rend = 0;
            for n in &pf.nodes {
                for (c, _) in &n.components {
                    *comps.entry(class::name(*c)).or_default() += 1;
                }
                rend += n.renderers.len();
            }
            println!(
                "PREFAB {name}: {} nodes, {rend} renderers, {comps:?}",
                pf.nodes.len()
            );
            let mut shaders: BTreeMap<String, usize> = BTreeMap::new();
            for n in &pf.nodes {
                if tree {
                    let depth = {
                        let mut d = 0;
                        let mut p = n.parent;
                        while let Some(i) = p {
                            d += 1;
                            p = pf.nodes[i].parent;
                        }
                        d
                    };
                    println!(
                        "  {}{} active={} pos={:?} rot={:?} scale={:?}",
                        "  ".repeat(depth),
                        n.name,
                        n.active,
                        n.position,
                        n.rotation,
                        n.scale
                    );
                }
                for r in &n.renderers {
                    let mesh = r.mesh.and_then(|m| MeshData::load(&ab, m).ok());
                    for m in r.materials.iter().flatten() {
                        if let Ok(md) = MaterialData::load(&ab, *m) {
                            let sn = md
                                .shader
                                .and_then(|s| ab.read(s).ok())
                                .map(|v| ShaderDesc::from_value(&v).name)
                                .unwrap_or_else(|| "<none>".into());
                            if tree {
                                println!(
                                    "      renderer {:?} mesh {:?} ({} verts) material {:?} shader {sn:?} kw {:?}",
                                    r.kind,
                                    mesh.as_ref().map(|m| m.name.clone()),
                                    mesh.as_ref().map(|m| m.vertex_count).unwrap_or(0),
                                    md.name,
                                    md.keywords
                                );
                            }
                            *shaders.entry(sn).or_default() += 1;
                        }
                    }
                }
            }
            println!("  shaders: {shaders:?}");
        } else {
            println!("ASSET {name}: {}", class::name(cid));
            if cid == class::MATERIAL {
                let md = MaterialData::load(&ab, (*f, *p)).unwrap();
                let sn = md
                    .shader
                    .and_then(|s| ab.read(s).ok())
                    .map(|v| ShaderDesc::from_value(&v).name);
                println!(
                    "  shader {sn:?} floats {:?} colors {:?} tex {:?}",
                    md.floats,
                    md.colors,
                    md.textures
                        .iter()
                        .map(|(n, t)| (n.clone(), t.texture.is_some()))
                        .collect::<Vec<_>>()
                );
            }
        }
    }
}
