use super::{
    claim_elements, convert_ease, distribution, event_beat, find_active, BoxInfo, GroupDef,
};
use crate::unity_math::{d, interpolate, st};
use bsr_format::beatmap::{Beatmap, EventBoxGroup};
use bsr_format::BpmTimeline;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub(crate) struct RotEv {
    pub t: f32,
    /// Mathf.Repeat(rotation, 360).
    pub angle: f32,
    /// The tween target from the previous event
    pub target: f32,
    pub ease: i32,
}

/// Mathf.Repeat(t, length): t - Floor(t / length) * length, clamped to [0, length].
pub(crate) fn repeat(t: f32, length: f32) -> f32 {
    st(d(t) - (d(t) / d(length)).floor() * d(length)).clamp(0.0, length)
}

/// Mathf.DeltaAngle: Repeat(target - current, 360), minus 360 above 180
pub(crate) fn delta_angle(current: f32, target: f32) -> f32 {
    let mut n = repeat(st(d(target) - d(current)), 360.0);
    if n > 180.0 {
        n = st(d(n) - 360.0);
    }
    n
}

/// LightRotationGroupEffect.ComputeTargetAngle (Automatic / Clockwise / Counterclockwise).
pub(crate) fn compute_target_angle(start: f32, target: f32, loops: i32, direction: i32) -> f32 {
    let delta = delta_angle(start, target);
    let (num, num2) = match direction {
        1 => (
            if delta >= 0.0 {
                d(start) + d(delta)
            } else {
                d(start) + d(delta) + 360.0
            },
            loops as f64 * 360.0,
        ),
        2 => (
            if delta <= 0.0 {
                d(start) + d(delta)
            } else {
                d(start) + d(delta) - 360.0
            },
            -(loops as f64) * 360.0,
        ),
        // Mathf.Sign(0) = 1
        _ => (
            d(start) + d(delta),
            if delta >= 0.0 { 1.0 } else { -1.0 } * loops as f64 * 360.0,
        ),
    };
    st(st(num) as f64 + st(num2) as f64)
}

pub(crate) fn expand_rotation(
    map: &Beatmap,
    timeline: &BpmTimeline,
    defs: &[GroupDef],
) -> HashMap<(i32, i32, i32), Vec<RotEv>> {
    let groups = &map.light_rotation_event_box_groups;
    let claims = claim_elements(groups, defs, |b| BoxInfo {
        filter: &b.filter,
        beat_param: b.beat_distribution_param,
        beat_type: b.beat_distribution_type,
        subtype: b.axis,
        last_base_beat: b.events.last().map_or(0.0, |e| e.beat),
    });
    type Raw = Vec<(f32, f32, i32, i32, i32, bool)>;
    let mut raw: HashMap<(i32, i32, i32), Raw> = HashMap::new();
    for c in &claims {
        let b = &groups[c.group].boxes[c.box_index];
        let ease = convert_ease(b.rotation_distribution_ease);
        let flip: f64 = if b.flip { -1.0 } else { 1.0 };
        let list = raw
            .entry((c.group_id, b.axis, c.entry.element))
            .or_default();
        for (j, base) in b.events.iter().enumerate() {
            let mut dist = distribution(
                j == 0,
                c.entry.distribution_order,
                b.rotation_distribution_affects_first,
                b.rotation_distribution_param,
                b.rotation_distribution_type,
                c.dist_count,
                ease,
            );
            let extra = (dist.abs() / 360.0).floor() as i32;
            dist = st(d(dist.abs()) % 360.0 * if dist >= 0.0 { 1.0 } else { -1.0 });
            let beat = event_beat(c, base.beat);
            // LightRotationBeatmapEventDataBox.Unpack: `if (!(num2 <= maxBeat)) continue;`
            if beat > c.max_beat || beat.is_nan() {
                continue;
            }
            list.push((
                timeline.beat_to_time(beat),
                st((d(dist) + d(base.rotation)) * flip),
                convert_ease(base.ease),
                base.loops + extra,
                base.direction,
                base.use_previous,
            ));
        }
    }
    raw.into_iter()
        .map(|(k, mut list)| {
            list.sort_by(|a, b| a.0.total_cmp(&b.0));
            for i in 1..list.len() {
                if list[i].5 {
                    list[i].1 = list[i - 1].1;
                }
            }
            let mut out: Vec<RotEv> = list
                .iter()
                .map(|e| RotEv {
                    t: e.0,
                    angle: repeat(e.1, 360.0),
                    target: 0.0,
                    ease: e.2,
                })
                .collect();
            for i in 1..out.len() {
                out[i].target =
                    compute_target_angle(out[i - 1].angle, out[i].angle, list[i].3, list[i].4);
            }
            (k, out)
        })
        .collect()
}

