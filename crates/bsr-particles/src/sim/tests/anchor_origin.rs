use super::*;
use crate::scene::{DumpAnchor, NodeView, ParticleScene};

#[test]
fn a_scene_anchor_reads_the_animator_rate_from_its_own_origin() {
    let t = tag(0.0, 0.0, 100.0, 3.0, 5.0);
    let streams = Rc::new(GameStreams::default());
    let (gseed, origin, clock) = (4242u32, 1.5, 9.0);
    let rates = [2.0, 2.0, 6.0, 6.0, 3.0, 3.0, 3.0, 3.0, 8.0, 8.0, 8.0, 8.0];
    let times: Vec<f64> = (0..rates.len()).map(|i| i as f64).collect();
    let mut probe = Sim::new(&t, 1, streams.clone());
    probe.set_rate_profile(0.0, &times, &rates);
    probe.set_animator_origin(origin);
    let seg = probe.segments()[0];
    let b = probe.initial_block_len;
    let mut truth: Vec<(f64, u32)> = (0..)
        .map(|j| (j, probe.rate_birth(seg, j)))
        .take_while(|&(_, t0)| t0 <= clock)
        .filter(|&(_, t0)| clock - t0 < 3.0)
        .map(|(j, t0)| (clock - t0, streams.raw(gseed, j * b).unwrap()))
        .collect();
    let parts: Vec<DumpParticle> = truth
        .iter()
        .map(|&(age, rs)| DumpParticle {
            age,
            life: 3.0,
            random_seed: Some(rs),
            ..Default::default()
        })
        .collect();
    let n = parts.len();
    assert!(n > 10);
    let extras = json!({ "psys": t });
    let views = [NodeView {
        name: "ChargeF",
        parent: None,
        extras: &extras,
    }];
    let anchored = |stale: f64, origin: f64| {
        let mut scene = ParticleScene::new(&views, false, 1);
        scene.set_rate_profile_local(0, &times, &rates);
        scene.set_force_origin(0, stale);
        let log = scene.anchor_dump(
            0,
            Some(DumpAnchor {
                seed: gseed,
                clock,
                origin,
                particles: &parts,
                frames: &[],
            }),
        );
        let sim = &mut scene.systems[0].sim;
        let mut alive = Vec::new();
        sim.alive(clock, &mut alive);
        let state: Vec<(f64, u32)> = alive
            .iter()
            .map(|a| (a.age, sim.random_seed_of(a.index, a.birth)))
            .collect();
        (log, state)
    };
    let fresh = anchored(0.0, origin);
    assert!(
        fresh.0.contains(&format!("{n} of {n} listed found")),
        "{}",
        fresh.0
    );
    let mut seeds: Vec<(f64, u32)> = fresh.1.clone();
    seeds.sort_by(|x, y| x.0.total_cmp(&y.0));
    truth.sort_by(|x, y| x.0.total_cmp(&y.0));
    assert_eq!(
        seeds.iter().map(|s| s.1).collect::<Vec<_>>(),
        truth.iter().map(|s| s.1).collect::<Vec<_>>()
    );
    assert_eq!(anchored(4.0, origin), fresh);
    assert_eq!(anchored(origin, origin), fresh);
    let early = anchored(origin, 0.0);
    assert!(
        !early.0.contains(&format!("{n} of {n} listed found")),
        "{}",
        early.0
    );
}
