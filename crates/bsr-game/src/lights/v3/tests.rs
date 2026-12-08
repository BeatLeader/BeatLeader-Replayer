use super::transform::{compute_target_angle, compute_translation, repeat};
use super::*;

fn filter(kind: i32, p: i32, t: i32) -> IndexFilter {
    IndexFilter {
        kind,
        param0: p,
        param1: t,
        ..Default::default()
    }
}

#[test]
fn index_filters() {
    let f = build_filter(&filter(1, 2, 1), 8).unwrap();
    assert_eq!(
        f.entries.iter().map(|e| e.element).collect::<Vec<_>>(),
        vec![4, 5, 6, 7]
    );
    assert_eq!(
        f.entries
            .iter()
            .map(|e| e.duration_order)
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 3]
    );
    let f = build_filter(
        &IndexFilter {
            reversed: true,
            ..filter(1, 2, 0)
        },
        8,
    )
    .unwrap();
    assert_eq!(
        f.entries.iter().map(|e| e.element).collect::<Vec<_>>(),
        vec![7, 6, 5, 4]
    );
    let f = build_filter(&filter(2, 1, 3), 10).unwrap();
    assert_eq!(
        f.entries.iter().map(|e| e.element).collect::<Vec<_>>(),
        vec![1, 4, 7]
    );
    assert!(build_filter(&filter(2, 10, 1), 10).is_none());
    let f = build_filter(
        &IndexFilter {
            chunks: 2,
            ..filter(2, 0, 1)
        },
        10,
    )
    .unwrap();
    assert_eq!(f.entries.len(), 10);
    assert_eq!(f.entries[7].duration_order, 1);
    let f = build_filter(
        &IndexFilter {
            limit: 0.5,
            ..filter(2, 0, 1)
        },
        6,
    )
    .unwrap();
    assert_eq!(f.entries.len(), 3);
    assert_eq!(f.visible_count, 3);
    let f = build_filter(
        &IndexFilter {
            limit: 0.8,
            ..filter(2, 0, 1)
        },
        5,
    )
    .unwrap();
    assert_eq!(f.visible_count, 4);
}

#[test]
fn distributions() {
    assert_eq!(distribution(false, 2, true, 4.0, 1, 5, 0), 2.0);
    assert_eq!(distribution(false, 2, true, 4.0, 2, 5, 0), 8.0);
    assert_eq!(distribution(true, 2, false, 4.0, 1, 5, 0), 0.0);
    assert_eq!(beat_step(1, 4.0, 5, 0.0), 1.0);
    assert_eq!(beat_step(1, 4.0, 5, 6.0), 0.0);
    assert_eq!(beat_step(2, 0.5, 5, 6.0), 0.5);
}

#[test]
fn rotation_targets() {
    assert_eq!(repeat(-90.0, 360.0), 270.0);
    assert_eq!(delta_angle(270.0, 90.0), 180.0);
    assert_eq!(compute_target_angle(10.0, 350.0, 0, 0), -10.0);
    assert_eq!(compute_target_angle(10.0, 350.0, 1, 0), -370.0);
    assert_eq!(compute_target_angle(10.0, 350.0, 0, 1), 350.0);
    assert_eq!(compute_target_angle(350.0, 10.0, 0, 2), 10.0);
    assert_eq!(compute_target_angle(10.0, 350.0, 0, 2), -10.0);
}

#[test]
fn translation_limits() {
    assert_eq!(
        compute_translation(1.0, [-5.0, 5.0], -1.0, [-2.0, 2.0], false),
        3.0
    );
    assert_eq!(
        compute_translation(1.0, [-5.0, 5.0], -1.0, [-2.0, 2.0], true),
        -3.0
    );
}

#[test]
fn ease_conversion() {
    assert_eq!(convert_ease(0), 0);
    assert_eq!(convert_ease(4), -1); // InSine has no case in ConvertEaseType
    assert_eq!(convert_ease(21), 21);
    assert_eq!(convert_ease(100), 100);
}
