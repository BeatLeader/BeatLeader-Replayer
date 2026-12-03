//! v3 / v4 event box groups -> per-element timelines (the boxes' Unpack, IndexFilter, distributions), and the group
//! effects that sample them: LightColorGroupEffect / WhiteColorOrAlphaGroupEffect, LightRotationGroupEffect,
//! LightTranslationGroupEffect, FloatFxGroupEffect.
//!
//! Every element of every group gets its effect at the managers' Start, events or not (`Tween(0, 0).ForceOnUpdate()`):
//! a rotation target rests at AngleAxis(0), a translation target at localPosition 0, a float fx target at 0 and a color
//! light at Color0 alpha 0 until the element's first event (game-verified).

use std::collections::{BTreeMap, HashMap, HashSet};

use bsr_format::beatmap::{Beatmap, EventBoxGroup, IndexFilter};
use bsr_format::BpmTimeline;

use super::clock::BoostTimeline;
use super::rng::{dotnet_shuffle, DotNetRandom};
use super::scheme::{lerp_unclamped, with_alpha, Color, ColorScheme};
use crate::umath::{d, interpolate, st};

/// BeatmapTypeConverters.ConvertEaseType: the save-data easings the game maps (None, Linear, the Quad, Circ, Bounce,
/// Elastic and Back families, the BeatSaber variants); every other value, InSine .. InOutExpo (4-18) included, is
/// EaseType.None. Values stay in save-data numbering.
pub(crate) fn convert_ease(e: i32) -> i32 {
    match e {
        -1 | 0 | 1 | 2 | 3 | 19 | 20 | 21 | 22 | 23 | 24 | 25 | 26 | 27 | 28 | 29 | 30 | 100 | 101 | 102 => e,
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FilterEntry {
    pub element: i32,
    pub duration_order: i32,
    pub distribution_order: i32,
}

#[derive(Clone, Debug)]
pub(crate) struct Filter {
    pub entries: Vec<FilterEntry>,
    pub count: i32,
    pub visible_count: i32,
    pub limits_duration: bool,
    pub limits_distribution: bool,
}

/// Mathf.CeilToInt of a float division.
fn ceil_div(a: i32, b: i32) -> i32 {
    ((a as f32) / (b as f32)).ceil() as i32
}

/// IndexFilterConverter.Convert + the IndexFilter enumeration (KeepOrder skips the seeded shuffle, RandomElements picks
/// a seeded random subset of positions for the limit). None when the filter does not convert (the box does not exist).
pub(crate) fn build_filter(f: &IndexFilter, group_size: i32) -> Option<Filter> {
    if group_size <= 0 {
        return None;
    }
    let chunk_size = if f.chunks == 0 { 1 } else { ceil_div(group_size, f.chunks) };
    if chunk_size <= 0 {
        return None;
    }
    let num2 = ceil_div(group_size, chunk_size);
    let (p, t) = (f.param0, f.param1);
    let (start, step, count) = match f.kind {
        // Division (for p 0 the game divides by zero: max(p, 1) here)
        1 => {
            let section = ceil_div(num2, p.max(1));
            let (start, end) = if f.reversed {
                let s = num2 - section * t - 1;
                (s, (s - section + 1).max(0))
            } else {
                let s = section * t;
                (s, (num2 - 1).min(s + section - 1))
            };
            (start, if end - start >= 0 { 1 } else { -1 }, (end - start).abs() + 1)
        }
        // StepAndOffset
        2 => {
            let span = num2 - p;
            if span <= 0 {
                return None;
            }
            let count = if t == 0 { 1 } else { ceil_div(span, t) };
            if f.reversed {
                (num2 - 1 - p, -t, count)
            } else {
                (p, t, count)
            }
        }
        _ => return None,
    };
    // Mathf.CeilToInt((float)_count * limit) in float (5 x 0.8f is exactly 4)
    let visible_count = if f.limit == 0.0 || f.limit == 1.0 { count } else { (count as f32 * f.limit).ceil() as i32 };
    let limits_duration = f.limit_also_affects & 1 != 0;
    let limits_distribution = f.limit_also_affects & 2 != 0;
    let mut values: Vec<i32> = (0..count).map(|i| start + i * step).collect();
    if f.random != 0 && f.random & 1 == 0 {
        values = dotnet_shuffle(&values, &mut DotNetRandom::new(f.seed));
    }
    // order indices with -1 tombstones (PickRandomElementsWithTombstone / TakeWithTombstone); a visible count <= 0 skips
    // the limit
    let orders: Vec<i32> = if visible_count <= 0 {
        (0..count).collect()
    } else if f.random & 2 != 0 {
        let mut rnd = DotNetRandom::new(f.seed);
        let mut picked = 0;
        (0..count)
            .map(|index| {
                if rnd.next(count - index) < visible_count - picked {
                    picked += 1;
                    index
                } else {
                    -1
                }
            })
            .collect()
    } else {
        (0..count).map(|i| if i < visible_count { i } else { -1 }).collect()
    };
    let mut entries = Vec::new();
    let mut limited = 0;
    for i in 0..count as usize {
        if orders[i] == -1 {
            continue;
        }
        let base = values[i];
        let index = orders[i];
        for lc in 0..chunk_size {
            let el = base * chunk_size + lc;
            if el >= group_size {
                break;
            }
            entries.push(FilterEntry {
                element: el,
                duration_order: if limits_duration { limited } else { index },
                distribution_order: if limits_distribution { limited } else { index },
            });
        }
        limited += 1;
    }
    Some(Filter { entries, count, visible_count, limits_duration, limits_distribution })
}

/// BeatmapEventDataBox.GetBeatStep: Wave spreads (param - last base event beat) over the filter's count - 1 steps.
fn beat_step(dist_type: i32, param: f32, count: i32, last_base_beat: f32) -> f32 {
    if dist_type == 1 {
        st((d(param) - d(last_base_beat)).max(0.0) / (count - 1).max(1) as f64)
    } else {
        param
    }
}

/// BeatmapEventDataBox.GetDistribution / EventDistributionParamToStep.
fn distribution(is_first: bool, order: i32, affect_first: bool, param: f32, dist_type: i32, count: i32, ease: i32) -> f32 {
    if !affect_first && is_first {
        return 0.0;
    }
    if dist_type == 1 {
        st(d(param) * d(dist_ease(st(order as f64 / (count - 1).max(1) as f64), ease)))
    } else {
        st(d(param) * d(dist_ease(st(order as f64 / count.max(1) as f64), ease)) * count as f64)
    }
}

/// The parts of a box the element claims need.
pub(crate) struct BoxInfo<'a> {
    pub filter: &'a IndexFilter,
    pub beat_param: f32,
    pub beat_type: i32,
    /// The axis for rotation / translation boxes, 0 otherwise.
    pub subtype: i32,
    pub last_base_beat: f32,
}

/// A box's events for one element of a group.
pub(crate) struct Claim {
    pub group: usize,
    pub bx: usize,
    pub group_id: i32,
    pub group_beat: f32,
    pub entry: FilterEntry,
    pub beat_step: f32,
    pub dist_count: i32,
    pub max_beat: f32,
}

/// Element claims of one event-box-group type: per group id the groups ordered by beat (ties keep file order). Inside a
/// group the first box whose filter yields an element claims it (per element and box subtype); boxes without events
/// claim too, boxes whose filter fails to convert don't exist. A claim starts at group beat + beatStep * its duration
/// order, and cuts the previous claim of that element at its start (`max_beat`; the box Unpack decides whether an event
/// at max_beat survives).
pub(crate) fn claim_elements<B>(groups: &[EventBoxGroup<B>], defs: &[GroupDef], info: impl Fn(&B) -> BoxInfo<'_>) -> Vec<Claim> {
    let mut order: Vec<usize> = (0..groups.len()).filter(|&g| defs.iter().any(|d| d.group_id == groups[g].group_id)).collect();
    order.sort_by(|&a, &b| groups[a].beat.total_cmp(&groups[b].beat));
    let mut claims: Vec<Claim> = Vec::new();
    let mut last: HashMap<(i32, i32, i32), usize> = HashMap::new();
    for gi in order {
        let g = &groups[gi];
        let def = defs.iter().find(|d| d.group_id == g.group_id).unwrap();
        let mut claimed: HashSet<(i32, i32)> = HashSet::new();
        for (bi, b) in g.boxes.iter().enumerate() {
            let bx = info(b);
            let Some(filter) = build_filter(bx.filter, def.count) else { continue };
            let dur_count = if filter.limits_duration { filter.visible_count } else { filter.count };
            let step = beat_step(bx.beat_type, bx.beat_param, dur_count, bx.last_base_beat);
            let dist_count = if filter.limits_distribution { filter.visible_count } else { filter.count };
            for &entry in &filter.entries {
                if !claimed.insert((bx.subtype, entry.element)) {
                    continue;
                }
                let start = st(d(g.beat) + d(step) * entry.duration_order as f64);
                let key = (g.group_id, bx.subtype, entry.element);
                if let Some(&prev) = last.get(&key) {
                    claims[prev].max_beat = start;
                }
                last.insert(key, claims.len());
                claims.push(Claim { group: gi, bx: bi, group_id: g.group_id, group_beat: g.beat, entry, beat_step: step, dist_count, max_beat: f32::INFINITY });
            }
        }
    }
    claims
}

/// The absolute beat of a box's base event: `groupBoxBeat + baseData.beat + durationOrder * beatStep` in float.
fn event_beat(c: &Claim, base_beat: f32) -> f32 {
    st(d(c.group_beat) + d(base_beat) + d(st(c.entry.duration_order as f64 * d(c.beat_step))))
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ColorEv {
    pub t: f32,
    /// IBpmController.oneBeatDuration at the event.
    pub spb: f32,
    pub slot: usize,
    pub brightness: f32,
    /// -1 (None): the previous event does not tween into this one.
    pub ease: i32,
    pub strobe_freq: i32,
    pub strobe_bri: f32,
    pub strobe_fade: bool,
}

/// One light id's LightColorGroupEffect (or WhiteColorOrAlphaGroupEffect).
pub(crate) struct ColorTimeline {
    pub light_id: i32,
    pub events: Vec<ColorEv>,
    /// WhiteColorOrAlphaGroupEffect: GetColor = the manager's _color (the non-boost ColorW for ColorW events), never
    /// re-set on boost changes.
    pub white: Option<Color>,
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

/// lightColorEventBoxGroups -> one timeline per element light id (startLightId + element) of every group.
pub(crate) fn expand_color(map: &Beatmap, timeline: &BpmTimeline, defs: &[GroupDef]) -> Vec<ColorTimeline> {
    let groups = &map.light_color_event_box_groups;
    let claims = claim_elements(groups, defs, |b| BoxInfo {
        filter: &b.filter,
        beat_param: b.beat_distribution_param,
        beat_type: b.beat_distribution_type,
        subtype: 0,
        last_base_beat: b.events.last().map_or(0.0, |e| e.beat),
    });
    // light id -> (events with their use-previous flag, the white manager's color)
    type Pending = (Vec<(ColorEv, bool)>, Option<Color>);
    let mut by_id: BTreeMap<i32, Pending> = BTreeMap::new();
    for def in defs {
        for e in 0..def.count {
            by_id.entry(def.start_light_id + e).or_insert((Vec::new(), def.white));
        }
    }
    for c in &claims {
        let def = defs.iter().find(|d| d.group_id == c.group_id).unwrap();
        let b = &groups[c.group].boxes[c.bx];
        let ease = convert_ease(b.brightness_distribution_ease);
        let list = &mut by_id.entry(def.start_light_id + c.entry.element).or_insert((Vec::new(), def.white)).0;
        for (j, base) in b.events.iter().enumerate() {
            let dist = distribution(j == 0, c.entry.distribution_order, b.brightness_distribution_affects_first, b.brightness_distribution_param, b.brightness_distribution_type, c.dist_count, ease);
            let beat = event_beat(c, base.beat);
            // LightColorBeatmapEventDataBox.Unpack: `if (!(num < maxBeat)) continue;`
            if beat >= c.max_beat || beat.is_nan() {
                continue;
            }
            list.push((
                ColorEv {
                    t: timeline.beat_to_time(beat),
                    spb: seconds_per_beat(timeline, beat),
                    slot: match base.color {
                        1 => 1,
                        2 => 2,
                        _ => 0,
                    },
                    brightness: st(d(base.brightness) + d(dist)),
                    ease: convert_ease(base.ease),
                    strobe_freq: base.strobe_frequency,
                    strobe_bri: base.strobe_brightness,
                    strobe_fade: base.strobe_fade,
                },
                base.use_previous,
            ));
        }
    }
    by_id
        .into_iter()
        .map(|(light_id, (mut list, white))| {
            list.sort_by(|a, b| a.0.t.total_cmp(&b.0.t));
            // CopyColorDataFrom: an extend event takes the previous event's color type, brightness and strobe, in order
            for i in 1..list.len() {
                if list[i].1 {
                    let p = list[i - 1].0;
                    let e = &mut list[i].0;
                    e.slot = p.slot;
                    e.brightness = p.brightness;
                    e.strobe_freq = p.strobe_freq;
                    e.strobe_bri = p.strobe_bri;
                    e.strobe_fade = p.strobe_fade;
                }
            }
            ColorTimeline { light_id, events: list.into_iter().map(|e| e.0).collect(), white }
        })
        .collect()
}

/// Index of the last event with t <= now. `cursor` (the count at the previous query) makes forward play O(1).
#[inline]
pub(crate) fn find_active<T>(list: &[T], t_of: impl Fn(&T) -> f32, now: f32, cursor: &mut usize) -> Option<usize> {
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

impl ColorTimeline {
    /// LightColorGroupEffect: SetData + the linear FloatTween (the next event's ease only decides whether to tween) and
    /// SetColor. GetColor = ColorForType(type, boost).ColorWithAlpha(a * brightness); UseBoostColors swaps the palettes
    /// mid-tween. Returns the color and the last SetColorForId time.
    pub fn sample(&self, now: f32, scheme: &ColorScheme, boost: &BoostTimeline, cursor: &mut usize) -> (Color, f32) {
        let on = self.white.is_none() && boost.active_at(now);
        let get = |slot: usize, bri: f32| -> Color {
            let c = match self.white {
                Some(_) if slot == 2 => scheme.for_type(2, false),
                Some(w) => w,
                None => scheme.for_type(slot as i32, on),
            };
            with_alpha(c, st(d(c[3]) * d(bri)))
        };
        let mut changed_at = f32::NEG_INFINITY;
        let color = match find_active(&self.events, |e| e.t, now, cursor) {
            // the constructor: Color0 at alpha 0
            None => with_alpha(scheme.for_type(0, on), 0.0),
            Some(i) => {
                let e = &self.events[i];
                let n = self.events.get(i + 1);
                let to_next = n.filter(|n| n.ease != -1);
                // tween over [E, N] when easing into N; a strobe without an eased next event tweens to the next event's
                // time (or E + 1000 s); else no tween
                let tween_end = if to_next.is_some() || e.strobe_freq > 0 { n.map_or(e.t + 1000.0, |n| n.t) } else { e.t };
                let dur = st(d(tween_end) - d(e.t));
                let t = if dur > 0.0 { ((d(now) - d(e.t)) / d(dur)).clamp(0.0, 1.0) as f32 } else { 0.0 };
                changed_at = if dur > 0.0 && now < tween_end { now } else { tween_end };
                let from = get(e.slot, e.brightness);
                let to = to_next.map_or(from, |n| get(n.slot, n.brightness));
                let mut c = lerp_unclamped(from, to, t);
                // Strobe frequencies per beat / oneBeatDuration (SetData). Game bug, ported: UseBoostColors -> SetData
                // divides the per-second frequencies by oneBeatDuration again, so each boost toggle while E holds speeds
                // its strobe up by BPM / 60 (phase taken at the new rate over the whole span).
                let redivisions = if self.white.is_some() { 0 } else { boost.toggles_in(e.t, now) };
                let scale = (1.0 / d(e.spb)).powi(redivisions as i32);
                let from_f = d(e.strobe_freq as f32) / d(e.spb) * scale;
                let to_f = d(to_next.map_or(e.strobe_freq, |n| n.strobe_freq) as f32) / d(e.spb) * scale;
                if (from_f > 0.0 || to_f > 0.0) && dur > 0.0 {
                    let num = d(t) * d(dur);
                    let num2 = num * num / (2.0 * d(dur));
                    let phase = (-from_f * num2 + from_f * num + to_f * num2) % 1.0;
                    let to_bri = to_next.map_or(e.strobe_bri, |n| n.strobe_bri);
                    let alpha = crate::umath::lerp_unclamped(e.strobe_bri, to_bri, t);
                    if e.strobe_fade {
                        let k = interpolate(st(1.0 - (phase * 2.0 - 1.0).abs()), 9);
                        c = lerp_unclamped(c, with_alpha(c, alpha), k);
                    } else if phase > 0.5 {
                        c = with_alpha(c, alpha);
                    }
                }
                c
            }
        };
        // a later boost change re-sets the color (ForceOnUpdate); WhiteColorOrAlpha has no boost hook
        if self.white.is_none() {
            if let Some(tg) = boost.last_toggle_at_or_before(now) {
                if tg > changed_at {
                    changed_at = tg;
                }
            }
        }
        (color, changed_at)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RotEv {
    pub t: f32,
    /// Mathf.Repeat(rotation, 360).
    pub angle: f32,
    /// The tween target from the previous event: ComputeTargetAngle(previous angle, angle, loops, direction).
    pub target: f32,
    pub ease: i32,
}

/// Mathf.Repeat(t, length): t - Floor(t / length) * length, clamped to [0, length].
pub(crate) fn repeat(t: f32, length: f32) -> f32 {
    st(d(t) - (d(t) / d(length)).floor() * d(length)).clamp(0.0, length)
}

/// Mathf.DeltaAngle: Repeat(target - current, 360), minus 360 above 180 (an exact half turn is +180).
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
        1 => (if delta >= 0.0 { d(start) + d(delta) } else { d(start) + d(delta) + 360.0 }, loops as f64 * 360.0),
        2 => (if delta <= 0.0 { d(start) + d(delta) } else { d(start) + d(delta) - 360.0 }, -(loops as f64) * 360.0),
        // Mathf.Sign(0) = 1
        _ => (d(start) + d(delta), if delta >= 0.0 { 1.0 } else { -1.0 } * loops as f64 * 360.0),
    };
    st(st(num) as f64 + st(num2) as f64)
}

/// lightRotationEventBoxGroups -> per (group, axis, element) timelines.
pub(crate) fn expand_rotation(map: &Beatmap, timeline: &BpmTimeline, defs: &[GroupDef]) -> HashMap<(i32, i32, i32), Vec<RotEv>> {
    let groups = &map.light_rotation_event_box_groups;
    let claims = claim_elements(groups, defs, |b| BoxInfo {
        filter: &b.filter,
        beat_param: b.beat_distribution_param,
        beat_type: b.beat_distribution_type,
        subtype: b.axis,
        last_base_beat: b.events.last().map_or(0.0, |e| e.beat),
    });
    // (time, rotation, ease, loops, direction, use previous)
    type Raw = Vec<(f32, f32, i32, i32, i32, bool)>;
    let mut raw: HashMap<(i32, i32, i32), Raw> = HashMap::new();
    for c in &claims {
        let b = &groups[c.group].boxes[c.bx];
        let ease = convert_ease(b.rotation_distribution_ease);
        let flip: f64 = if b.flip { -1.0 } else { 1.0 };
        let list = raw.entry((c.group_id, b.axis, c.entry.element)).or_default();
        for (j, base) in b.events.iter().enumerate() {
            let mut dist = distribution(j == 0, c.entry.distribution_order, b.rotation_distribution_affects_first, b.rotation_distribution_param, b.rotation_distribution_type, c.dist_count, ease);
            // Unpack: whole turns of the distribution become extra loops
            let extra = (dist.abs() / 360.0).floor() as i32;
            dist = st(d(dist.abs()) % 360.0 * if dist >= 0.0 { 1.0 } else { -1.0 });
            let beat = event_beat(c, base.beat);
            // LightRotationBeatmapEventDataBox.Unpack: `if (!(num2 <= maxBeat)) continue;`
            if beat > c.max_beat || beat.is_nan() {
                continue;
            }
            list.push((timeline.beat_to_time(beat), st((d(dist) + d(base.rotation)) * flip), convert_ease(base.ease), base.loops + extra, base.direction, base.use_previous));
        }
    }
    raw.into_iter()
        .map(|(k, mut list)| {
            list.sort_by(|a, b| a.0.total_cmp(&b.0));
            for i in 1..list.len() {
                // usePreviousEventRotationValue
                if list[i].5 {
                    list[i].1 = list[i - 1].1;
                }
            }
            let mut out: Vec<RotEv> = list.iter().map(|e| RotEv { t: e.0, angle: repeat(e.1, 360.0), target: 0.0, ease: e.2 }).collect();
            for i in 1..out.len() {
                out[i].target = compute_target_angle(out[i - 1].angle, out[i].angle, list[i].3, list[i].4);
            }
            (k, out)
        })
        .collect()
}

/// LightRotationGroupEffect at `now`: the angle (degrees, before the mirror) of the element's tween.
pub(crate) fn rotation_at(list: &[RotEv], now: f32, cursor: &mut usize) -> f32 {
    let Some(i) = find_active(list, |e| e.t, now, cursor) else { return 0.0 };
    let e = &list[i];
    match list.get(i + 1) {
        Some(n) if n.ease != -1 && now < n.t => {
            let k = interpolate(st((d(now) - d(e.t)) / (d(n.t) - d(e.t))), n.ease);
            crate::umath::lerp_unclamped(e.angle, n.target, k)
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

/// LightTranslationGroupEffect.ComputeTranslation: the event value and the element's distribution lerped unclamped into
/// the group's limits.
pub(crate) fn compute_translation(translation: f32, tl: [f32; 2], distribution: f32, dl: [f32; 2], mirror: bool) -> f32 {
    let t = st(((if mirror { -d(translation) } else { d(translation) }) + 1.0) * 0.5);
    let t2 = st(((if mirror { -d(distribution) } else { d(distribution) }) + 1.0) * 0.5);
    st(d(crate::umath::lerp_unclamped(tl[0], tl[1], t)) + d(crate::umath::lerp_unclamped(dl[0], dl[1], t2)))
}

/// lightTranslationEventBoxGroups -> per (group, axis, element) timelines.
pub(crate) fn expand_translation(map: &Beatmap, timeline: &BpmTimeline, defs: &[GroupDef]) -> HashMap<(i32, i32, i32), Vec<TransEv>> {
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
        let b = &groups[c.group].boxes[c.bx];
        let ease = convert_ease(b.gap_distribution_ease);
        let flip: f64 = if b.flip { -1.0 } else { 1.0 };
        let list = raw.entry((c.group_id, b.axis, c.entry.element)).or_default();
        for (j, base) in b.events.iter().enumerate() {
            let dist = distribution(j == 0, c.entry.distribution_order, b.gap_distribution_affects_first, b.gap_distribution_param, b.gap_distribution_type, c.dist_count, ease);
            let beat = event_beat(c, base.beat);
            // LightTranslationBeatmapEventDataBox.Unpack: `if (!(num <= maxBeat)) continue;`
            if beat > c.max_beat || beat.is_nan() {
                continue;
            }
            list.push((
                TransEv { t: timeline.beat_to_time(beat), translation: st(d(base.translation) * flip), distribution: st(d(dist) * flip), ease: convert_ease(base.ease) },
                base.use_previous,
            ));
        }
    }
    raw.into_iter()
        .map(|(k, mut list)| {
            list.sort_by(|a, b| a.0.t.total_cmp(&b.0.t));
            for i in 1..list.len() {
                // ChangeTranslation(prev.translation, prev.distribution): the previous event's distribution too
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

/// LightTranslationGroupEffect: the element's position along its axis (0 before its first event, not
/// ComputeTranslation(0)).
pub(crate) fn translation_at(list: &[TransEv], now: f32, tl: [f32; 2], dl: [f32; 2], mirror: bool, cursor: &mut usize) -> f32 {
    let Some(i) = find_active(list, |e| e.t, now, cursor) else { return 0.0 };
    let e = &list[i];
    let from = compute_translation(e.translation, tl, e.distribution, dl, mirror);
    match list.get(i + 1) {
        Some(n) if n.ease != -1 && now < n.t => {
            let to = compute_translation(n.translation, tl, n.distribution, dl, mirror);
            let k = interpolate(st((d(now) - d(e.t)) / (d(n.t) - d(e.t))), n.ease);
            crate::umath::lerp_unclamped(from, to, k)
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

/// Float fx groups -> per (group, element) timelines.
pub(crate) fn expand_fx(map: &Beatmap, timeline: &BpmTimeline, defs: &[GroupDef]) -> HashMap<(i32, i32), Vec<FxEv>> {
    // only Float groups carry float values
    let float_groups: Vec<EventBoxGroup<bsr_format::beatmap::FxEventBox>> = map
        .fx_event_box_groups
        .iter()
        .filter(|g| g.kind == bsr_format::beatmap::FX_FLOAT)
        .map(|g| EventBoxGroup { beat: g.beat, group_id: g.group_id, boxes: g.boxes.clone(), custom_data: None })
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
        let b = &float_groups[c.group].boxes[c.bx];
        let ease = convert_ease(b.fx_distribution_ease);
        let list = raw.entry((c.group_id, c.entry.element)).or_default();
        for (j, base) in b.events.iter().enumerate() {
            let dist = distribution(j == 0, c.entry.distribution_order, b.fx_distribution_affects_first, b.fx_distribution_param, b.fx_distribution_type, c.dist_count, ease);
            let beat = event_beat(c, base.beat);
            // FloatFxBeatmapEventDataBox.Unpack: `if (num < maxBeat)`
            if beat >= c.max_beat || beat.is_nan() {
                continue;
            }
            list.push((FxEv { t: timeline.beat_to_time(beat), value: st(d(base.value) + d(dist)), ease: convert_ease(base.ease) }, base.use_previous));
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
    let Some(i) = find_active(list, |e| e.t, now, cursor) else { return 0.0 };
    let e = &list[i];
    match list.get(i + 1) {
        Some(n) if n.ease != -1 && now < n.t => {
            let k = interpolate(st((d(now) - d(e.t)) / (d(n.t) - d(e.t))), n.ease);
            crate::umath::lerp_unclamped(e.value, n.value, k)
        }
        _ => e.value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(kind: i32, p: i32, t: i32) -> IndexFilter {
        IndexFilter { kind, param0: p, param1: t, ..Default::default() }
    }

    #[test]
    fn index_filters() {
        // division into 2 sections, the second: elements 4..7 of 8
        let f = build_filter(&filter(1, 2, 1), 8).unwrap();
        assert_eq!(f.entries.iter().map(|e| e.element).collect::<Vec<_>>(), vec![4, 5, 6, 7]);
        assert_eq!(f.entries.iter().map(|e| e.duration_order).collect::<Vec<_>>(), vec![0, 1, 2, 3]);
        // reversed: from the end of the first section counting down
        let f = build_filter(&IndexFilter { reversed: true, ..filter(1, 2, 0) }, 8).unwrap();
        assert_eq!(f.entries.iter().map(|e| e.element).collect::<Vec<_>>(), vec![7, 6, 5, 4]);
        // step 3 offset 1 of 10
        let f = build_filter(&filter(2, 1, 3), 10).unwrap();
        assert_eq!(f.entries.iter().map(|e| e.element).collect::<Vec<_>>(), vec![1, 4, 7]);
        // offset past the group: no box
        assert!(build_filter(&filter(2, 10, 1), 10).is_none());
        // 2 chunks of 5, all of them: every element, orders by chunk
        let f = build_filter(&IndexFilter { chunks: 2, ..filter(2, 0, 1) }, 10).unwrap();
        assert_eq!(f.entries.len(), 10);
        assert_eq!(f.entries[7].duration_order, 1);
        // a limit of 0.5 keeps the first half of the positions
        let f = build_filter(&IndexFilter { limit: 0.5, ..filter(2, 0, 1) }, 6).unwrap();
        assert_eq!(f.entries.len(), 3);
        assert_eq!(f.visible_count, 3);
        // 5 x 0.8 = 4 exactly in float
        let f = build_filter(&IndexFilter { limit: 0.8, ..filter(2, 0, 1) }, 5).unwrap();
        assert_eq!(f.visible_count, 4);
    }

    #[test]
    fn distributions() {
        // wave over 5 elements of 4 beats: 0, 1, 2, 3, 4 (linear); step: order * param
        assert_eq!(distribution(false, 2, true, 4.0, 1, 5, 0), 2.0);
        assert_eq!(distribution(false, 2, true, 4.0, 2, 5, 0), 8.0);
        // the first base event is not distributed unless the box says so
        assert_eq!(distribution(true, 2, false, 4.0, 1, 5, 0), 0.0);
        assert_eq!(beat_step(1, 4.0, 5, 0.0), 1.0);
        assert_eq!(beat_step(1, 4.0, 5, 6.0), 0.0);
        assert_eq!(beat_step(2, 0.5, 5, 6.0), 0.5);
    }

    #[test]
    fn rotation_targets() {
        assert_eq!(repeat(-90.0, 360.0), 270.0);
        assert_eq!(delta_angle(270.0, 90.0), 180.0);
        // Automatic picks the short way, loops add whole turns in its direction
        assert_eq!(compute_target_angle(10.0, 350.0, 0, 0), -10.0);
        assert_eq!(compute_target_angle(10.0, 350.0, 1, 0), -370.0);
        // clockwise always increases, counter-clockwise decreases
        assert_eq!(compute_target_angle(10.0, 350.0, 0, 1), 350.0);
        assert_eq!(compute_target_angle(350.0, 10.0, 0, 2), 10.0);
        assert_eq!(compute_target_angle(10.0, 350.0, 0, 2), -10.0);
    }

    #[test]
    fn translation_limits() {
        // -1..1 maps onto the limits; the distribution adds its own range
        assert_eq!(compute_translation(1.0, [-5.0, 5.0], -1.0, [-2.0, 2.0], false), 3.0);
        assert_eq!(compute_translation(1.0, [-5.0, 5.0], -1.0, [-2.0, 2.0], true), -3.0);
    }

    #[test]
    fn ease_conversion() {
        assert_eq!(convert_ease(0), 0);
        assert_eq!(convert_ease(4), -1); // InSine has no case in ConvertEaseType
        assert_eq!(convert_ease(21), 21);
        assert_eq!(convert_ease(100), 100);
    }
}
