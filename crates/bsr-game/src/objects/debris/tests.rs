use bsr_format::bsor::NoteEventType;

use super::contacts::{Actor, RigidSphere, World, SPHERE_RADIUS};
use super::cuts::run_delivery;
use super::physics::{spawn, CENTROID_MESH};
use super::*;
use crate::objects::notes::{LookState, NoteState};

#[test]
fn cutout_curve_is_t_squared() {
    for t in [0.0f32, 0.25, 0.5, 0.9, 1.0] {
        assert!((crate::objects::beat_effects::eval_curve(CUTOUT_CURVE, t) - t * t).abs() < 1e-6);
    }
}

#[test]
fn centroid_of_the_whole_sphere_is_the_origin() {
    let mut z = Vec3::ZERO;
    for v in CENTROID_MESH {
        z += Vec3::from(v) / CENTROID_MESH.len() as f32;
    }
    assert!(z.length() < 1e-6);
}

fn cut_record() -> CutRecord {
    CutRecord {
        event: 7,
        note: 0,
        gameplay: GameplayType::Normal,
        color: ColorType::A,
        delivered_at: 1.0,
        song_time: 0.99,
        all_ok: true,
        cut_point: Vec3::new(0.0, 1.0, 1.0),
        cut_normal: Vec3::X,
        saber_dir: Vec3::NEG_Y,
        saber_speed: 5.0,
        saber_type: 0,
        note_pos: Vec3::new(0.0, 1.0, 1.0),
        note_rot: Quat::IDENTITY,
        note_scale: Vec3::ONE,
        move_vec: Vec3::new(0.0, 0.0, -16.0),
        time_to_next_color_note: 0.5,
        chroma_color: None,
        disable_debris: false,
    }
}

#[test]
fn fixed_random_draws_are_the_harness_ones() {
    let c = cut_record();
    let p = spawn(&c, Some(0.25));
    let inside = Vec3::splat(-0.5);
    assert_eq!(
        (p.halves[0].cutout_offset, p.halves[1].cutout_offset),
        (inside, inside)
    );
    // the halves' forces differ by 2 (cutNormal + OnUnitSphere * 0.1) * _fromCenterSpeed
    let apart = (c.cut_normal + inside.normalize() * 0.1) * 2.0 * FROM_CENTER_SPEED;
    assert!(
        (p.halves[1].velocity - p.halves[0].velocity).abs_diff_eq(apart, 1e-5),
        "{:?}",
        p.halves
    );
}

#[test]
fn halves_move_apart_along_the_normal() {
    let c = cut_record();
    let p = spawn(&c, None);
    assert!(p.halves[0].position.x < -0.05 && p.halves[1].position.x > 0.05);
    assert!(p.halves[0].velocity.x < 0.0 && p.halves[1].velocity.x > 0.0);
    let s = run_spawner(c, p, (0..300).map(|i| i as f32 / 90.0).collect());
    let mut out = Vec::new();
    s.frame(1.0, &mut out);
    assert_eq!(out.len(), 2);
    assert_eq!((out[0].half, out[1].half), (0, 1));
    assert_eq!(out[0].cutout, 0.0);
    s.frame(1.3, &mut out);
    assert!(out[0].world.w_axis.x < out[1].world.w_axis.x);
    assert!(out[0].world.w_axis.y < 1.0);
    s.frame(1.6, &mut out);
    assert!(out.is_empty());
    let mut a = Vec::new();
    let mut b = Vec::new();
    s.frame(1.2, &mut a);
    s.frame(1.4, &mut b);
    s.frame(1.2, &mut b);
    assert_eq!(a, b);
}

#[test]
fn the_first_update_is_in_the_frame_after_the_init() {
    let c = cut_record();
    let p = spawn(&c, None);
    let times: Vec<f32> = (0..300).map(|i| i as f32 / 90.0).collect();
    let (next, second) = (times[91], times[92]);
    let s = run_spawner(c, p, times);
    let mut out = Vec::new();
    s.frame(next, &mut out);
    assert_eq!(out[0].cutout, 0.0);
    s.frame(second, &mut out);
    assert_eq!(
        out[0].cutout,
        crate::objects::beat_effects::eval_curve(CUTOUT_CURVE, (next - c.delivered_at) / p.life)
    );
}

