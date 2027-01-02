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

fn grid(n: usize, step: f64) -> Vec<f64> {
    (0..=n).map(|i| i as f64 * step).collect()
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
    // 0 up to 1 s, 10/s after
    let rates: Vec<f64> = (0..=40).map(|i| if i <= 10 { 0.0 } else { 10.0 }).collect();
    s.set_rate_profile(0.0, &grid(40, 0.1), &rates);
    assert!(s.emits);
    let mut out = Vec::new();
    s.alive(1.95, &mut out);
    let mut births: Vec<f64> = out.iter().map(|a| a.birth).collect();
    births.sort_by(f64::total_cmp);
    assert_eq!(births.len(), 9, "{births:?}");
    for (k, b) in births.iter().enumerate() {
        assert!((b - (1.1 + 0.1 * k as f64)).abs() < 1e-9, "{births:?}");
    }
    // past the samples the last rate holds
    out.clear();
    s.alive(10.0, &mut out);
    assert!(out.iter().any(|a| (a.birth - 9.9).abs() < 1e-9));
}

/// Each frame emits over its interval at the rate written that frame.
#[test]
fn rate_profile_holds_each_frame_back_to_the_one_before() {
    let mut s = Sim::new(
        &tag(0.0, 0.0, 1000.0, 100.0, 5.0),
        1,
        Rc::new(GameStreams::default()),
    );
    let times = [0.011, 0.022, 0.034, 0.045];
    s.set_rate_profile(0.0, &times, &[0.0, 100.0, 100.0, 0.0]);
    let mut out = Vec::new();
    s.alive(1.0, &mut out);
    let mut births: Vec<f64> = out.iter().map(|a| a.birth).collect();
    births.sort_by(f64::total_cmp);
    assert_eq!(births.len(), 2, "{births:?}");
    assert!((births[0] - 0.021).abs() < 1e-9 && (births[1] - 0.031).abs() < 1e-9);
}

fn last_birth(s: &mut Sim, tau: f64) -> f64 {
    let mut out = Vec::new();
    s.alive(tau, &mut out);
    out.iter().map(|a| a.birth).fold(0.0, f64::max)
}

fn looping_samples(off: std::ops::Range<f64>) -> Vec<f64> {
    (0..=1200)
        .map(|i| f64::from(!off.contains(&(i as f64 / 60.0))))
        .collect()
}

/// Looping written off across a loop's end stops the emission there for good.
#[test]
fn looping_off_at_a_loop_end_stops_the_emission() {
    let new = || {
        Sim::new(
            &tag(0.0, 10.0, 1000.0, 5.0, 5.0),
            1,
            Rc::new(GameStreams::default()),
        )
    };
    let mut s = new();
    s.set_looping_profile(1.0 / 60.0, &looping_samples(9.7..10.4));
    let last = last_birth(&mut s, 12.0);
    assert!((last - 10.0).abs() < 1e-9, "{last}");
    let mut s = new();
    s.set_looping_profile(1.0 / 60.0, &looping_samples(3.0..4.0));
    let last = last_birth(&mut s, 12.0);
    assert!((last - 12.0).abs() < 1e-9, "{last}");
    // an Animator-activated system on its own time
    let mut s = new();
    s.set_looping_profile(1.0 / 60.0, &looping_samples(11.7..12.4));
    s.set_animator_origin(2.0);
    let last = last_birth(&mut s, 12.0);
    assert!((last - 10.0).abs() < 1e-9, "{last}");
    let mut t = tag(0.0, 10.0, 1000.0, 5.0, 5.0);
    t["looping"] = false.into();
    let mut s = Sim::new(&t, 1, Rc::new(GameStreams::default()));
    let last = last_birth(&mut s, 6.0);
    assert!((last - 5.0).abs() < 1e-9, "{last}");
    s.set_looping_profile(1.0 / 60.0, &looping_samples(7.0..20.0));
    let last = last_birth(&mut s, 12.0);
    assert!((last - 10.0).abs() < 1e-9, "{last}");
}

#[test]
fn late_activation_keeps_the_animator_clock() {
    let mut s = Sim::new(
        &tag(0.0, 0.0, 1000.0, 100.0, 5.0),
        1,
        Rc::new(GameStreams::default()),
    );
    // 10/s from Animator time 50 s, the system playing from 40 s
    let rates: Vec<f64> = (0..=600)
        .map(|i| if i <= 500 { 0.0 } else { 10.0 })
        .collect();
    s.set_rate_profile(0.0, &grid(600, 0.1), &rates);
    s.set_animator_origin(40.0);
    let mut out = Vec::new();
    s.alive(10.55, &mut out);
    let mut births: Vec<f64> = out.iter().map(|a| a.birth).collect();
    births.sort_by(f64::total_cmp);
    assert_eq!(births.len(), 5, "{births:?}");
    for (k, b) in births.iter().enumerate() {
        assert!((b - (10.1 + 0.1 * k as f64)).abs() < 1e-9, "{births:?}");
    }
}

/// A written rate of 0 neither stops nor restarts the system: its accumulator carries on.
#[test]
fn rate_profile_accumulates_across_a_zero_stretch() {
    let mut s = Sim::new(
        &tag(0.0, 10.0, 1000.0, 100.0, 5.0),
        1,
        Rc::new(GameStreams::default()),
    );
    s.set_rate_profile(0.0, &[0.25, 1.0, 2.0], &[10.0, 0.0, 10.0]);
    let mut out = Vec::new();
    s.alive(1.2, &mut out);
    let mut births: Vec<f64> = out.iter().map(|a| a.birth).collect();
    births.sort_by(f64::total_cmp);
    let want = [0.1, 0.2, 1.05, 1.15];
    assert_eq!(births.len(), want.len(), "{births:?}");
    assert!(
        births.iter().zip(want).all(|(b, w)| (b - w).abs() < 1e-9),
        "{births:?}"
    );
}

