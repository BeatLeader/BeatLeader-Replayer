//! The JS player's A-Frame stage, from its MIT-licensed assets in `assets/`, as a `.bsenv` pack.

mod builder;
mod geometry;
mod lighting;
#[cfg(test)]
mod tests;
mod textures;

use bsr_pack::{tag, Material, Meta, Writer, VERTEX_STRIDE};
use builder::Builder;
use geometry::{
    additive_region, atlas_uv, centroid, euler, normal_region, read_obj, transformed,
    AdditiveRegion, NormalRegion, Tri, Vert,
};
use glam::{Quat, Vec2, Vec3};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use textures::{atlas_texel, downscale, levels, texture};

/// InstancedMaterialLightWithId writing the light's color to `_Color` of the subtree's renderers.
fn light(id: i32) -> Value {
    json!({"lightId": id, "class": "InstancedMaterialLightWithId", "colorProperty": "_Color", "intensity": 1.0, "minAlpha": 0.0, "multiplyColorByAlpha": 0, "setColorOnly": false})
}

fn with_part(mut extras: Value, name: &str) -> Value {
    extras["part"] = json!(name);
    extras
}

fn material(name: &str, mode: u32, queue: i32, color: [f32; 4], tex: u32) -> Material {
    Material {
        name: name.to_string(),
        entry: Some(
            json!({"shader": "Classic/Stage", "renderQueue": queue, "keywords": [], "params": {"_Mode": mode, "_Color": color}}),
        ),
        main_texture: Some(tex),
        textures: BTreeMap::new(),
        base_color: [1.0; 4],
        double_sided: false,
    }
}

pub(crate) fn hex(s: &str, a: f32) -> [f32; 4] {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap();
    [
        ((v >> 16) & 255) as f32 / 255.0,
        ((v >> 8) & 255) as f32 / 255.0,
        (v & 255) as f32 / 255.0,
        a,
    ]
}

const MODE_STAGE: u32 = 0;
const MODE_BACKGLOW: u32 = 1;
const MODE_NEON: u32 = 2;
const MODE_CORE: u32 = 3;
const MODE_FLOOR: u32 = 4;
const MODE_COLUMNS: u32 = 5;
const MODE_TWISTER: u32 = 6;

/// Event type t -> id t + 1, as the game's v2 environments.
const ID_BACK: i32 = 1;
const ID_TUNNEL: i32 = 2;
const ID_LEFT_LASERS: i32 = 3;
const ID_RIGHT_LASERS: i32 = 4;
const ID_FLOOR: i32 = 5;

pub fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets")
}

pub fn gzip(pack: &[u8]) -> Vec<u8> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(9));
    gz.write_all(pack).expect("gzip");
    gz.finish().expect("gzip")
}