fn run_spawner(c: CutRecord, p: Pair, times: Vec<f32>) -> NoteDebrisSpawner {
    NoteDebrisSpawner {
        candidates: vec![Candidate {
            delivered_at: c.delivered_at,
            seen: c.song_time,
            event: c.event,
        }],
        resolved: vec![Resolved::Cut(c, Some(p))],
        resolved_through: 1,
        eager: true,
        times,
        replay_clock: false,
        freezes: Vec::new(),
        shift: Vec::new(),
        fixed_steps: None,
        time_scale: 1.0,
        next_color_note_times: vec![0.5],
        placed: (None, 0),
        fixed_random: None,
        boxes: players_place(""),
    }
}

/// A Rigidbody half in the scene of `environment`: (position, velocity, asleep) per step.
fn drop_in(environment: &str, from: Vec3, v0: Vec3, steps: u32) -> Vec<(Vec3, Vec3, bool)> {
    let mut world = World::new(players_place(environment));
    let mut rigid = RigidSphere::new(SPHERE_RADIUS);
    rigid.wake_up();
    let (mut p, mut q, mut v, mut w) = (from, Quat::IDENTITY, v0, Vec3::ZERO);
    (0..steps)
        .map(|_| {
            world.simulate(
                &mut [actor(0, true, &mut p, &mut q, &mut v, &mut w, &mut rigid)],
                FIXED_DT,
            );
            (p, v, rigid.asleep)
        })
        .collect()
}

fn drop_on_platform(from: Vec3, v0: Vec3, steps: u32) -> (Vec3, Vec<Vec3>) {
    let run = drop_in("", from, v0, steps);
    (run.last().unwrap().0, run.iter().map(|r| r.1).collect())
}

fn actor<'a>(
    id: u32,
    dynamic: bool,
    position: &'a mut Vec3,
    rotation: &'a mut Quat,
    velocity: &'a mut Vec3,
    angular_velocity: &'a mut Vec3,
    rigid: &'a mut RigidSphere,
) -> Actor<'a> {
    Actor {
        id,
        dynamic,
        position,
        rotation,
        velocity,
        angular_velocity,
        rigid,
    }
}

/// Two halves in one scene from `from` at `v0` (the second one kinematic unless `dynamic`).
fn two_halves(from: [Vec3; 2], v0: [Vec3; 2], dynamic: bool, steps: u32) -> [(Vec3, Vec3); 2] {
    let mut world = World::new(players_place(""));
    let mut rigid = [
        RigidSphere::new(SPHERE_RADIUS),
        RigidSphere::new(SPHERE_RADIUS),
    ];
    rigid[0].wake_up();
    if dynamic {
        rigid[1].wake_up();
    }
    let (mut p, mut v) = (from, v0);
    let (mut q, mut w) = ([Quat::IDENTITY; 2], [Vec3::ZERO; 2]);
    for _ in 0..steps {
        let [p0, p1] = &mut p;
        let [q0, q1] = &mut q;
        let [v0, v1] = &mut v;
        let [w0, w1] = &mut w;
        let [r0, r1] = &mut rigid;
        world.simulate(
            &mut [
                actor(0, true, p0, q0, v0, w0, r0),
                actor(1, dynamic, p1, q1, v1, w1, r1),
            ],
            FIXED_DT,
        );
    }
    [(p[0], v[0]), (p[1], v[1])]
}

#[test]
fn halves_meeting_head_on_bounce_apart_at_half_speed() {
    let x = 0.2;
    let [(p0, v0), (p1, v1)] = two_halves(
        [Vec3::new(-x, 1.5, 0.0), Vec3::new(x, 1.5, 0.0)],
        [Vec3::new(3.0, 0.0, 0.0), Vec3::new(-3.0, 0.0, 0.0)],
        true,
        6,
    );
    // NoteDebris against NoteDebris: bounciness 0.5, no friction
    assert!(
        (v0.x + 1.5).abs() < 1e-4 && (v1.x - 1.5).abs() < 1e-4,
        "{v0} {v1}"
    );
    assert_eq!((v0.y, v0.z), (v1.y, v1.z));
    assert!(p1.x - p0.x > 2.0 * SPHERE_RADIUS);
}