/// LightRotationGroupEffect at `now`: the angle
pub(crate) fn rotation_at(list: &[RotEv], now: f32, cursor: &mut usize) -> f32 {
    let Some(i) = find_active(list, |e| e.t, now, cursor) else {
        return 0.0;
    };
    let e = &list[i];
    match list.get(i + 1) {
        Some(n) if n.ease != -1 && now < n.t => {
            let k = interpolate(st((d(now) - d(e.t)) / (d(n.t) - d(e.t))), n.ease);
            crate::unity_math::lerp_unclamped(e.angle, n.target, k)
        }
        _ => e.angle,
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TransEv {
    pub t: f32,
    pub translation: f32,
    pub distribution: f32,
    pub ease: i32,
}

/// LightTranslationGroupEffect.ComputeTranslation
pub(crate) fn compute_translation(
    translation: f32,
    tl: [f32; 2],
    distribution: f32,
    dl: [f32; 2],
    mirror: bool,
) -> f32 {
    let t = st(((if mirror {
        -d(translation)
    } else {
        d(translation)
    }) + 1.0)
        * 0.5);
    let t2 = st(((if mirror {
        -d(distribution)
    } else {
        d(distribution)
    }) + 1.0)
        * 0.5);
    st(d(crate::unity_math::lerp_unclamped(tl[0], tl[1], t))
        + d(crate::unity_math::lerp_unclamped(dl[0], dl[1], t2)))
}

pub(crate) fn expand_translation(
    map: &Beatmap,
    timeline: &BpmTimeline,
    defs: &[GroupDef],
) -> HashMap<(i32, i32, i32), Vec<TransEv>> {
    let groups = &map.light_translation_event_box_groups;
    let claims = claim_elements(groups, defs, |b| BoxInfo {
        filter: &b.filter,
        beat_param: b.beat_distribution_param,
        beat_type: b.beat_distribution_type,
        subtype: b.axis,
        last_base_beat: b.events.last().map_or(0.0, |e| e.beat),
    });
    let mut raw: HashMap<(i32, i32, i32), Vec<(TransEv, bool)>> = HashMap::new();
    for c in &claims {
        let b = &groups[c.group].boxes[c.box_index];
        let ease = convert_ease(b.gap_distribution_ease);
        let flip: f64 = if b.flip { -1.0 } else { 1.0 };
        let list = raw
            .entry((c.group_id, b.axis, c.entry.element))
            .or_default();
        for (j, base) in b.events.iter().enumerate() {
            let dist = distribution(
                j == 0,
                c.entry.distribution_order,
                b.gap_distribution_affects_first,
                b.gap_distribution_param,
                b.gap_distribution_type,
                c.dist_count,
                ease,
            );
            let beat = event_beat(c, base.beat);
            // LightTranslationBeatmapEventDataBox.Unpack: `if (!(num <= maxBeat)) continue;`
            if beat > c.max_beat || beat.is_nan() {
                continue;
            }
            list.push((
                TransEv {
                    t: timeline.beat_to_time(beat),
                    translation: st(d(base.translation) * flip),
                    distribution: st(d(dist) * flip),
                    ease: convert_ease(base.ease),
                },
                base.use_previous,
            ));
        }
    }
    raw.into_iter()
        .map(|(k, mut list)| {
            list.sort_by(|a, b| a.0.t.total_cmp(&b.0.t));
            for i in 1..list.len() {
                // ChangeTranslation(prev.translation, prev.distribution)
                if list[i].1 {
                    let p = list[i - 1].0;
                    list[i].0.translation = p.translation;
                    list[i].0.distribution = p.distribution;
                }
            }
            (k, list.into_iter().map(|e| e.0).collect())
        })
        .collect()
}

/// LightTranslationGroupEffect: the element's position along its axis
pub(crate) fn translation_at(
    list: &[TransEv],
    now: f32,
    tl: [f32; 2],
    dl: [f32; 2],
    mirror: bool,
    cursor: &mut usize,
) -> f32 {
    let Some(i) = find_active(list, |e| e.t, now, cursor) else {
        return 0.0;
    };
    let e = &list[i];
    let from = compute_translation(e.translation, tl, e.distribution, dl, mirror);
    match list.get(i + 1) {
        Some(n) if n.ease != -1 && now < n.t => {
            let to = compute_translation(n.translation, tl, n.distribution, dl, mirror);
            let k = interpolate(st((d(now) - d(e.t)) / (d(n.t) - d(e.t))), n.ease);
            crate::unity_math::lerp_unclamped(from, to, k)
        }
        _ => from,
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FxEv {
    pub t: f32,
    pub value: f32,
    pub ease: i32,
}

pub(crate) fn expand_fx(
    map: &Beatmap,
    timeline: &BpmTimeline,
    defs: &[GroupDef],
) -> HashMap<(i32, i32), Vec<FxEv>> {
    let float_groups: Vec<EventBoxGroup<bsr_format::beatmap::FxEventBox>> = map
        .fx_event_box_groups
        .iter()
        .filter(|g| g.kind == bsr_format::beatmap::FX_FLOAT)
        .map(|g| EventBoxGroup {
            beat: g.beat,
            group_id: g.group_id,
            boxes: g.boxes.clone(),
            custom_data: None,
        })
        .collect();
    let claims = claim_elements(&float_groups, defs, |b| BoxInfo {
        filter: &b.filter,
        beat_param: b.beat_distribution_param,
        beat_type: b.beat_distribution_type,
        subtype: 0,
        last_base_beat: b.events.last().map_or(0.0, |e| e.beat),
    });
    let mut raw: HashMap<(i32, i32), Vec<(FxEv, bool)>> = HashMap::new();
    for c in &claims {
        let b = &float_groups[c.group].boxes[c.box_index];
        let ease = convert_ease(b.fx_distribution_ease);
        let list = raw.entry((c.group_id, c.entry.element)).or_default();
        for (j, base) in b.events.iter().enumerate() {
            let dist = distribution(
                j == 0,
                c.entry.distribution_order,
                b.fx_distribution_affects_first,
                b.fx_distribution_param,
                b.fx_distribution_type,
                c.dist_count,
                ease,
            );
            let beat = event_beat(c, base.beat);
            // FloatFxBeatmapEventDataBox.Unpack: `if (num < maxBeat)`
            if beat >= c.max_beat || beat.is_nan() {
                continue;
            }
            list.push((
                FxEv {
                    t: timeline.beat_to_time(beat),
                    value: st(d(base.value) + d(dist)),
                    ease: convert_ease(base.ease),
                },
                base.use_previous,
            ));
        }
    }
    raw.into_iter()
        .map(|(k, mut list)| {
            list.sort_by(|a, b| a.0.t.total_cmp(&b.0.t));
            for i in 1..list.len() {
                if list[i].1 {
                    list[i].0.value = list[i - 1].0.value;
                }
            }
            (k, list.into_iter().map(|e| e.0).collect())
        })
        .collect()
}

/// FloatFxGroupEffect (0 before the first event).
pub(crate) fn fx_at(list: &[FxEv], now: f32, cursor: &mut usize) -> f32 {
    let Some(i) = find_active(list, |e| e.t, now, cursor) else {
        return 0.0;
    };
    let e = &list[i];
    match list.get(i + 1) {
        Some(n) if n.ease != -1 && now < n.t => {
            let k = interpolate(st((d(now) - d(e.t)) / (d(n.t) - d(e.t))), n.ease);
            crate::unity_math::lerp_unclamped(e.value, n.value, k)
        }
        _ => e.value,
    }
}