pub fn build(assets: &Path) -> Vec<u8> {
    let mut b = Builder::default();
    let mut texels = Vec::new();

    let atlas = image::open(assets.join("atlas.png"))
        .expect("atlas.png")
        .to_rgba8();
    assert_eq!((atlas.width(), atlas.height()), (4096, 2048), "atlas size");
    let right = image::imageops::crop_imm(&atlas, 2048, 0, 2048, 2048).to_image();
    let atlas_levels = levels(&downscale(&right, 4), &mut texels);
    let floorenv = image::open(assets.join("floorenv.jpg"))
        .expect("floorenv.jpg")
        .to_rgba8();
    let floor_levels = levels(&downscale(&floorenv, 4), &mut texels);
    let textures = vec![
        texture("atlas.png", atlas_levels),
        texture("floorenv.jpg", floor_levels),
    ];
    const ATLAS: u32 = 0;
    const FLOORENV: u32 = 1;

    // queues: the JS render-order "background, additive, middle"
    let white = [1.0; 4];
    let materials = vec![
        material("ClassicStage", MODE_STAGE, 2000, white, ATLAS),
        material("ClassicBackglow", MODE_BACKGLOW, 2501, white, ATLAS),
        material("ClassicNeon", MODE_NEON, 2502, white, ATLAS),
        material("ClassicLaserCore", MODE_CORE, 2502, white, ATLAS),
        // materials.js TEXT_NORMAL, as a constant
        material(
            "ClassicTextGlow",
            MODE_NEON,
            2502,
            hex("#444444", 1.0),
            ATLAS,
        ),
        material("ClassicFloor", MODE_FLOOR, 2000, white, FLOORENV),
        material("ClassicColumns", MODE_COLUMNS, 2000, white, ATLAS),
        material("ClassicTwister", MODE_TWISTER, 2000, white, ATLAS),
    ];
    let (m_stage, m_backglow, m_neon, m_core, m_textglow, m_floor, m_columns, m_twister) =
        (0, 1, 2, 3, 4, 5, 6, 7);

    let normal = read_obj(&assets.join("stagenormal.obj"));
    let additive = read_obj(&assets.join("stageadditive.obj"));
    let part = |tris: &[Tri], f: &dyn Fn(Vec2) -> bool| -> Vec<Tri> {
        tris.iter().filter(|t| f(centroid(t))).copied().collect()
    };
    let mut plain = part(&normal, &|c| normal_region(c) == NormalRegion::Plain);
    let mut backglow = part(&normal, &|c| normal_region(c) == NormalRegion::Backglow);
    let skipped_sky = normal
        .iter()
        .filter(|t| normal_region(centroid(t)) == NormalRegion::Sky)
        .count();
    let mut tunnel = part(&additive, &|c| additive_region(c) == AdditiveRegion::Tunnel);
    let mut floor_neon = part(&additive, &|c| additive_region(c) == AdditiveRegion::Floor);
    let mut text_glow = part(&additive, &|c| {
        additive_region(c) == AdditiveRegion::TextGlow
    });
    let other = additive
        .iter()
        .filter(|t| {
            matches!(
                additive_region(centroid(t)),
                AdditiveRegion::Plain | AdditiveRegion::LeftLaser | AdditiveRegion::RightLaser
            )
        })
        .count();
    assert_eq!(
        other, 0,
        "stageadditive.obj: triangles outside the light masks"
    );
    for t in [
        &mut plain,
        &mut backglow,
        &mut tunnel,
        &mut floor_neon,
        &mut text_glow,
    ] {
        atlas_uv(t);
    }
    println!("stagenormal: {} structure + {} back-glow triangles ({skipped_sky} sky left out); stageadditive: tunnel {}, floor {}, text glow {}", plain.len(), backglow.len(), tunnel.len(), floor_neon.len(), text_glow.len());

    // the JS leftlaser.obj samples the right-laser mask too; here each side its own
    let laser = |file: &str| -> (Vec<Tri>, Vec<Tri>) {
        let tris = read_obj(&assets.join(file));
        let (mut core, mut glow): (Vec<Tri>, Vec<Tri>) = tris
            .iter()
            .partition(|t| additive_region(centroid(t)) == AdditiveRegion::Plain);
        atlas_uv(&mut core);
        atlas_uv(&mut glow);
        (core, glow)
    };

    // twister.js: a 4-segment lathe per ring, its UVs on a dark atlas texel sampled at full size
    // (the quarter-size copy blends in the white texel beside it)
    let ring_texel = atlas_texel(&atlas, Vec2::new(0.77, 0.001));
    let twister_ring = |radius: f32| {
        let th = 0.37f32;
        let profile = [
            Vec2::new(radius - th, th),
            Vec2::new(radius - th, -th),
            Vec2::new(radius + th, -th),
            Vec2::new(radius + th, th),
            Vec2::new(radius - th, th),
        ];
        let segments = 4;
        let grid: Vec<Vec<Vec3>> = (0..=segments)
            .map(|i| {
                let phi = i as f32 / segments as f32 * std::f32::consts::TAU;
                profile
                    .iter()
                    .map(|p| Vec3::new(phi.sin() * p.x, p.y, phi.cos() * p.x))
                    .collect()
            })
            .collect();
        let uv = Vec2::new((0.77 - 0.5) * 2.0, 0.001);
        let v = |p: Vec3| Vert {
            position: p,
            normal: Vec3::Y,
            uv,
            uv1: Vec2::ZERO,
            color: ring_texel,
        };
        let mut tris = Vec::new();
        for i in 0..segments {
            for j in 0..profile.len() - 1 {
                let (a, bb, c, d) = (
                    grid[i][j],
                    grid[i + 1][j],
                    grid[i + 1][j + 1],
                    grid[i][j + 1],
                );
                // LatheGeometry's faces (a, b, d), (b, c, d)
                tris.push([v(a), v(bb), v(d)]);
                tris.push([v(bb), v(c), v(d)]);
            }
        }
        transformed(
            &tris,
            glam::Mat4::from_quat(euler(std::f32::consts::FRAC_PI_2, 0.0, 0.0)),
        )
    };

    // audio-columns.js: one box per side and bin (32), 0.55 apart in z
    let columns = {
        let boxv = read_obj(&assets.join("audiocolumn.obj"));
        let mut tris = Vec::new();
        let mut z = 0.0f32;
        for bin in 0..32 {
            for side in [1.0f32, -1.0] {
                // tick(): the first-made boxes take the highest bins
                let level_bin = 31 - bin;
                for t in &boxv {
                    tris.push(t.map(|c| Vert {
                        position: Vec3::new(
                            c.position.x + side * 18.0,
                            c.position.y.signum(),
                            c.position.z + z,
                        ),
                        uv: Vec2::new((c.uv.x - 0.5) * 2.0, c.uv.y),
                        uv1: Vec2::new(level_bin as f32, c.position.y.signum()),
                        color: atlas_texel(&atlas, c.uv),
                        ..c
                    }));
                }
                z -= 0.55;
            }
        }
        tris
    };

    // stage.html: a 3 x 2 plane, rotation (-90, 0, 0)
    let floor = {
        let c = |x: f32, y: f32| Vert {
            position: Vec3::new(x * 1.5, 0.0, -y),
            normal: Vec3::Y,
            uv: Vec2::new((x + 1.0) * 0.5, (y + 1.0) * 0.5),
            uv1: Vec2::ZERO,
            color: [255; 4],
        };
        let (a, bb, cc, d) = (c(-1.0, 1.0), c(1.0, 1.0), c(-1.0, -1.0), c(1.0, -1.0));
        vec![[a, cc, bb], [cc, d, bb]]
    };

    let root = b.node(
        "ClassicEnvironment",
        None,
        Vec3::ZERO,
        Quat::IDENTITY,
        Vec3::ONE,
        None,
        json!({}),
    );
    let stage = b.node(
        "Stage",
        Some(root),
        Vec3::new(0.0, -1.0, 0.0),
        Quat::IDENTITY,
        Vec3::ONE,
        None,
        json!({}),
    );
    let mesh = b.mesh(
        "stagenormal",
        vec![(plain, m_stage), (backglow, m_backglow)],
    );
    b.node(
        "StageNormal",
        Some(stage),
        Vec3::ZERO,
        Quat::IDENTITY,
        Vec3::ONE,
        Some(mesh),
        with_part(light(ID_BACK), "platform"),
    );
    let mesh = b.mesh("tunnelneon", vec![(tunnel, m_neon)]);
    b.node(
        "TunnelNeon",
        Some(stage),
        Vec3::ZERO,
        Quat::IDENTITY,
        Vec3::ONE,
        Some(mesh),
        with_part(light(ID_TUNNEL), "platform"),
    );
    let mesh = b.mesh("floorneon", vec![(floor_neon, m_neon)]);
    b.node(
        "FloorNeon",
        Some(stage),
        Vec3::ZERO,
        Quat::IDENTITY,
        Vec3::ONE,
        Some(mesh),
        with_part(light(ID_FLOOR), "platform"),
    );
    let mesh = b.mesh("textglow", vec![(text_glow, m_textglow)]);
    b.node(
        "TextGlow",
        Some(stage),
        Vec3::ZERO,
        Quat::IDENTITY,
        Vec3::ONE,
        Some(mesh),
        with_part(json!({}), "platform"),
    );

    // three.js Euler XYZ applies Y after Z: the spin is on a base node holding the tilted laser
    let (left_core, left_glow) = laser("leftlaser.obj");
    let (right_core, right_glow) = laser("rightlaser.obj");
    let left_mesh = b.mesh("leftlaser", vec![(left_core, m_core), (left_glow, m_neon)]);
    let right_mesh = b.mesh(
        "rightlaser",
        vec![(right_core, m_core), (right_glow, m_neon)],
    );
    for (side, dir, event, id, mesh) in [
        ("Left", -1.0f32, 12, ID_LEFT_LASERS, left_mesh),
        ("Right", 1.0, 13, ID_RIGHT_LASERS, right_mesh),
    ] {
        let group = b.node(
            &format!("{side}Lasers"),
            Some(stage),
            Vec3::ZERO,
            Quat::IDENTITY,
            Vec3::ONE,
            None,
            with_part(json!({}), "lasers"),
        );
        for k in 0..5 {
            let rot_id = if dir < 0.0 { k } else { 5 + k };
            let base = b.node(
                &format!("{side}Laser{k}"),
                Some(group),
                Vec3::new(5.0 * dir, 2.0, -40.0 - 4.0 * k as f32),
                euler(0.0, 35f32.to_radians() * dir, 0.0),
                Vec3::ONE,
                None,
                // speedMult 2.25: 20 deg/s per value in the game's effect, 45 in the JS stage
                json!({"laserRot": [{"rotId": rot_id, "eventType": event, "axis": [0.0, 1.0, 0.0], "speedMult": 2.25, "startAngle": 0.0, "randomSign": 1, "randomRange": 180.0}]}),
            );
            b.node(
                "Laser",
                Some(base),
                Vec3::ZERO,
                euler(0.0, 0.0, 50f32.to_radians() * dir),
                Vec3::new(1.0, 5.0, 1.0),
                Some(mesh),
                light(id),
            );
        }
    }

    let twister = b.node(
        "Twister",
        Some(root),
        Vec3::new(0.0, 0.0, -35.0),
        Quat::IDENTITY,
        Vec3::ONE,
        None,
        with_part(json!({}), "twister"),
    );
    for s in 0..12 {
        let mesh = b.mesh(
            &format!("twister{s}"),
            vec![(twister_ring(6.0 + 0.4 * s as f32), m_twister)],
        );
        let mut extras = light(ID_BACK);
        extras["classicTwisterRing"] = json!(s);
        b.node(
            &format!("Ring{s}"),
            Some(twister),
            Vec3::new(0.0, 0.0, 1.4 * s as f32),
            Quat::IDENTITY,
            Vec3::ONE,
            Some(mesh),
            extras,
        );
    }

    let mesh = b.mesh("audiocolumns", vec![(columns, m_columns)]);
    b.node(
        "AudioColumns",
        Some(root),
        Vec3::new(0.0, -19.0, 5.0),
        Quat::IDENTITY,
        Vec3::ONE,
        Some(mesh),
        with_part(light(ID_BACK), "audioColumns"),
    );

    let mesh = b.mesh("floor", vec![(floor, m_floor)]);
    b.node(
        "Floor",
        Some(root),
        Vec3::ZERO,
        Quat::IDENTITY,
        Vec3::ONE,
        Some(mesh),
        with_part(json!({}), "floor"),
    );

    while b.indices.len() % 4 != 0 {
        b.indices.push(0);
    }
    assert_eq!(b.vertices.len(), b.vtotal as usize * VERTEX_STRIDE);

    let lighting = lighting::lighting();

    let meta = Meta {
        env: "classic".into(),
        scene: Some("ClassicEnvironment".into()),
        source: "bsr-classic: BeatSaber-Web-Replays origin/master stage".into(),
        vertex_count: b.vtotal,
        index_count: b.itotal,
    };
    println!(
        "{} nodes, {} meshes, {} vertices, {} indices, texels {} bytes",
        b.nodes.len(),
        b.meshes.len(),
        b.vtotal,
        b.itotal,
        texels.len()
    );
    let mut w = Writer::default();
    w.json(tag::META, &meta);
    w.json(tag::NODES, &b.nodes);
    w.json(tag::MESHES, &b.meshes);
    w.json(tag::MATERIALS, &materials);
    w.json(tag::TEXTURES, &textures);
    w.json(tag::ENV_DATA, &json!({"lighting": lighting}));
    w.raw(tag::VERTICES, b.vertices);
    w.raw(tag::INDICES, b.indices);
    w.raw(tag::TEXELS, texels);
    w.finish()
}