#[test]
fn a_kinematic_half_is_a_wall_without_velocity() {
    let [(_, v0), (p1, v1)] = two_halves(
        [Vec3::new(-0.2, 1.5, 0.0), Vec3::new(0.0, 1.5, 0.0)],
        [Vec3::new(3.0, 0.0, 0.0), Vec3::new(-3.0, 0.0, 0.0)],
        false,
        6,
    );
    // the falling half meets it a little off its equator
    assert!(
        (v0.x + 1.5).abs() < 0.05 && v0.y < GRAVITY.y * FIXED_DT * 6.0,
        "{v0}"
    );
    assert_eq!(
        (p1, v1),
        (Vec3::new(0.0, 1.5, 0.0), Vec3::new(-3.0, 0.0, 0.0))
    );
}

#[test]
fn a_resting_half_falls_asleep_and_stays_put() {
    let run = drop_in("", Vec3::new(0.3, 0.2, 0.2), Vec3::new(0.0, -1.0, 0.0), 120);
    let asleep = run.iter().position(|r| r.2).expect("never slept");
    // the wake counter runs down from 0.4, the energy checked below 0.2
    assert!((20..100).contains(&asleep), "{asleep}");
    assert!(run[asleep..]
        .iter()
        .all(|r| r.0 == run[asleep].0 && r.1 == Vec3::ZERO));
}

#[test]
fn environments_have_their_own_players_place() {
    let lands = |env: &str, x: f32| {
        drop_in(env, Vec3::new(x, 0.3, 0.0), Vec3::ZERO, 40)
            .last()
            .unwrap()
            .0
            .y
    };
    // the 3 m platform, glassdesert's 15 m ground box, interscope's 15 m child Collider
    assert!(lands("DefaultEnvironment", 5.0) < -1.0);
    assert!((lands("GlassDesertEnvironment", 5.0) - (-0.1 + SPHERE_RADIUS)).abs() < 2e-3);
    assert!((lands("Interscope", 5.0) - (0.01 + SPHERE_RADIUS)).abs() < 2e-3);
    assert!(lands("MultiplayerEnvironment", 0.0) < -1.0);
    assert!((lands("ColliderEnvironment", 0.0) - SPHERE_RADIUS).abs() < 2e-3);
}

#[test]
fn simultaneous_cuts_share_one_scene_and_seeking_stays_pure() {
    let mut a = cut_record();
    a.cut_point = Vec3::new(-0.6, 1.0, 1.0);
    a.note_pos = a.cut_point;
    let mut b = a;
    b.event = 8;
    b.note = 1;
    b.cut_normal = Vec3::NEG_X;
    b.cut_point = Vec3::new(0.6, 1.0, 1.0);
    b.note_pos = b.cut_point;
    let times: Vec<f32> = (0..300).map(|i| i as f32 / 90.0).collect();
    let (pa, pb) = (spawn(&a, None), spawn(&b, None));
    let mut both = run_spawner(a, pa, times.clone());
    both.candidates.push(both.candidates[0]);
    both.resolved.push(Resolved::Cut(b, Some(pb)));
    let alone = run_spawner(a, pa, times);
    let (mut x, mut y, mut z) = (Vec::new(), Vec::new(), Vec::new());
    both.frame(1.3, &mut x);
    alone.frame(1.3, &mut y);
    // the inner halves fly into each other after the hand-over
    assert_eq!(x.len(), 4);
    assert_ne!(x[1].world, y[1].world);
    both.frame(1.45, &mut z);
    both.frame(1.3, &mut z);
    assert_eq!(x, z);
}

#[test]
fn a_fast_half_bounces_off_the_platform_at_half_speed() {
    let (p, velocities) = drop_on_platform(Vec3::new(0.0, 0.3, 0.0), Vec3::new(0.0, -4.0, 0.0), 12);
    let first_up = velocities.iter().position(|v| v.y > 0.0).unwrap();
    let before = velocities[first_up - 1].y + GRAVITY.y * FIXED_DT;
    // the Ground box's restitution 0.5 beats the child Collider's 0.25
    assert!(
        (velocities[first_up].y + 0.5 * before).abs() < 1e-4,
        "{before} -> {}",
        velocities[first_up].y
    );
    assert!(p.y > 0.0);
}

#[test]
fn a_slow_half_comes_to_rest_on_the_collider() {
    let (p, velocities) = drop_on_platform(Vec3::new(0.3, 0.2, 0.2), Vec3::new(0.0, -1.0, 0.0), 60);
    assert!(velocities.iter().all(|v| v.y < 1e-3));
    // the child Collider's top at y 0.01
    assert!((p.y - (0.01 + SPHERE_RADIUS)).abs() < 2e-3, "{p}");
}

