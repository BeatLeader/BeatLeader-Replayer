use super::frames::{calls_ready, index_views};
use super::*;
use crate::objects::shockwave::Timeline;

#[test]
fn deliveries_follow_the_replayer() {
    // a pcref clock kept around two captures (10.0 and 20.0), 0.1 s frames
    let mut times: Vec<f32> = (0..=10).map(|k| 9.0 + k as f32 * 0.1).collect();
    times.extend((0..=10).map(|k| 19.0 + k as f32 * 0.1));
    let freezes = [times[10], times[21]];
    let run = Timeline {
        times: &times,
        dts: None,
        freezes: &freezes,
        run_clock: true,
    };
    assert_eq!(delivery(&run, 9.25), (times[4], false));
    assert_eq!(delivery(&run, 9.95), (times[10], true));
    assert_eq!(delivery(&run, 3.0), (3.0, false));
    assert_eq!(delivery(&run, 8.95), (8.95, false));
    assert_eq!(delivery(&run, 15.0), (15.0, false));
    assert_eq!(delivery(&run, 9.0), (times[1], false));
    let replay = Timeline {
        times: &times,
        dts: None,
        freezes: &[],
        run_clock: false,
    };
    assert_eq!(delivery(&replay, 15.0), (times[12], false));
}

#[test]
fn setup_groups_read_a_setup_document() {
    let doc: serde_json::Value = serde_json::from_str(
        r#"{"version": 1, "equipped": {
            "leftSabers": [{"presetId": 5, "fileId": 9, "colorSettings": {"type": 1, "hue": 3, "value": 2}, "tweaks": {"thicknessMultiplier": 2, "blurMultiplier": 11}},
                           {"presetId": 6, "fileId": 0}, {"file": "a.json", "visibility": {"mode": 1, "layerOverride": null, "inFPFC": false}}],
            "bombs": [{"presetId": 7, "fileId": 8, "ignoreSmoothing": true}],
            "unknown": [{"fileId": 1}]}}"#,
    )
    .unwrap();
    let groups = setup_groups(&doc);
    assert_eq!(groups.len(), 3);
    let g = &groups[0];
    assert_eq!(
        (g.slot, g.preset_id, g.file_id),
        (
            ext::Slot {
                category: ext::category::SABERS,
                hand: 0,
                index: 0
            },
            5,
            9
        )
    );
    assert_eq!(
        g.settings.color,
        ext::ColorSettings {
            ty: 1,
            hue: 1.0,
            value: 2.0,
            ..ext::ColorSettings::IDENTITY
        }
    );
    assert_eq!(
        g.settings.tweaks,
        ext::Tweaks {
            thickness: 2.0,
            blur: 10.0,
            ..ext::Tweaks::IDENTITY
        }
    );
    assert_eq!(g.settings.visibility, ext::Visibility::EVERYTHING);
    assert_eq!(
        (groups[1].slot.index, groups[1].file.as_deref()),
        (1, Some("a.json"))
    );
    assert_eq!(
        groups[1].settings.visibility,
        ext::Visibility {
            mode: 1,
            in_fpfc: false,
            ..ext::Visibility::EVERYTHING
        }
    );
    assert_eq!(
        (groups[2].slot, groups[2].settings.ignore_smoothing),
        (
            ext::Slot {
                category: ext::category::BOMBS,
                hand: 0,
                index: 0
            },
            true
        )
    );
}

