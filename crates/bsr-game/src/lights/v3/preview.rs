use super::{beat_step, build_filter, distribution};
use bsr_format::beatmap::IndexFilter;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElementPreview {
    pub element: i32,
    pub delay_beats: f32,
    pub distribution: f32,
}

pub struct BoxShape<'a> {
    pub filter: &'a IndexFilter,
    pub beat_param: f32,
    pub beat_type: i32,
    pub last_event_beat: f32,
    pub value_param: f32,
    pub value_type: i32,
    pub value_ease: i32,
}

/// Each element's start delay and distributed value (events after the first; the first too with
/// affect-first).
pub fn box_elements(shape: &BoxShape, group_size: i32) -> Vec<ElementPreview> {
    let Some(filter) = build_filter(shape.filter, group_size) else {
        return Vec::new();
    };
    let duration_count = if filter.limits_duration {
        filter.visible_count
    } else {
        filter.count
    };
    let step = beat_step(
        shape.beat_type,
        shape.beat_param,
        duration_count,
        shape.last_event_beat,
    );
    let distribution_count = if filter.limits_distribution {
        filter.visible_count
    } else {
        filter.count
    };
    let ease = super::convert_ease(shape.value_ease);
    filter
        .entries
        .iter()
        .map(|entry| ElementPreview {
            element: entry.element,
            delay_beats: step * entry.duration_order as f32,
            distribution: distribution(
                false,
                entry.distribution_order,
                true,
                shape.value_param,
                shape.value_type,
                distribution_count,
                ease,
            ),
        })
        .collect()
}
