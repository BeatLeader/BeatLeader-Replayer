use super::*;

/// A burst of 999 999 per 5 s loop into a cap of 1000, living ~forever.
#[test]
fn huge_burst_into_a_small_cap() {
    let mut s = Sim::new(
        &tag(999_999.0, 0.0, 1000.0, 999_999.0, 5.0),
        1,
        Rc::new(GameStreams::default()),
    );
    assert!(s.cap_binds);
    let mut out = Vec::new();
    let t0 = std::time::Instant::now();
    s.alive(125.0, &mut out);
    assert!(t0.elapsed().as_secs_f64() < 1.0, "{:?}", t0.elapsed());
    assert_eq!(out.len(), 1000);
    assert!(out.iter().all(|a| a.birth == 0.0));
    assert!(s.schedule.as_ref().unwrap().births.len() <= 1000);
    assert!(s.over_limit.is_none());
}

/// An Animator raising rateOverTime from 0: a birth where the rate's integral passes each count.
#[test]
fn rate_profile_from_zero() {
    let mut s = Sim::new(
        &tag(0.0, 0.0, 1000.0, 100.0, 5.0),
        1,
        Rc::new(GameStreams::default()),
    );
    assert!(!s.emits);
    // 0 up to 1 s, 10/s from 1.1 s
    let rates: Vec<f64> = (0..=40).map(|i| if i <= 10 { 0.0 } else { 10.0 }).collect();
    s.set_rate_profile(0.0, 0.1, &rates);
    assert!(s.emits);
    let mut out = Vec::new();
    s.alive(2.0, &mut out);
    let mut births: Vec<f64> = out.iter().map(|a| a.birth).collect();
    births.sort_by(f64::total_cmp);
    assert_eq!(births.len(), 9, "{births:?}");
    for (k, b) in births.iter().enumerate() {
        assert!((b - (1.15 + 0.1 * k as f64)).abs() < 1e-9, "{births:?}");
    }
    // past the samples the last rate holds
    out.clear();
    s.alive(10.0, &mut out);
    assert!(out.iter().any(|a| (a.birth - 9.95).abs() < 1e-9));
}

#[test]
fn over_the_viewer_limits() {
    // a cap-bound schedule whose 10^6 slots refill every second
    let mut s = Sim::new(
        &tag(0.0, 1.0e7, 1.0e6, 1.0, 5.0),
        1,
        Rc::new(GameStreams::default()),
    );
    let mut out = Vec::new();
    s.alive(20.0, &mut out);
    assert!(out.is_empty());
    assert!(
        s.over_limit
            .as_ref()
            .is_some_and(|w| w.contains("emission schedule")),
        "{:?}",
        s.over_limit
    );
    // a live window of 2 * 10^6 (rate x lifetime under the cap)
    let mut s = Sim::new(
        &tag(0.0, 2.0e5, 1.0e8, 10.0, 5.0),
        1,
        Rc::new(GameStreams::default()),
    );
    assert!(!s.cap_binds);
    s.alive(20.0, &mut out);
    assert!(out.is_empty());
    assert!(
        s.over_limit
            .as_ref()
            .is_some_and(|w| w.contains("live window")),
        "{:?}",
        s.over_limit
    );
}

#[test]
fn schedule_skips_a_full_cap() {
    // one never-dying particle emitted at 10^4 per second (a CustomModels note's block)
    let mut s = Sim::new(
        &tag(0.0, 1.0e4, 1.0, 1.0e10, 5.0),
        1,
        Rc::new(GameStreams::default()),
    );
    let mut out = Vec::new();
    s.alive(30.0, &mut out);
    assert!(s.over_limit.is_none(), "{:?}", s.over_limit);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].index, 0);
    assert!((out[0].birth - 1.0e-4).abs() < 1e-12);
    for (burst, rate, max, life) in [
        (3.0, 40.0, 4.0, 0.37),
        (0.0, 25.0, 2.0, 0.5),
        (5.0, 7.0, 6.0, 1.3),
    ] {
        let mut s = Sim::new(
            &tag(burst, rate, max, life, 2.0),
            1,
            Rc::new(GameStreams::default()),
        );
        assert!(s.cap_binds);
        s.ensure_schedule(30.0);
        let mut offered = Vec::new();
        for seg in s.segments() {
            s.births(
                seg,
                seg.0,
                s.schedule_until,
                s.max_particles as u64,
                |k, t| offered.push((t, k)),
            );
        }
        offered.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        let mut deaths: Vec<f64> = Vec::new();
        let mut want = Vec::new();
        for (t, k) in offered {
            deaths.retain(|&d| d > t + 1e-9);
            if deaths.len() >= s.max_particles {
                continue;
            }
            deaths.push(t + s.lifetime_of(k, t, Some(want.len())));
            want.push((t, k));
        }
        let got = s.schedule.as_ref().unwrap();
        assert_eq!(got.indices.len(), want.len());
        for (i, (t, k)) in want.iter().enumerate() {
            assert_eq!(got.indices[i], *k);
            assert!((got.births[i] - t).abs() < 1e-12);
        }
    }
}

#[test]
fn death_sub_emitter_and_grace() {
    // parent: one particle per second living 2 s; child: a burst of 3, living 1 s
    let mut parent = Sim::new(
        &tag(0.0, 1.0, 100.0, 2.0, 5.0),
        1,
        Rc::new(GameStreams::default()),
    );
    let mut child = Sim::new(
        &tag(3.0, 0.0, 100.0, 1.0, 5.0),
        2,
        Rc::new(GameStreams::default()),
    );
    child.attach_to_parent(&json!({"type": 2, "properties": 0, "emitProbability": 1.0}));
    let mut born = Vec::new();
    parent.born_since(10.0 - 2.0 - 1.0, 10.0, &mut born);
    let mut out = Vec::new();
    child.alive_sub(10.0, &born, &mut out);
    assert!(out.is_empty(), "off by default");
    child.death_sub_emitters = true;
    child.alive_sub(10.0, &born, &mut out);
    // parents born at 7, 8 (deaths 9, 10): the 3 children of the death at 9 are dead
    assert_eq!(out.len(), 3, "{out:?}");
    assert!(out.iter().all(|a| a.birth == 10.0 && a.age == 0.0));
    // born at 9 and 10 alive, at 7 and 8 dead for 1 s and 0 s
    out.clear();
    parent.alive_until(10.0, 1.5, &mut out);
    let dead = out.iter().filter(|a| a.age >= a.life).count();
    assert_eq!((out.len() - dead, dead), (2, 2), "{out:?}");
}