#[test]
fn a_half_beside_the_platform_falls_freely() {
    let (p, _) = drop_on_platform(Vec3::new(2.0, 0.3, 0.0), Vec3::ZERO, 10);
    let steps = 10.0;
    let free = 0.3 + GRAVITY.y * FIXED_DT * FIXED_DT * steps * (steps + 1.0) * 0.5;
    assert!((p.y - free).abs() < 1e-5, "{} {free}", p.y);
}

#[test]
fn run_clock_delivers_in_the_frame_after() {
    let times = [1.0, 1.02, 1.04, 1.06];
    assert_eq!(run_delivery(&times, &[], 1.01), (1.04, 1.02));
    assert_eq!(run_delivery(&times, &[], 1.02), (1.04, 1.02));
    assert_eq!(run_delivery(&times, &[], 0.5), (1.02, 1.0));
    assert_eq!(run_delivery(&times, &[], 1.07), (1.07, 1.07));
    assert_eq!(run_delivery(&times, &[1.02], 1.01), (1.02, 1.02));
}

#[test]
fn a_frozen_frame_delivery_holds_the_init_pose() {
    let mut c = cut_record();
    c.song_time = c.delivered_at;
    let p = spawn(&c, None);
    let s = run_spawner(c, p, vec![0.98, 0.99, 1.0, 1.02]);
    let mut out = Vec::new();
    s.frame_frozen(1.0, 4, 0.0, &mut out);
    assert_eq!(out.len(), 2);
    for (o, h) in out.iter().zip(&p.halves) {
        assert_eq!(o.cutout, 0.0);
        assert_eq!(
            o.world,
            Mat4::from_scale_rotation_translation(h.scale, h.rotation, h.position)
                * Mat4::from_translation(h.mesh_offset)
        );
    }
}

#[test]
fn a_frozen_frame_delivery_on_a_run_clock_holds_the_init_pose() {
    let mut c = cut_record();
    c.song_time = c.delivered_at;
    let p = spawn(&c, None);
    let times = vec![0.98, 0.99, 1.0, 1.02];
    let mut s = run_spawner(c, p, times.clone());
    s.shift = run_shift(&times, &[f32::NAN, 0.012, 0.016, 0.02], 1.0);
    let mut out = Vec::new();
    s.frame_frozen(1.0, 4, 0.0, &mut out);
    assert_eq!(out.len(), 2);
    for (o, h) in out.iter().zip(&p.halves) {
        assert_eq!(
            o.world,
            Mat4::from_scale_rotation_translation(h.scale, h.rotation, h.position)
                * Mat4::from_translation(h.mesh_offset)
        );
    }
}

#[test]
fn a_crossing_counts_its_whole_delta_time() {
    let c = cut_record();
    let p = spawn(&c, None);
    let times = vec![0.98, 0.99, 1.0, 1.02, 1.04, 1.045];
    let mut dts = vec![f32::NAN; times.len()];
    dts[5] = 0.02;
    let mut s = run_spawner(c, p, times.clone());
    s.shift = run_shift(&times, &dts, 1.0);
    let mut out = Vec::new();
    s.frame_frozen(1.045, 4, 0.0, &mut out);
    let elapsed = 1.04 + 0.02 - c.delivered_at;
    assert!(
        (out[0].cutout - crate::objects::beat_effects::eval_curve(CUTOUT_CURVE, elapsed / p.life))
            .abs()
            < 1e-5,
        "{}",
        out[0].cutout
    );
    assert!(run_shift(&times, &[f32::NAN; 6], 1.0).is_empty());
}

