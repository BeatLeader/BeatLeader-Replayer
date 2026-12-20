use bsr_editor::doc::{Difficulty, History};
use bsr_editor::model::{Filter, Group, Kind, RotationBox, RotationEvent};
use bsr_editor::save;
use bsr_editor::track::{self, KeyContent, KeyRef, KeyWrite, Prop, Transition, ALL};
use bsr_format::{Beatmap, MapVersion};
use bsr_game::lights::v3::track::GroupTrack;

const G: i32 = 23;
const N: i32 = 8;

fn doc() -> (Difficulty, History) {
    let mut d = Difficulty::new(MapVersion::V3);
    let id = d.next_id();
    d.bpms.push(id, bsr_editor::model::Bpm { b: 0.0, m: 120.0 });
    (d, History::default())
}

fn write(d: &mut Difficulty, h: &mut History, w: KeyWrite) {
    let mut e = h.begin(d, "key");
    track::write_key(&mut e, G, N, &w).unwrap();
    h.commit();
}

fn key(prop: Prop, beat: f64, patch: KeyContent) -> KeyWrite {
    KeyWrite {
        prop,
        beat,
        elements: None,
        patch,
        fill: KeyContent {
            transition: Some(Transition::Ease),
            ease: Some(0),
            ..KeyContent::default()
        },
        per_element: Vec::new(),
    }
}

fn angle(v: f64) -> KeyContent {
    KeyContent {
        value: Some(v),
        ..KeyContent::default()
    }
}

fn color(c: i32, s: f64) -> KeyContent {
    KeyContent {
        color: Some(c),
        brightness: Some(s),
        ..KeyContent::default()
    }
}

fn scheme() -> bsr_game::lights::scheme::ColorScheme {
    track::scheme(&[
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.5, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0,
    ])
}

fn rot_y(d: &Difficulty, beat: f64) -> Vec<f32> {
    let t = track::group_track(d, 120.0, G, N);
    track::values(&t, beat, &scheme())
        .elements
        .iter()
        .map(|e| e.rotation[1])
        .collect()
}

/// The saved v3 file read back by the game's parser, sampled by the game's runtime.
fn saved_track(d: &mut Difficulty) -> GroupTrack {
    let text = save::difficulty_v3(d);
    let map = Beatmap::parse(text.as_bytes(), None, None).unwrap();
    GroupTrack::new(&map, 120.0, G, N)
}

/// Never filter type 0, empty boxes or empty groups.
fn assert_valid(d: &mut Difficulty) {
    let text = save::difficulty_v3(d);
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    for list in [
        "lightColorEventBoxGroups",
        "lightRotationEventBoxGroups",
        "lightTranslationEventBoxGroups",
        "vfxEventBoxGroups",
    ] {
        for g in v[list].as_array().unwrap() {
            let boxes = g["e"].as_array().unwrap();
            assert!(!boxes.is_empty(), "{list}: an empty group");
            for b in boxes {
                assert!(b["f"]["f"].as_i64().unwrap() != 0, "{list}: filter type 0");
                let events = if list == "lightColorEventBoxGroups" {
                    &b["e"]
                } else {
                    &b["l"]
                };
                assert!(
                    !events.as_array().unwrap().is_empty(),
                    "{list}: an empty box"
                );
            }
        }
    }
}

#[test]
fn rotate_and_color_two_keys() {
    let (mut d, mut h) = doc();
    // at beat 4: rotate Y to 45 and turn red; at beat 5: 90 and blue
    write(&mut d, &mut h, key(Prop::RotationY, 4.0, angle(45.0)));
    write(&mut d, &mut h, key(Prop::Color, 4.0, color(0, 1.0)));
    write(&mut d, &mut h, key(Prop::RotationY, 5.0, angle(90.0)));
    write(&mut d, &mut h, key(Prop::Color, 5.0, color(1, 1.0)));
    let keys = track::keys(&d, G, N);
    assert_eq!(keys.len(), 4);
    assert!(keys.iter().all(|k| k.elements.len() == N as usize));
    assert_eq!(d.light_rotations.len(), 2);
    assert_eq!(d.light_colors.len(), 2);

    let t = track::group_track(&d, 120.0, G, N);
    let v = track::values(&t, 4.5, &scheme());
    assert!(v.keyed.contains(&Prop::RotationY) && v.keyed.contains(&Prop::Color));
    for e in &v.elements {
        assert!((e.rotation[1] - 67.5).abs() < 1e-3, "{}", e.rotation[1]);
        assert_eq!((e.slot, e.to_slot), (0, 1));
        assert!((e.mix - 0.5).abs() < 1e-3);
    }
    let v = track::values(&t, 3.0, &scheme());
    assert!(!v.elements[0].on);

    // the same values from the saved file through the game's parser
    let saved = saved_track(&mut d);
    for beat in [4.0, 4.25, 4.5, 5.0, 6.0] {
        let time = saved.time(beat as f32);
        for e in 0..N {
            assert_eq!(
                saved.rotation(1, e, time, &mut 0),
                t.rotation(1, e, time, &mut 0)
            );
            assert_eq!(
                saved.color(e, time, &scheme(), &mut 0),
                t.color(e, time, &scheme(), &mut 0)
            );
        }
    }
    assert_valid(&mut d);

    // updating a key changes its event; no new group
    write(&mut d, &mut h, key(Prop::RotationY, 5.0, angle(120.0)));
    assert_eq!(d.light_rotations.len(), 2);
    assert!(rot_y(&d, 5.0).iter().all(|&r| (r - 120.0).abs() < 1e-3));
    // undo is one step per write
    h.undo(&mut d);
    assert!(rot_y(&d, 5.0).iter().all(|&r| (r - 90.0).abs() < 1e-3));
}

