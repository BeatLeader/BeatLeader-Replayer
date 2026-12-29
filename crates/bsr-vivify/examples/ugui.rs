//! UGUI canvases and sprites of a prefab: `--example ugui -- <windows bundle> <prefab> [depth]`:
//! every node with its (Rect)Transform, Canvas, CanvasRenderer, SpriteRenderer and MonoBehaviours.
use bsr_vivify::assets::Prefab;
use bsr_vivify::{class, AssetBundle};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse_nodes(
        &std::fs::read(&args[1]).expect("bundle"),
        &bsr_vivify::keep_drawable,
    )
    .expect("parse");
    let depth: usize = args.get(3).and_then(|d| d.parse().ok()).unwrap_or(3);
    let root = ab
        .container
        .iter()
        .find(|(n, _, _)| n.contains(&args[2].to_ascii_lowercase()))
        .map(|(_, f, p)| (*f, *p))
        .expect("prefab");
    let pf = Prefab::load(&ab, root).expect("prefab");
    let level = |mut i: usize| {
        let mut l = 0;
        while let Some(p) = pf.nodes[i].parent {
            l += 1;
            i = p;
        }
        l
    };
    for (i, n) in pf.nodes.iter().enumerate() {
        let pad = "  ".repeat(level(i));
        println!(
            "{pad}[{i}] {:?} active {} layer {} crc {}",
            n.name,
            n.active,
            n.layer,
            path_crc(&pf, i)
        );
        for &(cid, cref) in &n.components {
            let Ok(v) = ab.read(cref) else { continue };
            let label = if cid == class::MONO_BEHAVIOUR {
                v.get("m_Script")
                    .and_then(|p| ab.resolve(cref.0, p))
                    .and_then(|s| ab.read(s).ok())
                    .map(|s| s.string("m_ClassName").to_string())
                    .unwrap_or_default()
            } else {
                class::name(cid).to_string()
            };
            let mut s = v.summary(depth, 8);
            if cid == class::MONO_BEHAVIOUR && label.starts_with("TextMeshPro") {
                s = s.chars().take(900).collect();
            }
            println!("{pad}    {label} {}: {s}", cref.1);
            if cid == 212 || label == "Image" {
                if let Some(sp) = v.get("m_Sprite").and_then(|p| ab.resolve(cref.0, p)) {
                    if let Ok(sv) = ab.read(sp) {
                        let mut sv_s = sv.summary(3, 6);
                        sv_s.truncate(1500);
                        println!("{pad}      sprite {}: {sv_s}", sp.1);
                    }
                }
            }
        }
    }
}

fn path_crc(pf: &Prefab, mut i: usize) -> u32 {
    let mut parts = Vec::new();
    while let Some(p) = pf.nodes[i].parent {
        parts.push(pf.nodes[i].name.clone());
        i = p;
    }
    parts.reverse();
    bsr_vivify::crc32(parts.join("/").as_bytes())
}