fn one_cut_level() -> (Level, bsr_format::bsor::Replay) {
    use bsr_format::bsor::{
        Frame, NoteCutInfo, NoteEvent, Pose, Quat as BQuat, Replay, Vec3 as BVec3,
    };
    let info = r#"{"_version":"2.0.0","_songName":"debris","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,
            "_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg",
            "_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard",
            "_difficultyBeatmaps":[{"_difficulty":"Hard","_difficultyRank":5,"_beatmapFilename":"Hard.dat","_noteJumpMovementSpeed":10,
            "_noteJumpStartBeatOffset":0}]}]}"#;
    let beatmap = r#"{"_version":"2.0.0","_events":[],"_notes":[{"_time":4,"_lineIndex":1,"_lineLayer":0,"_type":0,"_cutDirection":1}],"_obstacles":[]}"#;
    let entry = |name: &str, data: &str| bsr_format::zip::ZipEntry {
        name: name.into(),
        data: data.as_bytes().to_vec(),
        crc_ok: true,
    };
    let files = bsr_format::package::MapFiles::from_entries(vec![
        entry("Info.dat", info),
        entry("Hard.dat", beatmap),
    ]);
    let map = files.load("Standard", "Hard").unwrap().unwrap();
    let v = |x, y, z| BVec3 { x, y, z };
    let pose = |x, y, z| Pose {
        position: v(x, y, z),
        rotation: BQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
    };
    let mut r = Replay::default();
    r.info.game_version = "1.40.8_7379".into();
    r.frames = (1..=400)
        .map(|i| Frame {
            time: i as f32 * 0.01,
            fps: 100,
            head: pose(0.0, 1.7, 0.0),
            left: pose(-0.3, 1.0, 0.3),
            right: pose(0.3, 1.0, 0.3),
        })
        .collect();
    let cut = NoteCutInfo {
        speed_ok: true,
        direction_ok: true,
        saber_type_ok: true,
        was_cut_too_soon: false,
        saber_speed: 30.0,
        saber_dir: v(0.0, -1.0, 0.0),
        saber_type: 0,
        time_deviation: 0.005,
        cut_dir_deviation: 0.0,
        cut_point: v(-0.3, 0.8, 0.5),
        cut_normal: v(-1.0, 0.0, 0.0),
        cut_distance_to_center: 0.0,
        cut_angle: -90.0,
        before_cut_rating: 1.0,
        after_cut_rating: 1.0,
    };
    r.notes = vec![NoteEvent {
        note_id: 1001,
        event_time: 1.995,
        spawn_time: 2.0,
        event_type: NoteEventType::Good,
        cut: Some(cut),
    }];
    (Level::new(&map, &r, &crate::Options::default()), r)
}

#[test]
fn a_run_cut_read_after_the_replay_delivery_spawns() {
    let (level, replay) = one_cut_level();
    let cut_at = level.notes[0].cut_at;
    let read = |s: &NoteDebrisSpawner| {
        s.cuts()
            .map(|c| (c.delivered_at, c.song_time))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        read(&NoteDebrisSpawner::new(&level, &replay.notes, None)),
        [(cut_at, level.replay.frame_before(cut_at))]
    );
    assert!(cut_at < 2.012);
    let clock = RunClock {
        times: vec![1.97, 1.99, 2.012, 2.03, 2.05],
        freezes: Vec::new(),
        dts: Vec::new(),
        fixed_steps: None,
    };
    let on_run = NoteDebrisSpawner::new(&level, &replay.notes, Some(clock));
    assert_eq!(read(&on_run), [(2.03, 2.012)]);
    let (mut look, mut state) = (LookState::default(), NoteState::default());
    assert!(crate::objects::notes::evaluate_uncut_note(
        &level, 0, 2.012, &mut look, &mut state
    ));
    assert_eq!(on_run.cuts().next().unwrap().note_pos, state.position);
}

/// `lazy` + `prepare` give the halves of `new`, forward and seeking back, on every catalog replay.
#[test]
#[ignore]
fn lazy_equals_eager() {
    const ROOT: &str = r"D:\bsq-perf\pcref\webparity";
    let Ok(bytes) = std::fs::read(format!(r"{ROOT}\catalog.json")) else {
        return;
    };
    let catalog: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
    let (mut frames, mut failures) = (0usize, Vec::new());
    for e in &catalog {
        let s = |k: &str| e[k].as_str().unwrap().to_string();
        let Ok(zip) = std::fs::read(format!(r"{ROOT}\maps\{}.zip", s("hash"))) else {
            continue;
        };
        let files =
            bsr_format::package::MapFiles::from_entries(bsr_format::zip::read_zip(&zip).unwrap());
        let map = files
            .load(&s("characteristic"), &s("difficulty"))
            .unwrap()
            .unwrap();
        let replay = bsr_format::bsor::decode(&std::fs::read(s("replayFile")).unwrap()).unwrap();
        let level = Level::new(&map, &replay, &crate::Options::default());
        let t0 = std::time::Instant::now();
        let eager = NoteDebrisSpawner::new(&level, &replay.notes, None);
        let eager_ms = t0.elapsed().as_secs_f64() * 1e3;
        let t0 = std::time::Instant::now();
        let mut lazy = NoteDebrisSpawner::lazy(&level, &replay.notes, None);
        let lazy_ms = t0.elapsed().as_secs_f64() * 1e3;
        let end = level.replay.times.last().copied().unwrap_or(0.0);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let (mut worst_us, mut t, mut k) = (0.0f64, 0.0f32, 0usize);
        let mut times: Vec<f32> = Vec::new();
        while t < end + 1.0 {
            times.push(t);
            t += 1.0 / 60.0;
        }
        let back: Vec<f32> = times.iter().rev().step_by(7).copied().collect();
        for &t in times.iter().chain(&back) {
            let t1 = std::time::Instant::now();
            lazy.prepare(&level, &replay.notes, t);
            worst_us = worst_us.max(t1.elapsed().as_secs_f64() * 1e6);
            eager.frame(t, &mut a);
            lazy.frame(t, &mut b);
            if a != b {
                failures.push(format!(
                    "{} {}: debris at {t:.4} differ ({} vs {})",
                    e["beatleaderScoreId"],
                    e["category"],
                    a.len(),
                    b.len()
                ));
                break;
            }
            k += 1;
        }
        frames += k;
        println!("{} {:<8} {:>5} cuts: new {eager_ms:6.1} ms, lazy {lazy_ms:5.2} ms + prepare at most {:6.0} us/frame", e["beatleaderScoreId"], s("category"), eager.cuts().count(), worst_us);
    }
    println!("frames compared: {frames}");
    assert!(
        failures.is_empty(),
        "{}",
        failures[..failures.len().min(20)].join("\n")
    );
}

