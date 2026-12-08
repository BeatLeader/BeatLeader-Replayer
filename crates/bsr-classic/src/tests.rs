use super::*;
use bsr_game::{LightFrame, LightOptions, LightShow, NodeRef, ReplayTrack};

fn pack_bytes() -> Vec<u8> {
    build(&assets())
}

#[test]
fn pack_is_reproducible_and_complete() {
    let bytes = pack_bytes();
    assert!(bytes == pack_bytes(), "the build is deterministic");
    let p = bsr_pack::Pack::read(&bytes).expect("pack");
    assert!(p.materials.iter().all(
        |m| m.entry.as_ref().unwrap()["shader"] == "Classic/Stage" && m.main_texture.is_some()
    ));
    let parts = |id: i64| {
        p.nodes
            .iter()
            .filter(|n| n.extras["lightId"].as_i64() == Some(id))
            .count()
    };
    // id 1: the stage, the 12 twister rings, the columns; 2 / 5: the tunnel / floor neons; 3 / 4:
    // five lasers a side
    assert_eq!(
        [parts(1), parts(2), parts(3), parts(4), parts(5)],
        [14, 1, 5, 5, 1]
    );
    assert_eq!(
        p.nodes
            .iter()
            .filter(|n| n.extras["classicTwisterRing"].is_u64())
            .count(),
        12
    );
    assert_eq!(
        p.nodes
            .iter()
            .filter(|n| n.extras["laserRot"].is_array())
            .count(),
        10
    );
    let tagged = |name: &str| {
        p.nodes
            .iter()
            .filter(|n| n.extras["part"] == name)
            .map(|n| n.name.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        tagged("platform"),
        ["StageNormal", "TunnelNeon", "FloorNeon", "TextGlow"]
    );
    assert_eq!(tagged("lasers"), ["LeftLasers", "RightLasers"]);
    assert_eq!(
        (tagged("twister"), tagged("audioColumns"), tagged("floor")),
        (vec!["Twister"], vec!["AudioColumns"], vec!["Floor"])
    );
    // texture levels in table order (the streaming upload relies on it), full mip chains
    let mut end = 0;
    for t in &p.textures {
        for l in &t.levels {
            assert!(l.offset >= end && l.size == t.format.level_size(l.width, l.height));
            end = l.offset + l.size;
        }
        assert_eq!(t.levels.last().map(|l| (l.width, l.height)), Some((1, 1)));
    }
    assert_eq!(p.env_data["lighting"]["objectStyle"], "classic");
    for m in &p.meshes {
        for pr in &m.primitives {
            assert!(
                pr.index_count % 3 == 0
                    && pr.index_count > 0
                    && pr.base_vertex + pr.vertex_count <= p.meta.vertex_count,
                "{}",
                m.name
            );
        }
    }
}

#[test]
fn light_show_drives_the_stage() {
    const MAP: &str =
        r"D:\bsq-perf\pcref\webparity\maps\9B17D921D39958718C48CC1CDC0114794882EE12.zip";
    const REPLAY: &str = r"D:\bsq-perf\pcref\webparity\replays\34862894.bsor";
    let (Ok(zip), Ok(bsor)) = (std::fs::read(MAP), std::fs::read(REPLAY)) else {
        eprintln!("catalog map not found: skipped");
        return;
    };
    let files =
        bsr_format::package::MapFiles::from_entries(bsr_format::zip::read_zip(&zip).unwrap());
    let replay = bsr_format::bsor::decode(&bsor).unwrap();
    let map = files
        .load(&replay.info.mode, &replay.info.difficulty)
        .unwrap()
        .unwrap();
    let track = ReplayTrack::new(&replay);
    let bytes = pack_bytes();
    let pack = bsr_pack::Pack::read(&bytes).unwrap();
    let mut show = LightShow::new(
        &map,
        &pack,
        &track.times,
        &LightOptions {
            time_scale: track.time_scale,
            ..LightOptions::default()
        },
    );
    let rig = show.rig().clone();
    let mut f = LightFrame::default();
    let mut at = |t: f64| {
        show.frame(t, &mut f);
        f.clone()
    };
    let (red, bg_off, black) = (
        hex("#f01978", 1.0),
        hex("#081a0f", 1.0),
        [0.0, 0.0, 0.0, 1.0],
    );
    let close =
        |a: [f32; 4], b: [f32; 4], tol: f32| a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= tol);
    // 61.736 type 2 value 0: the left lasers off at once; 61.240 type 0 value 0: the back glow
    // fades to BG_OFF over 500 ms (61.73: nearly there)
    assert_eq!(at(61.9).id_colors[3], black);
    assert!(
        close(at(61.735).id_colors[1], bg_off, 0.03),
        "{:?}",
        at(61.735).id_colors[1]
    );
    // 62.479 types 0 / 1 / 4 value 5: red on in 5 ms (the back glow its own BG_RED)
    let on = at(62.6);
    assert!(
        close(on.id_colors[1], hex("#ff1f81", 1.0), 1e-4) && close(on.id_colors[5], red, 1e-4),
        "{:?}",
        &on.id_colors[1..6]
    );
    // 62.727 type 4 value 7: from the bright red to red over 500 ms; 73 ms in: g 0.439 -> 0.389
    let g = at(62.8).id_colors[5][1];
    assert!((g - 0.389).abs() < 0.02, "{g}");
    let lasers: Vec<usize> = rig
        .units
        .iter()
        .enumerate()
        .filter(|(_, u)| u.light_id == 3)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(lasers.len(), 5);
    let fr = at(62.02);
    assert!(lasers.iter().all(|&u| fr.units[u].color == fr.id_colors[3]));
    // 61.988 event 12 value 7: the left lasers spin (45 deg/s per value)
    let base = pack
        .nodes
        .iter()
        .position(|n| n.name == "LeftLaser0")
        .unwrap() as u32;
    let ti = rig
        .transforms
        .iter()
        .position(|r| *r == NodeRef::scene(base))
        .expect("the laser's spin drives its base");
    let (r0, r1) = (
        at(62.1).transforms[ti].rotation,
        at(62.3).transforms[ti].rotation,
    );
    let turned = r0.angle_between(r1).to_degrees();
    assert!((turned - 0.2 * 7.0 * 45.0).abs() < 2.0, "{turned}");
    // the twister: ring k at 3 · 1.05^k times the twist, which the ring events move (62.810 event
    // 8)
    let ring = |k: usize| {
        let n = pack
            .nodes
            .iter()
            .position(|n| n.name == format!("Ring{k}"))
            .unwrap() as u32;
        rig.transforms
            .iter()
            .position(|r| *r == NodeRef::scene(n))
            .expect("the ring's twist")
    };
    let fr = at(63.6);
    let (a0, a11) = (
        fr.transforms[ring(0)].rotation.to_axis_angle(),
        fr.transforms[ring(11)].rotation.to_axis_angle(),
    );
    assert!(a0.1 > 1e-3 && (a0.0.z.abs() - 1.0).abs() < 1e-4, "{a0:?}");
    assert!(
        (a11.1 / a0.1 - 1.05f32.powi(11)).abs() < 1e-3,
        "{a0:?} {a11:?}"
    );
    assert!(
        at(62.8).transforms[ring(0)]
            .rotation
            .angle_between(fr.transforms[ring(0)].rotation)
            > 1e-3
    );
}
