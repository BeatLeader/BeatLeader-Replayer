//! v3 / v4 event box groups -> per-element timelines, and the group effects sampling them.

use std::collections::{HashMap, HashSet};

use bsr_format::beatmap::{EventBoxGroup, IndexFilter};
use bsr_format::BpmTimeline;

use super::scheme::Color;
use crate::unity_math::{d, interpolate, st};

/// BeatmapTypeConverters.ConvertEaseType: every value it does not map
pub(crate) fn convert_ease(e: i32) -> i32 {
    match e {
        -1 | 0 | 1 | 2 | 3 | 19 | 20 | 21 | 22 | 23 | 24 | 25 | 26 | 27 | 28 | 29 | 30 | 100
        | 101 | 102 => e,
        _ => -1,
    }
}

/// Interpolation.Interpolate for a distribution: EaseType.None leaves the fraction linear.
fn dist_ease(t: f32, ease: i32) -> f32 {
    if ease == -1 {
        t
    } else {
        interpolate(t, ease)
    }
}

/// A LightGroup.
#[derive(Clone, Debug)]
pub(crate) struct GroupDef {
    pub group_id: i32,
    pub start_light_id: i32,
    pub count: i32,
    /// WhiteColorOrAlphaGroupEffectManager's _color for its groups.
    pub white: Option<Color>,
    /// Not driven by LightColorGroupEffectManager.
    pub ignore_effect_manager: bool,
}

/// BeatmapEventDataBox.GetBeatStep: Wave spreads
fn beat_step(dist_type: i32, param: f32, count: i32, last_base_beat: f32) -> f32 {
    if dist_type == 1 {
        st((d(param) - d(last_base_beat)).max(0.0) / (count - 1).max(1) as f64)
    } else {
        param
    }
}

/// BeatmapEventDataBox.GetDistribution / EventDistributionParamToStep.
fn distribution(
    is_first: bool,
    order: i32,
    affect_first: bool,
    param: f32,
    dist_type: i32,
    count: i32,
    ease: i32,
) -> f32 {
    if !affect_first && is_first {
        return 0.0;
    }
    if dist_type == 1 {
        st(d(param)
            * d(dist_ease(
                st(order as f64 / (count - 1).max(1) as f64),
                ease,
            )))
    } else {
        st(d(param) * d(dist_ease(st(order as f64 / count.max(1) as f64), ease)) * count as f64)
    }
}

pub(crate) struct BoxInfo<'a> {
    pub filter: &'a IndexFilter,
    pub beat_param: f32,
    pub beat_type: i32,
    pub subtype: i32,
    pub last_base_beat: f32,
}

pub(crate) struct Claim {
    pub group: usize,
    pub box_index: usize,
    pub group_id: i32,
    pub group_beat: f32,
    pub entry: FilterEntry,
    pub beat_step: f32,
    pub dist_count: i32,
    pub max_beat: f32,
}

pub(crate) fn claim_elements<B>(
    groups: &[EventBoxGroup<B>],
    defs: &[GroupDef],
    info: impl Fn(&B) -> BoxInfo<'_>,
) -> Vec<Claim> {
    let mut order: Vec<usize> = (0..groups.len())
        .filter(|&g| defs.iter().any(|d| d.group_id == groups[g].group_id))
        .collect();
    order.sort_by(|&a, &b| groups[a].beat.total_cmp(&groups[b].beat));
    let mut claims: Vec<Claim> = Vec::new();
    let mut last: HashMap<(i32, i32, i32), usize> = HashMap::new();
    for gi in order {
        let g = &groups[gi];
        let def = defs.iter().find(|d| d.group_id == g.group_id).unwrap();
        let mut claimed: HashSet<(i32, i32)> = HashSet::new();
        for (bi, b) in g.boxes.iter().enumerate() {
            let box_index = info(b);
            let Some(filter) = build_filter(box_index.filter, def.count) else {
                continue;
            };
            let dur_count = if filter.limits_duration {
                filter.visible_count
            } else {
                filter.count
            };
            let step = beat_step(
                box_index.beat_type,
                box_index.beat_param,
                dur_count,
                box_index.last_base_beat,
            );
            let dist_count = if filter.limits_distribution {
                filter.visible_count
            } else {
                filter.count
            };
            for &entry in &filter.entries {
                if !claimed.insert((box_index.subtype, entry.element)) {
                    continue;
                }
                let start = st(d(g.beat) + d(step) * entry.duration_order as f64);
                let key = (g.group_id, box_index.subtype, entry.element);
                if let Some(&prev) = last.get(&key) {
                    claims[prev].max_beat = start;
                }
                last.insert(key, claims.len());
                claims.push(Claim {
                    group: gi,
                    box_index: bi,
                    group_id: g.group_id,
                    group_beat: g.beat,
                    entry,
                    beat_step: step,
                    dist_count,
                    max_beat: f32::INFINITY,
                });
            }
        }
    }
    claims
}

fn event_beat(c: &Claim, base_beat: f32) -> f32 {
    st(d(c.group_beat) + d(base_beat) + d(st(c.entry.duration_order as f64 * d(c.beat_step))))
}

fn seconds_per_beat(timeline: &BpmTimeline, beat: f32) -> f32 {
    let mut bpm = timeline.start_bpm;
    for (i, r) in timeline.regions.iter().enumerate() {
        if i > 0 && r.start_beat > beat {
            break;
        }
        bpm = r.bpm;
    }
    st(60.0 / d(bpm))
}

#[inline]
pub(crate) fn find_active<T>(
    list: &[T],
    t_of: impl Fn(&T) -> f32,
    now: f32,
    cursor: &mut usize,
) -> Option<usize> {
    let mut n = (*cursor).min(list.len());
    if n > 0 && t_of(&list[n - 1]) > now {
        n = list[..n].partition_point(|e| t_of(e) <= now);
    } else {
        while n < list.len() && t_of(&list[n]) <= now {
            n += 1;
            if n > *cursor + 8 {
                n += list[n..].partition_point(|e| t_of(e) <= now);
                break;
            }
        }
    }
    *cursor = n;
    n.checked_sub(1)
}

mod color;
mod filter;
pub mod preview;
#[cfg(test)]
mod tests;
pub mod track;
mod transform;
pub(crate) use color::{expand_color, ColorTimeline};
pub(crate) use filter::{build_filter, FilterEntry};
pub(crate) use transform::{
    delta_angle, expand_fx, expand_rotation, expand_translation, fx_at, rotation_at,
    translation_at, FxEv, RotEv, TransEv,
};
