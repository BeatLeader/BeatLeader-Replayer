//! A bundle's SkinnedMeshRenderers: their meshes' skin channels (12 weights, 13 indices), bind poses, bones, bounds,
//! blend shapes: `--example skins -- <bundle>`.
use bsr_vivify::{class, AssetBundle};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse_nodes(&std::fs::read(&args[1]).expect("bundle"), &bsr_vivify::keep_drawable).expect("parse");
    for (fi, o) in ab.objects() {
        if o.class_id != class::SKINNED_MESH_RENDERER {
            continue;
        }
        let r = ab.read((fi, o.path_id)).unwrap();
        let go = r.get("m_GameObject").and_then(|p| ab.resolve(fi, p)).and_then(|g| ab.read(g).ok()).map(|g| g.s("m_Name").to_string()).unwrap_or_default();
        let Some(mref) = r.get("m_Mesh").and_then(|p| ab.resolve(fi, p)) else {
            println!("{go}: no mesh");
            continue;
        };
        let m = ab.read(mref).unwrap();
        let vd = m.get("m_VertexData").unwrap();
        let ch: Vec<(i64, i64, i64, i64)> = vd.arr("m_Channels").iter().map(|c| (c.i("stream"), c.i("offset"), c.i("format"), c.i("dimension"))).collect();
        let vbw = m.get("m_VariableBoneCountWeights").map(|v| v.arr("m_Data").len() + v.words("m_Data").len()).unwrap_or(0);
        let root = r.get("m_RootBone").and_then(|p| ab.resolve(fi, p)).and_then(|t| ab.read(t).ok()).and_then(|t| t.get("m_GameObject").and_then(|p| ab.resolve(fi, p))).and_then(|g| ab.read(g).ok()).map(|g| g.s("m_Name").to_string());
        let aabb = r.get("m_AABB").map(|a| (a.get("m_Center").map(|v| v.vec3()), a.get("m_Extent").map(|v| v.vec3())));
        println!(
            "{go}: mesh {:?} vertices {} channels 12 {:?} 13 {:?} bindposes {} bone hashes {} bones {} root {root:?} quality {} offscreen {} aabb {aabb:?} variable weights {vbw} shapes {} skin {}",
            m.s("m_Name"),
            vd.i("m_VertexCount"),
            ch.get(12),
            ch.get(13),
            m.arr("m_BindPose").len(),
            m.arr("m_BoneNameHashes").len() + m.words("m_BoneNameHashes").len(),
            r.arr("m_Bones").len(),
            r.i("m_Quality"),
            r.i("m_UpdateWhenOffscreen"),
            m.get("m_Shapes").map_or(0, |s| s.arr("channels").len()),
            m.arr("m_Skin").len(),
        );
    }
}