#[test]
#[ignore]
fn direct_track_sample_equals_the_table() {
    const ROOT: &str = r"D:\bsq-perf\pcref\webparity";
    let Ok(bytes) = std::fs::read(format!(r"{ROOT}\catalog.json")) else {
        return;
    };
    let catalog: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
    let (mut checked, mut failures) = (0, Vec::new());
    for e in catalog.iter().filter(|e| e["category"] != "vanilla") {
        let s = |k: &str| e[k].as_str().unwrap().to_string();
        let Ok(zip) = std::fs::read(format!(r"{ROOT}\maps\{}.zip", s("hash"))) else {
            continue;
        };
        let files =
            bsr_format::package::MapFiles::from_entries(bsr_format::zip::read_zip(&zip).unwrap());
        let map = files
            .load(&s("characteristic"), &s("difficulty"))
            .unwrap()
            .unwrap();
        let replay = bsr_format::bsor::decode(&std::fs::read(s("replayFile")).unwrap()).unwrap();
        let level = Level::new(&map, &replay, &crate::Options::default());
        let Some(h) = level.heck.as_deref().filter(|h| h.providers.is_empty()) else {
            continue;
        };
        let t0 = std::time::Instant::now();
        let spawner = NoteDebrisSpawner::new(&level, &replay.notes, None);
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        let mut tracks = crate::heck::TrackFrame::default();
        for c in spawner.cuts() {
            h.evaluate(
                c.song_time,
                &level.replay,
                &level.provider_inputs,
                &mut tracks,
            );
            let view = crate::heck::noodle::FrameView {
                heck: h,
                frame: &tracks,
            };
            let mut state = NoteState::default();
            let n = &level.notes[c.note as usize];
            let table = if level.mods.noodle {
                crate::objects::notes::evaluate_noodle_note(
                    &level,
                    c.note,
                    c.song_time,
                    &mut LookState::default(),
                    &view,
                    &mut state,
                );
                (state.position, state.rotation, state.chroma_color)
            } else {
                (
                    c.note_pos,
                    c.note_rot,
                    crate::objects::notes::chroma_note_color(&level, n, c.song_time, &view),
                )
            };
            let color = if level.mods.chroma { table.2 } else { None };
            if (table.0, table.1, color) != (c.note_pos, c.note_rot, c.chroma_color) {
                failures.push(format!(
                    "{} note {} at {}: {:?} vs {:?}",
                    e["beatleaderScoreId"],
                    c.note,
                    c.song_time,
                    (table.0, table.1, color),
                    (c.note_pos, c.note_rot, c.chroma_color)
                ));
            }
            checked += 1;
        }
        println!(
            "{} {}: {} cuts, NoteDebrisSpawner::new {ms:.1} ms",
            e["beatleaderScoreId"],
            e["category"],
            spawner.cuts().count()
        );
    }
    println!("cuts checked: {checked}");
    assert!(
        failures.is_empty(),
        "{}",
        failures[..failures.len().min(20)].join("\n")
    );
}