#[test]
fn one_light_gets_its_own_box() {
    let (mut d, mut h) = doc();
    write(&mut d, &mut h, key(Prop::RotationY, 4.0, angle(45.0)));
    let one = Filter {
        f: 2,
        p: 3,
        t: 0,
        ..ALL
    };
    write(
        &mut d,
        &mut h,
        KeyWrite {
            elements: Some(one),
            ..key(Prop::RotationY, 4.0, angle(10.0))
        },
    );
    assert_eq!(d.light_rotations.len(), 1);
    let r = rot_y(&d, 4.0);
    assert!((r[3] - 10.0).abs() < 1e-3);
    assert!(r
        .iter()
        .enumerate()
        .all(|(i, &x)| i == 3 || (x - 45.0).abs() < 1e-3));
    // the one-light box comes first: the first box that takes a light wins it
    let keys: Vec<_> = track::keys(&d, G, N)
        .into_iter()
        .filter(|k| k.beat == 4.0)
        .collect();
    assert_eq!(keys.len(), 2);
    assert_eq!(
        keys.iter()
            .find(|k| k.elements == [3])
            .unwrap()
            .at
            .box_index,
        0
    );
    assert!(keys.iter().all(|k| !k.live.is_empty()));

    // all lights again: both keys change, nothing is added
    write(&mut d, &mut h, key(Prop::RotationY, 4.0, angle(30.0)));
    assert!(rot_y(&d, 4.0).iter().all(|&x| (x - 30.0).abs() < 1e-3));
    assert_eq!(track::keys(&d, G, N).len(), 2);
    assert_valid(&mut d);
}

#[test]
fn per_light_values_share_boxes() {
    let (mut d, mut h) = doc();
    let fan = (0..N)
        .map(|e| (e, angle(if e % 2 == 0 { 15.0 } else { -15.0 })))
        .collect();
    write(
        &mut d,
        &mut h,
        KeyWrite {
            per_element: fan,
            ..key(Prop::RotationZ, 2.0, KeyContent::default())
        },
    );
    let keys = track::keys(&d, G, N);
    // odd and even lights: one step filter each
    assert_eq!(keys.len(), 2);
    assert!(keys.iter().all(|k| k.filter.f == 2 && k.filter.t == 2));
    assert_valid(&mut d);
}

#[test]
fn a_key_inside_a_clip_joins_it() {
    let (mut d, mut h) = doc();
    let id = d.next_id();
    d.light_rotations.push(
        id,
        Group {
            b: 8.0,
            g: G,
            custom_data: None,
            e: vec![RotationBox {
                f: ALL,
                w: 0.0,
                d: 1,
                s: 0.0,
                t: 1,
                b: 0,
                i: 0,
                a: 0,
                r: 0,
                l: vec![
                    RotationEvent {
                        b: 0.0,
                        p: 0,
                        e: -1,
                        l: 0,
                        r: 0.0,
                        o: 0,
                    },
                    RotationEvent {
                        b: 4.0,
                        p: 0,
                        e: 0,
                        l: 0,
                        r: 90.0,
                        o: 0,
                    },
                ],
            }],
        },
    );
    write(&mut d, &mut h, key(Prop::RotationX, 10.0, angle(180.0)));
    assert_eq!(d.light_rotations.len(), 1);
    let g = d.light_rotations.get(id).unwrap();
    assert_eq!(
        g.e[0].l.iter().map(|e| (e.b, e.r)).collect::<Vec<_>>(),
        vec![(0.0, 0.0), (2.0, 180.0), (4.0, 90.0)]
    );
    // after the clip's last key: a group of its own
    write(&mut d, &mut h, key(Prop::RotationX, 13.0, angle(45.0)));
    assert_eq!(d.light_rotations.len(), 2);
}