#[test]
fn preferences_read_reesabers_json() {
    // the pcref-ree harness's UserData/ReeSabers.json keys, two of them changed
    let doc: serde_json::Value = serde_json::from_str(
        r#"{"VanillaCutSparksMode": 2, "VanillaArcSparksMode": 0, "VanillaBombExplosionMode": 3,
            "VanillaBombExplosionVisibility": {"mode": 0, "hmd": true, "desktop": false, "reflections": true,
                "layerOverride": 12, "inGame": true, "inMenu": true, "inVR": true, "inFPFC": true},
            "VanillaSaberClashMode": 9, "VanillaWallSparksMode": 1,
            "VanillaBurnMarksMode": 3, "VanillaBurnMarksVisibility": {"mode": 1, "layerOverride": 7}}"#,
    )
    .unwrap();
    let p = preferences(&doc);
    let s = |bit| p.effects[ext::vanilla_effect::index(bit)];
    use ext::vanilla_effect::*;
    use ext::vanilla_mode::*;
    assert_eq!(s(CUT_SPARKS).mode, HIDE);
    assert_eq!(
        s(BOMB_EXPLOSION),
        ext::VanillaSetting {
            mode: CUSTOM,
            visibility: ext::Visibility {
                desktop: false,
                layer_override: Some(ext::layer::SABER),
                ..ext::Visibility::EVERYTHING
            }
        }
    );
    // an unknown mode resolves as Auto
    assert_eq!(s(SABER_CLASH).mode, AUTO);
    assert_eq!(s(WALL_SPARKS).mode, SHOW);
    assert_eq!(s(FLOOR_SPARKS), ext::VanillaSetting::default());
    assert_eq!(
        s(BURN_MARKS).visibility,
        ext::Visibility {
            mode: 1,
            layer_override: Some(ext::layer::HMD_ONLY),
            ..ext::Visibility::EVERYTHING
        }
    );
    assert_eq!(
        preferences(&serde_json::Value::Null),
        ext::Preferences::default()
    );
}

#[test]
fn calls_ready_stop_before_the_oldest_unready_call() {
    assert_eq!(calls_ready(10, std::iter::empty()), 10);
    assert_eq!(calls_ready(10, [9, 7].into_iter()), 6);
    assert_eq!(calls_ready(1, [1].into_iter()), 0);
}

#[test]
fn a_frames_views_take_their_positions_up_to_the_cap() {
    let view = ext::View {
        kind: ext::ViewKind::Camera,
        index: 0,
        view: [[0.0; 4]; 4],
        view_proj: [[0.0; 4]; 4],
        position: [0.0; 3],
        size: [1, 1],
        layers: 0,
        eye: ext::Eye::Desktop,
    };
    let mut views = vec![view; 40];
    index_views(&mut views);
    assert_eq!(views.len(), ext::MAX_VIEWS);
    let bits: Vec<u32> = views.iter().map(ext::View::bit).collect();
    assert_eq!((bits[9], bits[31]), (1 << 9, 1 << 31));
    assert_eq!(bits.iter().fold(0, |m, b| m | b), ext::ALL_VIEWS);
}

#[test]
fn transparent_draws_split_by_sorting_order() {
    let draw = |pipeline, queue, sorting_order| ext::Draw {
        sorting_order,
        ..ext::Draw::new(1, queue, pipeline, Vec::new(), 3)
    };
    let mut draws = vec![
        draw(0, 3002, 0),
        draw(1, 2000, 0),
        draw(2, 3000, 20),
        draw(3, 2450, 20),
        draw(4, 3001, -1),
    ];
    draws.sort_by_key(sort_key);
    let pipelines = |queues, orders| -> Vec<u32> {
        scene_draws(&draws, queues, orders, 1)
            .map(|d| d.pipeline)
            .collect()
    };
    let all = i32::MIN..i32::MAX;
    assert_eq!(pipelines(i32::MIN..2501, all.clone()), [1, 3]);
    assert_eq!(pipelines(2501..i32::MAX, i32::MIN..1), [4, 0]);
    assert_eq!(pipelines(2501..i32::MAX, 1..i32::MAX), [2]);
    assert_eq!(pipelines(2501..i32::MAX, all), [4, 0, 2]);
    assert!(
        scene_draws(&draws, i32::MIN..i32::MAX, i32::MIN..i32::MAX, 2)
            .next()
            .is_none()
    );
}