#[test]
fn rate_profile_count_just_short_of_a_particle() {
    let mut s = Sim::new(
        &tag(0.0, 0.0, 1000.0, 0.5, 5.0),
        1,
        Rc::new(GameStreams::default()),
    );
    // the integral stops 5e-8 short of 2 for 10 s
    let r = 10.0 - 2.5e-7;
    let rates: Vec<f64> = (0..=120)
        .map(|i| if i <= 2 || i > 100 { r } else { 0.0 })
        .collect();
    s.set_rate_profile(0.0, &grid(120, 0.1), &rates);
    let mut out = Vec::new();
    s.alive(5.0, &mut out);
    assert!(
        out.iter().all(|a| a.birth <= 5.0 && a.age >= 0.0),
        "{out:?}"
    );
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
fn later_loops_wait_for_slots_dead_trails_hold() {
    let streams = || Rc::new(GameStreams::default());
    let mut s = Sim::new(&tag(100.0, 0.0, 100.0, 41.8, 5.0), 1, streams());
    assert!(s.cap_binds);
    let mut out = Vec::new();
    s.alive(60.0, &mut out);
    assert_eq!(out.len(), 100);
    assert!(out.iter().all(|a| a.birth == 45.0), "{out:?}");
    s.set_slot_hold(0.75);
    let hold = 0.75 * 41.8;
    let mut births = Vec::new();
    for tau in [60.0, 74.0, 100.0, 200.0, 210.0] {
        out.clear();
        s.alive_until(tau, hold, &mut out);
        assert!(out.iter().all(|a| a.birth == out[0].birth));
        births.push((out.len(), out.first().map(|a| a.birth)));
    }
    assert_eq!(
        births,
        [
            (100, Some(0.0)),
            (0, None),
            (100, Some(75.0)),
            (100, Some(150.0)),
            (100, Some(150.0))
        ]
    );
    let s = Sim::new(&tag(200.0, 0.0, 1000.0, 999_999.0, 100_000.0), 1, streams());
    assert!(!s.cap_binds);
    let s = Sim::new(&tag(30.0, 0.0, 100.0, 30.0, 5.0), 1, streams());
    assert!(s.cap_binds);
    let s = Sim::new(&tag(30.0, 0.0, 100.0, 15.0, 5.0), 1, streams());
    assert!(!s.cap_binds);
    let s = Sim::new(&tag(30.0, 0.0, 100.0, 16.0, 5.0), 1, streams());
    assert!(s.cap_binds);
    let mut s = Sim::new(&tag(0.0, 10.0, 60.0, 5.0, 5.0), 1, streams());
    assert!(!s.cap_binds);
    s.set_slot_hold(0.5);
    assert!(s.cap_binds);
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

#[test]
fn looping_bursts_run_on_through_the_game_lanes_in_whole_blocks() {
    let streams = Rc::new(GameStreams::default());
    let mut s = Sim::new(&tag(30.0, 0.0, 15.0, 5.0, 5.0), 1, streams.clone());
    let seed = 4_128_673_998u32;
    assert!(s.set_game_burst(Some(seed)));
    let block_len = s.initial_block_len;
    let mut out = Vec::new();
    for (t, first) in [(0.5, 0), (5.5, 16), (10.5, 32)] {
        out.clear();
        s.alive(t, &mut out);
        assert_eq!(out.len(), 15);
        let mut drawn: Vec<u64> = out
            .iter()
            .map(|a| s.burst_index(a.index).expect("a game draw"))
            .collect();
        drawn.sort();
        assert_eq!(drawn, (first..first + 15).collect::<Vec<_>>());
        for a in &out {
            let q = s.burst_index(a.index).unwrap();
            let i = s.particle_init(a.index, a.birth, 0.0);
            let lane = seed.wrapping_add(367 * (q & 3) as u32);
            let draw = streams.raw(lane, block_len * (q >> 2) as i64).unwrap();
            assert_eq!(s.entries[i].random_seed, draw);
        }
    }
    let mut s = Sim::new(&tag(12.0, 0.0, 100.0, 8.0, 5.0), 1, streams);
    assert!(s.set_game_burst(Some(seed)));
    out.clear();
    s.alive(5.5, &mut out);
    let later: Vec<_> = out.iter().filter(|a| a.birth > 1.0).collect();
    assert_eq!(later.len(), 12);
    assert!(later.iter().all(|a| s.burst_index(a.index).is_none()));
}

#[test]
fn sprite_mode_frames_count_the_sprites() {
    let mut t = tag(0.0, 1.0, 100.0, 10.0, 5.0);
    t["modules"]["UVModule"] = json!({"enabled": true, "mode": 1, "tilesX": 1, "tilesY": 1, "cycles": 1.0, "frameOverTime": {"m": 0, "s": 0.6}, "spriteRects": [[0.0, 0.5, 0.5, 1.0], [0.5, 0.5, 1.0, 1.0], [0.0, 0.0, 0.5, 0.5], [0.5, 0.0, 1.0, 0.5]]});
    let mut s = Sim::new(&t, 1, Rc::new(GameStreams::default()));
    let mut out = Vec::new();
    s.alive(3.0, &mut out);
    let ctx = SystemFrame::identity([0.0, -GRAVITY, 0.0]);
    let a = out[0];
    assert_eq!(s.state(a.index, a.birth, a.age, a.life, &ctx).frame, 2);
}
