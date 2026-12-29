use super::*;
use crate::pack::{
    AnimatorCondition, AnimatorController, AnimatorLayer, AnimatorParameter, AnimatorState,
    AnimatorTransition, Clip,
};

fn clip(len: f32, looped: bool) -> Clip {
    Clip {
        name: String::new(),
        start: 0.0,
        stop: len,
        looped,
        curves: Vec::new(),
        pptr: Vec::new(),
        sprites: Vec::new(),
        frames: Vec::new(),
    }
}

fn state(
    clip: usize,
    transitions: Vec<AnimatorTransition>,
    speed_param: Option<u32>,
) -> AnimatorState {
    AnimatorState {
        name: String::new(),
        clip: Some(clip),
        speed: 1.0,
        cycle_offset: 0.0,
        looped: false,
        transitions,
        speed_param,
    }
}

fn tr(
    dest: usize,
    duration: f32,
    exit: Option<f32>,
    conditions: Vec<AnimatorCondition>,
) -> AnimatorTransition {
    AnimatorTransition {
        dest,
        duration,
        offset: 0.0,
        exit_time: exit.unwrap_or(0.75),
        has_exit_time: exit.is_some(),
        fixed_duration: true,
        interruption: 0,
        can_self: true,
        conditions,
    }
}

#[test]
fn trigger_any_state_cross_fade() {
    let tower = crate::crc32(b"tower");
    let ctrl = AnimatorController {
        name: "city".into(),
        layers: vec![AnimatorLayer {
            default_state: 0,
            states: vec![
                state(0, vec![], None),
                state(0, vec![], None),
                state(1, vec![], None),
            ],
            weight: 1.0,
            any_state: vec![tr(
                2,
                0.25,
                None,
                vec![AnimatorCondition {
                    mode: 1,
                    param: tower,
                    threshold: 0.0,
                }],
            )],
        }],
        params: vec![AnimatorParameter {
            hash: tower,
            name: "tower".into(),
            kind: 9,
            default: 0.0,
        }],
    };
    let clips = vec![clip(12.05, true), clip(1.5, false)];
    let inputs = vec![ParamInput {
        hash: tower,
        writes: vec![],
        triggers: vec![(28.8, true)],
    }];
    let plan = Plan::new(&ctrl, &clips, &inputs, 32.0);
    let mut m = Vec::new();
    plan.motions(10.0, &mut m);
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].state, 0);
    assert!((m[0].normalized - 10.0 / 12.05).abs() < 1e-6);
    plan.motions(28.8 + 0.125, &mut m);
    assert_eq!(m.len(), 2);
    assert_eq!((m[0].state, m[1].state), (0, 2));
    assert!((m[1].weight - 0.5).abs() < 1e-4, "{m:?}");
    assert!((m[1].normalized - 0.125 / 1.5).abs() < 1e-5);
    plan.motions(30.0, &mut m);
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].state, 2);
    assert!((m[0].normalized - 1.2 / 1.5).abs() < 1e-4);
    plan.motions(31.9, &mut m);
    assert!((m[0].normalized - 3.1 / 1.5).abs() < 1e-4);
}

#[test]
fn sample_property_mixes_the_fade() {
    let go = crate::crc32(b"go");
    let ctrl = AnimatorController {
        name: "speed".into(),
        layers: vec![AnimatorLayer {
            default_state: 0,
            states: vec![state(0, vec![], None), state(1, vec![], None)],
            weight: 1.0,
            any_state: vec![tr(
                1,
                0.5,
                None,
                vec![AnimatorCondition {
                    mode: 1,
                    param: go,
                    threshold: 0.0,
                }],
            )],
        }],
        params: vec![AnimatorParameter {
            hash: go,
            name: "go".into(),
            kind: 9,
            default: 0.0,
        }],
    };
    let clips = vec![clip(4.0, true), clip(4.0, true)];
    let plan = Plan::new(
        &ctrl,
        &clips,
        &[ParamInput {
            hash: go,
            writes: vec![],
            triggers: vec![(1.0, true)],
        }],
        3.0,
    );
    let keys: std::collections::HashMap<usize, Vec<f32>> =
        [(0usize, vec![0.0, 0.0, 0.0, 0.0, 20.0])]
            .into_iter()
            .collect();
    let v = plan.sample_property(&ctrl, &clips, &keys, 1.0, 4.0, 12);
    assert_eq!(v.len(), 13);
    assert!(
        (v[2] - 20.0).abs() < 1e-6 && (v[4] - 20.0).abs() < 1e-6,
        "{v:?}"
    );
    assert!((v[5] - 10.5).abs() < 1e-4, "{v:?}");
    assert!((v[8] - 1.0).abs() < 1e-6, "{v:?}");
}

