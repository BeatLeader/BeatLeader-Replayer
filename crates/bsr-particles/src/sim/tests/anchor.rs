use super::*;
use crate::rng::{generate_random, GAME_HASH_ROTATION};

/// The game drew emission j from block j + 3 of seed 12345, its clock 0.13 s ahead of ours.
#[test]
#[allow(clippy::approx_constant)]
fn anchor_dump_finds_the_game_stream() {
    let mut t = tag(0.0, 2.0, 100.0, 10.0, 5.0);
    t["modules"]["RotationModule"] =
        json!({"enabled": true, "curve": {"m": 3, "n": 0.0, "s": 0.785398}});
    let streams = Rc::new(GameStreams::default());
    let (gseed, lead, extra) = (12345u32, 0.13, 3i64);
    let probe = Sim::new(&t, 1, streams.clone());
    let b = probe.initial_block_len;
    let (r, w) = (2.0, 0.785398);
    let truth: Vec<(f64, u32, f64)> = (40..60)
        .map(|j: i64| {
            let age = 30.0 + lead - (j + 1) as f64 / r;
            let rs = streams.raw(gseed, (j + extra) * b).unwrap();
            (
                age,
                rs,
                (w * generate_random(rs, GAME_HASH_ROTATION, 0) * age).to_degrees(),
            )
        })
        .collect();
    for with_seeds in [true, false] {
        let mut s = Sim::new(&t, 1, streams.clone());
        let parts: Vec<DumpParticle> = truth
            .iter()
            .map(|&(age, rs, deg)| DumpParticle {
                age,
                life: 10.0,
                random_seed: with_seeds.then_some(rs),
                size: Some(1.0),
                rotation_3d: Some([0.0, 0.0, deg]),
            })
            .collect();
        let log = s.anchor_dump(gseed, 30.0, &parts).unwrap();
        assert!((s.tau_shift - lead).abs() < 1e-9, "{log}");
        assert!(log.contains("20 of 20 listed found"), "{log}");
        let mut out = Vec::new();
        s.alive(30.0 + s.tau_shift, &mut out);
        assert_eq!(out.len(), 20);
        let ctx = SystemFrame::identity([0.0, -GRAVITY, 0.0]);
        for a in &out {
            let st = s.state(a.index, a.birth, a.age, a.life, &ctx);
            let g = truth
                .iter()
                .find(|x| (x.0 - a.age).abs() < 1e-6)
                .expect("the game's age");
            assert!(
                (st.rotation.to_degrees() - g.2).abs() < 1e-6,
                "{} vs {} ({log})",
                st.rotation.to_degrees(),
                g.2
            );
        }
    }
    // nothing the dump shows identifies the draws: hashed, nothing kept
    let mut s = Sim::new(&t, 1, streams.clone());
    let parts = [DumpParticle {
        age: 1.0,
        life: 10.0,
        random_seed: None,
        size: None,
        rotation_3d: None,
    }];
    assert!(s.anchor_dump(gseed, 30.0, &parts).is_err());
    assert!(s.game_sequence.is_none());
}
