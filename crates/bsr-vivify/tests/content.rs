//! `--ignored`, BSR_VIVIFY_BUNDLES = Windows bundles separated by ';'.

use bsr_vivify::assets::crunch;
use bsr_vivify::assets::{MeshData, TextureData};
use bsr_vivify::{class, AssetBundle};

fn bundles() -> Vec<AssetBundle> {
    let paths = std::env::var("BSR_VIVIFY_BUNDLES").expect("BSR_VIVIFY_BUNDLES");
    paths
        .split(';')
        .filter(|p| !p.is_empty())
        .map(|p| {
            AssetBundle::parse_nodes(
                &std::fs::read(p).expect("bundle"),
                &bsr_vivify::keep_drawable,
            )
            .expect("parse")
        })
        .collect()
}

#[test]
#[ignore]
fn corpus_crunched_textures_decode() {
    let mut n = 0;
    for ab in bundles() {
        for (fi, o) in ab.objects() {
            if o.class_id != class::TEXTURE_2D && o.class_id != class::CUBEMAP {
                continue;
            }
            let t = TextureData::load(&ab, (fi, o.path_id)).unwrap();
            if !matches!(t.format, 28 | 29) {
                continue;
            }
            let d = crunch::decode(&t.data).unwrap_or_else(|e| panic!("{}: {e}", t.name));
            assert_eq!(
                (d.header.width, d.header.height, d.header.levels),
                (t.width, t.height, t.mip_count),
                "{}",
                t.name
            );
            assert_eq!(d.block_bytes, if t.format == 28 { 8 } else { 16 });
            for (level, (read, total)) in d.level_bits.iter().enumerate() {
                assert!(
                    read <= total && total - read < 8,
                    "{} level {level}: read {read} of {total} bits",
                    t.name
                );
                let (w, h) = ((t.width >> level).max(1), (t.height >> level).max(1));
                assert_eq!(
                    d.levels[level][0].len() as u32,
                    w.div_ceil(4) * h.div_ceil(4) * d.block_bytes
                );
            }
            n += 1;
        }
    }
    assert!(n > 0, "no crunched texture in the corpus");
    println!("{n} crunched textures");
}

#[test]
#[ignore]
fn corpus_skins_read() {
    let mut n = 0;
    for ab in bundles() {
        for (fi, o) in ab.objects() {
            if o.class_id != class::SKINNED_MESH_RENDERER {
                continue;
            }
            let r = ab.read((fi, o.path_id)).unwrap();
            let Some(mref) = r.get("m_Mesh").and_then(|p| ab.resolve(fi, p)) else {
                continue;
            };
            let m = MeshData::load(&ab, mref).unwrap();
            assert_eq!(m.skin_indices.len(), m.vertex_count, "{}", m.name);
            assert_eq!(m.bind_poses.len(), r.array("m_Bones").len(), "{}", m.name);
            for (ix, w) in m.skin_indices.iter().zip(&m.skin_weights) {
                let sum: f32 = w.iter().sum();
                assert!((sum - 1.0).abs() < 1e-3, "{}: weights {w:?}", m.name);
                for k in 0..4 {
                    assert!(
                        w[k] == 0.0 || (ix[k] as usize) < m.bind_poses.len(),
                        "{}: index {ix:?}",
                        m.name
                    );
                }
            }
            n += 1;
        }
    }
    assert!(n > 0, "no skinned mesh in the corpus");
    println!("{n} skinned renderers");
}