#[test]
fn move_delete_and_copy() {
    let (mut d, mut h) = doc();
    write(&mut d, &mut h, key(Prop::RotationY, 4.0, angle(45.0)));
    write(&mut d, &mut h, key(Prop::RotationX, 4.0, angle(20.0)));
    write(&mut d, &mut h, key(Prop::RotationY, 6.0, angle(90.0)));
    assert_eq!(d.light_rotations.len(), 2);
    // the Y key at 4 leaves its group (X stays) for beat 5
    let y4: Vec<KeyRef> = track::keys(&d, G, N)
        .iter()
        .filter(|k| k.beat == 4.0 && k.prop == Prop::RotationY)
        .map(|k| k.at)
        .collect();
    let mut e = h.begin(&mut d, "move");
    let moved = track::move_keys(&mut e, &y4, 1.0).unwrap();
    h.commit();
    assert_eq!(moved.len(), 1);
    let keys = track::keys(&d, G, N);
    let k = keys.iter().find(|k| k.at == moved[0]).unwrap();
    assert_eq!((k.beat, k.prop), (5.0, Prop::RotationY));
    assert_eq!(d.light_rotations.len(), 3);
    // a whole group moves as it is
    let x4: Vec<KeyRef> = keys
        .iter()
        .filter(|k| k.beat == 4.0)
        .map(|k| k.at)
        .collect();
    let mut e = h.begin(&mut d, "move");
    let moved = track::move_keys(&mut e, &x4, -10.0).unwrap();
    h.commit();
    assert_eq!(
        track::keys(&d, G, N)
            .iter()
            .find(|k| k.at == moved[0])
            .unwrap()
            .beat,
        0.0
    );

    let all: Vec<KeyRef> = track::keys(&d, G, N).iter().map(|k| k.at).collect();
    let copied: serde_json::Value = serde_json::from_str(&track::copy_keys(&d, &all)).unwrap();
    assert_eq!(copied[0]["kind"], "lightRotation");
    assert_eq!(copied[0]["items"].as_array().unwrap().len(), 3);

    let mut e = h.begin(&mut d, "delete");
    assert_eq!(track::delete_keys(&mut e, &all).unwrap(), 3);
    h.commit();
    assert_eq!(d.light_rotations.len(), 0);
    h.undo(&mut d);
    assert_eq!(track::keys(&d, G, N).len(), 3);
    assert_valid(&mut d);

    let mut e = h.begin(&mut d, "remove");
    assert_eq!(
        track::remove_keys(&mut e, G, N, None, 5.0, None).unwrap(),
        1
    );
    h.commit();
    assert_eq!(track::keys(&d, G, N).len(), 2);
    assert_eq!(d.store(Kind::LightRotation).count(), 2);
}

#[test]
fn lights_picked_in_3d() {
    let (mut d, mut h) = doc();
    let picked = [1, 4, 6];
    let at = |v: f64| KeyWrite {
        per_element: picked.iter().map(|&e| (e, angle(v))).collect(),
        ..key(Prop::RotationY, 2.0, KeyContent::default())
    };
    write(&mut d, &mut h, at(30.0));
    // the same lights again at that beat patch their key
    write(&mut d, &mut h, at(45.0));
    let y = rot_y(&d, 2.0);
    for e in 0..N {
        let want = if picked.contains(&e) { 45.0 } else { 0.0 };
        assert_eq!(y[e as usize], want, "light {e}");
    }
    let saved = saved_track(&mut d);
    let time = saved.time(2.5);
    for e in 0..N {
        assert_eq!(saved.rotation(1, e, time, &mut 0), y[e as usize]);
    }
    // a box per light: the ones taking only lights 1 and 4 go
    let mut e = h.begin(&mut d, "remove");
    assert_eq!(
        track::remove_keys_on(&mut e, G, N, None, 2.0, Some(&[1, 4])).unwrap(),
        2
    );
    h.commit();
    assert_eq!(rot_y(&d, 2.0)[1..7], [0.0, 0.0, 0.0, 0.0, 0.0, 45.0]);
    let mut e = h.begin(&mut d, "remove");
    assert_eq!(
        track::remove_keys_on(&mut e, G, N, None, 2.0, Some(&picked)).unwrap(),
        1
    );
    h.commit();
    assert!(track::keys(&d, G, N).is_empty());
    assert_valid(&mut d);
}