#[test]
fn speed_parameter_integrates() {
    let ss = crate::crc32(b"ssforce");
    let ctrl = AnimatorController {
        name: "sc".into(),
        layers: vec![AnimatorLayer {
            default_state: 0,
            states: vec![state(0, vec![], Some(ss))],
            weight: 1.0,
            any_state: vec![],
        }],
        params: vec![AnimatorParameter {
            hash: ss,
            name: "ssforce".into(),
            kind: 1,
            default: 0.0,
        }],
    };
    let mut writes = Vec::new();
    sample_write(&mut writes, 10.0, 2.0, 0.01, &|k| 1.8 * k);
    let plan = Plan::new(
        &ctrl,
        &[clip(1.0, true)],
        &[ParamInput {
            hash: ss,
            writes,
            triggers: vec![],
        }],
        100.0,
    );
    let mut m = Vec::new();
    plan.motions(9.0, &mut m);
    assert_eq!(m[0].normalized, 0.0);
    plan.motions(14.0, &mut m);
    assert!(
        (m[0].normalized - (1.8 + 3.6)).abs() < 0.02,
        "{}",
        m[0].normalized
    );
}

#[test]
fn exit_time_loops() {
    let ctrl = AnimatorController {
        name: "tut".into(),
        layers: vec![AnimatorLayer {
            default_state: 0,
            states: vec![state(0, vec![tr(0, 0.25, Some(0.75), vec![])], None)],
            weight: 1.0,
            any_state: vec![],
        }],
        params: vec![],
    };
    let plan = Plan::new(&ctrl, &[clip(2.0, true)], &[], 20.0);
    let mut m = Vec::new();
    plan.motions(1.4, &mut m);
    assert_eq!(m.len(), 1);
    plan.motions(1.6, &mut m);
    assert_eq!(m.len(), 2);
    assert!(
        (m[0].normalized - 0.8).abs() < 1e-5 && (m[1].normalized - 0.05).abs() < 1e-5,
        "{m:?}"
    );
    assert!((m[1].weight - 0.4).abs() < 1e-4);
    plan.motions(3.1, &mut m);
    assert_eq!(m.len(), 2, "{m:?}");
    assert!((m[1].normalized - 0.05).abs() < 1e-4, "{m:?}");
    assert_eq!(plan.segments(), 2 * 13 + 1);
}

#[test]
fn failed_exit_checks_wait_for_the_next_loop() {
    let flag = crate::crc32(b"flag");
    let plan_of = |exit: f32, writes: Vec<(f32, f32)>| {
        let transition = tr(
            0,
            0.25,
            Some(exit),
            vec![AnimatorCondition {
                mode: 1,
                param: flag,
                threshold: 0.0,
            }],
        );
        let ctrl = AnimatorController {
            name: "loop".into(),
            layers: vec![AnimatorLayer {
                default_state: 0,
                states: vec![state(0, vec![transition], None)],
                weight: 1.0,
                any_state: vec![],
            }],
            params: vec![AnimatorParameter {
                hash: flag,
                name: "flag".into(),
                kind: 4,
                default: 0.0,
            }],
        };
        let inputs = vec![ParamInput {
            hash: flag,
            writes,
            triggers: vec![],
        }];
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(Plan::new(&ctrl, &[clip(2.0, true)], &inputs, 20.0)));
        rx.recv_timeout(std::time::Duration::from_secs(10))
            .unwrap_or_else(|_| panic!("Plan::new does not finish (exit time {exit})"))
    };
    let mut m = Vec::new();
    for exit in [0.1, 0.3, 0.5, 0.7] {
        let plan = plan_of(exit, vec![]);
        assert_eq!(plan.segments(), 1, "exit time {exit}");
        plan.motions(19.0, &mut m);
        assert!(
            m.len() == 1 && (m[0].normalized - 9.5).abs() < 1e-5,
            "{m:?}"
        );
    }
    let plan = plan_of(0.3, vec![(5.0, 1.0)]);
    plan.motions(6.59, &mut m);
    assert_eq!(m.len(), 1, "{m:?}");
    plan.motions(6.7, &mut m);
    assert!(
        m.len() == 2 && (m[1].normalized - 0.05).abs() < 1e-4,
        "{m:?}"
    );
}

