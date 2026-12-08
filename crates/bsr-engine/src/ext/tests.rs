use super::frames::calls_ready;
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
fn calls_ready_stop_before_the_oldest_unready_call() {
    assert_eq!(calls_ready(10, std::iter::empty()), 10);
    assert_eq!(calls_ready(10, [9, 7].into_iter()), 6);
    assert_eq!(calls_ready(1, [1].into_iter()), 0);
}
