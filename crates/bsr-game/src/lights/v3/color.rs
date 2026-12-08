use super::super::clock::BoostTimeline;
use super::super::scheme::{lerp_unclamped, with_alpha, Color, ColorScheme};
use super::{
    claim_elements, convert_ease, distribution, event_beat, find_active, seconds_per_beat, BoxInfo,
    GroupDef,
};
use crate::unity_math::{d, interpolate, st};
use bsr_format::beatmap::Beatmap;
use bsr_format::BpmTimeline;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
pub(crate) struct ColorEv {
    pub t: f32,
    /// IBpmController.oneBeatDuration at the event.
    pub beat_duration: f32,
    pub slot: usize,
    pub brightness: f32,
    pub ease: i32,
    pub strobe_freq: i32,
    pub strobe_bri: f32,
    pub strobe_fade: bool,
}

/// One light id's LightColorGroupEffect (or WhiteColorOrAlphaGroupEffect).
pub(crate) struct ColorTimeline {
    pub light_id: i32,
    pub events: Vec<ColorEv>,
    /// WhiteColorOrAlphaGroupEffect: GetColor = the manager's _color
    pub white: Option<Color>,
}

pub(crate) fn expand_color(
    map: &Beatmap,
    timeline: &BpmTimeline,
    defs: &[GroupDef],
) -> Vec<ColorTimeline> {
    let groups = &map.light_color_event_box_groups;
    let claims = claim_elements(groups, defs, |b| BoxInfo {
        filter: &b.filter,
        beat_param: b.beat_distribution_param,
        beat_type: b.beat_distribution_type,
        subtype: 0,
        last_base_beat: b.events.last().map_or(0.0, |e| e.beat),
    });
    type Pending = (Vec<(ColorEv, bool)>, Option<Color>);
    let mut by_id: BTreeMap<i32, Pending> = BTreeMap::new();
    for def in defs {
        for e in 0..def.count {
            by_id
                .entry(def.start_light_id + e)
                .or_insert((Vec::new(), def.white));
        }
    }
    for c in &claims {
        let def = defs.iter().find(|d| d.group_id == c.group_id).unwrap();
        let b = &groups[c.group].boxes[c.box_index];
        let ease = convert_ease(b.brightness_distribution_ease);
        let list = &mut by_id
            .entry(def.start_light_id + c.entry.element)
            .or_insert((Vec::new(), def.white))
            .0;
        for (j, base) in b.events.iter().enumerate() {
            let dist = distribution(
                j == 0,
                c.entry.distribution_order,
                b.brightness_distribution_affects_first,
                b.brightness_distribution_param,
                b.brightness_distribution_type,
                c.dist_count,
                ease,
            );
            let beat = event_beat(c, base.beat);
            // LightColorBeatmapEventDataBox.Unpack: `if (!(num < maxBeat)) continue;`
            if beat >= c.max_beat || beat.is_nan() {
                continue;
            }
            list.push((
                ColorEv {
                    t: timeline.beat_to_time(beat),
                    beat_duration: seconds_per_beat(timeline, beat),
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
            // CopyColorDataFrom: an extend event takes the previous event's color type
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
            ColorTimeline {
                light_id,
                events: list.into_iter().map(|e| e.0).collect(),
                white,
            }
        })
        .collect()
}

impl ColorTimeline {
    /// LightColorGroupEffect: SetData + the linear FloatTween and SetColor; GetColor
    pub fn sample(
        &self,
        now: f32,
        scheme: &ColorScheme,
        boost: &BoostTimeline,
        cursor: &mut usize,
    ) -> (Color, f32) {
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
            None => with_alpha(scheme.for_type(0, on), 0.0),
            Some(i) => {
                let e = &self.events[i];
                let n = self.events.get(i + 1);
                let to_next = n.filter(|n| n.ease != -1);
                let tween_end = if to_next.is_some() || e.strobe_freq > 0 {
                    n.map_or(e.t + 1000.0, |n| n.t)
                } else {
                    e.t
                };
                let dur = st(d(tween_end) - d(e.t));
                let t = if dur > 0.0 {
                    ((d(now) - d(e.t)) / d(dur)).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                changed_at = if dur > 0.0 && now < tween_end {
                    now
                } else {
                    tween_end
                };
                let from = get(e.slot, e.brightness);
                let to = to_next.map_or(from, |n| get(n.slot, n.brightness));
                let mut c = lerp_unclamped(from, to, t);
                // Game bug, ported: UseBoostColors
                let redivisions = if self.white.is_some() {
                    0
                } else {
                    boost.toggles_in(e.t, now)
                };
                let scale = (1.0 / d(e.beat_duration)).powi(redivisions as i32);
                let from_f = d(e.strobe_freq as f32) / d(e.beat_duration) * scale;
                let to_f = d(to_next.map_or(e.strobe_freq, |n| n.strobe_freq) as f32)
                    / d(e.beat_duration)
                    * scale;
                if (from_f > 0.0 || to_f > 0.0) && dur > 0.0 {
                    let num = d(t) * d(dur);
                    let num2 = num * num / (2.0 * d(dur));
                    let phase = (-from_f * num2 + from_f * num + to_f * num2) % 1.0;
                    let to_bri = to_next.map_or(e.strobe_bri, |n| n.strobe_bri);
                    let alpha = crate::unity_math::lerp_unclamped(e.strobe_bri, to_bri, t);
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
        // a later boost change re-sets the color (ForceOnUpdate)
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