#[test]
fn zero_length_clip_waits_for_its_trigger() {
    let go = crate::crc32(b"go");
    let transition = tr(
        0,
        0.0,
        Some(0.3),
        vec![AnimatorCondition {
            mode: 1,
            param: go,
            threshold: 0.0,
        }],
    );
    let ctrl = AnimatorController {
        name: "pose".into(),
        layers: vec![AnimatorLayer {
            default_state: 0,
            states: vec![state(0, vec![transition], None)],
            weight: 1.0,
            any_state: vec![],
        }],
        params: vec![AnimatorParameter {
            hash: go,
            name: "go".into(),
            kind: 9,
            default: 0.0,
        }],
    };
    let inputs = vec![ParamInput {
        hash: go,
        writes: vec![],
        triggers: vec![(90.0, true)],
    }];
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(Plan::new(&ctrl, &[clip(0.0, true)], &inputs, 100.0)));
    let plan = rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("Plan::new does not finish");
    assert_eq!(plan.segments(), 2);
    assert!(
        (plan.layers[0][1].t0 - 90.0).abs() < 1e-5,
        "{:?}",
        plan.layers[0][1]
    );
}

#[test]
fn zero_length_clip_instant_loop_ends() {
    let ctrl = AnimatorController {
        name: "flicker".into(),
        layers: vec![AnimatorLayer {
            default_state: 0,
            states: vec![state(0, vec![tr(0, 0.0, Some(0.9), vec![])], None)],
            weight: 1.0,
            any_state: vec![],
        }],
        params: vec![],
    };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(Plan::new(&ctrl, &[clip(0.0, true)], &[], 30.0)));
    rx.recv_timeout(std::time::Duration::from_secs(10))
        .expect("Plan::new does not finish");
}

#[test]
fn instant_self_transition() {
    let ctrl = AnimatorController {
        name: "podium".into(),
        layers: vec![AnimatorLayer {
            default_state: 0,
            states: vec![state(0, vec![tr(0, 0.0, Some(0.9916667), vec![])], None)],
            weight: 1.0,
            any_state: vec![],
        }],
        params: vec![],
    };
    let plan = Plan::new(&ctrl, &[clip(37.5, false)], &[], 100.0);
    let mut m = Vec::new();
    let period = 0.9916667 * 37.5;
    plan.motions(period + 1.0, &mut m);
    assert_eq!(m.len(), 1);
    assert!((m[0].normalized - 1.0 / 37.5).abs() < 1e-4, "{m:?}");
    plan.motions(2.0 * period + 2.0, &mut m);
    assert!((m[0].normalized - 2.0 / 37.5).abs() < 1e-3, "{m:?}");
}

#[test]
fn frames_add_the_normalized_time_in_f32() {
    let ctrl = AnimatorController {
        name: "kill".into(),
        layers: vec![AnimatorLayer {
            default_state: 0,
            states: vec![state(0, vec![], None)],
            weight: 1.0,
            any_state: vec![],
        }],
        params: vec![],
    };
    let len = 159.166672f32;
    let lead = 0.0215124f64;
    let mut times = vec![0.0f32];
    let mut song = 0.0f32;
    for i in 0..9000 {
        song += 1.0 / 60.0 + [0.0, 3e-6, -2e-6, 1e-6][i % 4];
        times.push(song);
    }
    let frames: Vec<f64> = times.iter().map(|&s| s as f64 + lead).collect();
    let mut plan = Plan::new(&ctrl, &[clip(len, true)], &[], 200.0);
    plan.set_frames(Passes::new(times.into(), 0, lead));
    let mut n = (frames[0] / len as f64) as f32;
    let mut at = frames[0];
    let mut m = Vec::new();
    for (j, &e) in frames.iter().enumerate().skip(1) {
        n += ((e - at) / len as f64) as f32;
        at = e;
        if j == 5000 || j == frames.len() - 1 {
            plan.motions(e as f32, &mut m);
            let want = n as f64 + ((e as f32) as f64 - e) / len as f64;
            assert!((m[0].normalized - want).abs() < 1e-9, "{j}: {m:?} {n}");
            assert!(
                (m[0].normalized - e / len as f64).abs() > 1e-6,
                "{j}: no drift"
            );
        }
    }
    let t = at as f32 + 0.008;
    plan.motions(t, &mut m);
    let between = n as f64 + (t as f64 - at) / len as f64;
    assert!((m[0].normalized - between).abs() < 1e-9, "{m:?}");
}