#[test]
fn filters_for_sets() {
    let f = track::filters_for(&[4, 5, 6, 7], 8, None);
    assert_eq!(track::filter_elements(&f[0], 8), [4, 5, 6, 7]);
    assert_eq!(f.len(), 1);
    let f = track::filters_for(&[1, 3, 5, 7], 8, None);
    assert_eq!((f.len(), f[0].f, f[0].p, f[0].t), (1, 2, 1, 2));
    let f = track::filters_for(&[0, 1, 5], 8, None);
    assert_eq!(f.len(), 3);
}

fn rot_event(b: f64, r: f64) -> RotationEvent {
    RotationEvent {
        b,
        p: 0,
        e: 0,
        l: 0,
        r,
        o: 0,
    }
}

fn rot_box(f: Filter, l: Vec<RotationEvent>) -> RotationBox {
    RotationBox {
        f,
        w: 0.0,
        d: 1,
        s: 0.0,
        t: 1,
        b: 0,
        i: 0,
        a: 1,
        r: 0,
        l,
    }
}

#[test]
fn a_key_where_two_groups_start() {
    let (mut d, mut h) = doc();
    let half = |t| Filter {
        f: 1,
        p: 2,
        t,
        ..ALL
    };
    let first = d.next_id();
    d.light_rotations.push(
        first,
        Group {
            b: 4.0,
            g: G,
            custom_data: None,
            e: vec![rot_box(ALL, vec![rot_event(0.0, 45.0)])],
        },
    );
    // a later group at the same beat takes the second half: its first event comes a beat later
    let second = d.next_id();
    d.light_rotations.push(
        second,
        Group {
            b: 4.0,
            g: G,
            custom_data: None,
            e: vec![rot_box(half(1), vec![rot_event(1.0, 90.0)])],
        },
    );
    write(&mut d, &mut h, key(Prop::RotationY, 4.0, angle(10.0)));
    assert!(rot_y(&d, 4.0).iter().all(|&r| (r - 10.0).abs() < 1e-3));
    let at5 = rot_y(&d, 5.0);
    assert!(at5[..4].iter().all(|&r| (r - 10.0).abs() < 1e-3), "{at5:?}");
    assert!(at5[4..].iter().all(|&r| (r - 90.0).abs() < 1e-3), "{at5:?}");
    // the second half's key joined its clip
    assert_eq!(
        d.light_rotations.get(second).unwrap().e[0]
            .l
            .iter()
            .map(|e| (e.b, e.r))
            .collect::<Vec<_>>(),
        vec![(0.0, 10.0), (1.0, 90.0)]
    );
    assert_eq!(d.light_rotations.len(), 2);
    assert_valid(&mut d);
}

#[test]
fn a_filter_reaching_outside_the_group() {
    let (mut d, mut h) = doc();
    let outside = Filter {
        f: 2,
        p: -2,
        t: 1,
        ..ALL
    };
    assert_eq!(track::filter_elements(&outside, N)[0], -2);
    let id = d.next_id();
    d.light_rotations.push(
        id,
        Group {
            b: 2.0,
            g: G,
            custom_data: None,
            e: vec![rot_box(outside, vec![rot_event(0.0, 30.0)])],
        },
    );
    let keys = track::keys(&d, G, N);
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].live, (0..N).collect::<Vec<_>>());
    write(&mut d, &mut h, key(Prop::RotationY, 2.0, angle(60.0)));
    assert!(rot_y(&d, 2.0).iter().all(|&r| (r - 60.0).abs() < 1e-3));
    assert_eq!(d.light_rotations.len(), 1);
}

#[test]
fn keys_at_beat_zero_dragged_earlier_stay() {
    let (mut d, mut h) = doc();
    let one = Filter {
        f: 2,
        p: 3,
        t: 0,
        ..ALL
    };
    let id = d.next_id();
    d.light_rotations.push(
        id,
        Group {
            b: 0.0,
            g: G,
            custom_data: None,
            e: vec![
                rot_box(ALL, vec![rot_event(0.0, 45.0)]),
                rot_box(one, vec![rot_event(0.0, 10.0)]),
            ],
        },
    );
    let before = rot_y(&d, 0.5);
    // the second box alone: a move would take it out of its group
    let second: Vec<KeyRef> = track::keys(&d, G, N)
        .iter()
        .filter(|k| k.at.box_index == 1)
        .map(|k| k.at)
        .collect();
    let revision = h.revision;
    let mut e = h.begin(&mut d, "move");
    let moved = track::move_keys(&mut e, &second, -1.0).unwrap();
    h.commit();
    assert_eq!(moved, second);
    assert_eq!(h.revision, revision);
    assert_eq!(rot_y(&d, 0.5), before);
    assert_eq!(d.light_rotations.get(id).unwrap().e[1].f, one);
}
