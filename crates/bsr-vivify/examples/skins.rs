//! Skinned renderers: `--example skins -- <bundle>`.
use bsr_vivify::{class, AssetBundle};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse_nodes(
        &std::fs::read(&args[1]).expect("bundle"),
        &bsr_vivify::keep_drawable,
    )
    .expect("parse");
    for (fi, o) in ab.objects() {
        if o.class_id != class::SKINNED_MESH_RENDERER {
            continue;
        }
        let r = ab.read((fi, o.path_id)).unwrap();
        let go = r
            .get("m_GameObject")
            .and_then(|p| ab.resolve(fi, p))
            .and_then(|g| ab.read(g).ok())
            .map(|g| g.string("m_Name").to_string())
            .unwrap_or_default();
        let Some(mref) = r.get("m_Mesh").and_then(|p| ab.resolve(fi, p)) else {
            println!("{go}: no mesh");
            continue;
        };
        let m = ab.read(mref).unwrap();
        let vd = m.get("m_VertexData").unwrap();
        let ch: Vec<(i64, i64, i64, i64)> = vd
            .array("m_Channels")
            .iter()
            .map(|c| {
                (
                    c.int("stream"),
                    c.int("offset"),
                    c.int("format"),
                    c.int("dimension"),
                )
            })
            .collect();
        let vbw = m
            .get("m_VariableBoneCountWeights")
            .map(|v| v.array("m_Data").len() + v.words("m_Data").len())
            .unwrap_or(0);
        let root = r
            .get("m_RootBone")
            .and_then(|p| ab.resolve(fi, p))
            .and_then(|t| ab.read(t).ok())
            .and_then(|t| t.get("m_GameObject").and_then(|p| ab.resolve(fi, p)))
            .and_then(|g| ab.read(g).ok())
            .map(|g| g.string("m_Name").to_string());
        let aabb = r.get("m_AABB").map(|a| {
            (
                a.get("m_Center").map(|v| v.vec3()),
                a.get("m_Extent").map(|v| v.vec3()),
            )
        });
        println!(
            "{go}: mesh {:?} vertices {} channels 12 {:?} 13 {:?} bindposes {} bone hashes {} bones {} root {root:?} quality {} offscreen {} aabb {aabb:?} variable weights {vbw} shapes {} skin {}",
            m.string("m_Name"),
            vd.int("m_VertexCount"),
            ch.get(12),
            ch.get(13),
            m.array("m_BindPose").len(),
            m.array("m_BoneNameHashes").len() + m.words("m_BoneNameHashes").len(),
            r.array("m_Bones").len(),
            r.int("m_Quality"),
            r.int("m_UpdateWhenOffscreen"),
            m.get("m_Shapes").map_or(0, |s| s.array("channels").len()),
            m.array("m_Skin").len(),
        );
    }
}
