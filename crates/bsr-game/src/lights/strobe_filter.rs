//! The "Strobe filter" preset: BeatmapDataStrobeFilterTransform on the loaded beatmap

use bsr_format::beatmap::{BasicEvent, Beatmap};
use bsr_format::BpmTimeline;

/// EnvironmentEffectsFilterPreset (plus `Off` for all lights dark).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EffectsFilter {
    #[default]
    AllEffects,
    StrobeFilter,
    NoEffects,
    Off,
}

pub fn light_map(
    map: &bsr_format::LoadedMap,
    environment: &str,
    preset: EffectsFilter,
) -> Option<bsr_format::LoadedMap> {
    match preset {
        EffectsFilter::AllEffects => None,
        EffectsFilter::StrobeFilter => Some(filtered(map, environment).0),
        EffectsFilter::NoEffects => Some(crate::lights::no_effects::filtered(map, environment).0),
        EffectsFilter::Off => Some(crate::lights::no_effects::lights_off(map)),
    }
}

pub fn filtered(
    map: &bsr_format::LoadedMap,
    environment: &str,
) -> (bsr_format::LoadedMap, FilterStats) {
    let mut out = map.clone();
    let timeline = BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
    let stats = apply(
        &mut out.beatmap,
        &timeline,
        intensity_reduction(environment),
    );
    (out, stats)
}

/// EnvironmentInfoSO._environmentIntensityReductionOptions (compressExpand, rotateRings)
pub(crate) fn intensity_reduction(environment: &str) -> (bool, bool) {
    (environment == "KaleidoscopeEnvironment", false)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FilterStats {
    pub basic_before: usize,
    pub basic_after: usize,
    pub collapsed: usize,
    pub dropped: usize,
    pub removed_ring_events: usize,
    pub strobes_cleared: usize,
}

#[derive(Default)]
struct Streak {
    active: bool,
    start_time: f32,
    start_color: i32,
    last_time: f32,
    last_color: i32,
    last_on: bool,
    original: usize,
    found_colored: bool,
    last: usize,
    events: usize,
}

impl Streak {
    fn start(&mut self, e: &BasicEvent, t: f32, index: usize) {
        self.active = true;
        let on = e.value != 0;
        self.last_on = on && !is_flash_fade(e.value);
        self.start_time = t;
        self.last_time = t;
        if on {
            self.start_color = color_type(e.value);
            self.last_color = self.start_color;
            self.found_colored = true;
        } else {
            // StartPotentialStrobe keeps the previous streak's start color until a colored event
            self.found_colored = false;
        }
        self.original = index;
        self.last = index;
        self.events = 1;
    }

    fn add(&mut self, e: &BasicEvent, t: f32, index: usize) {
        self.last = index;
        self.last_time = t;
        self.last_color = color_type(e.value);
        let on = e.value != 0;
        self.last_on = on && !is_flash_fade(e.value);
        if !self.found_colored && on {
            self.start_color = self.last_color;
            self.found_colored = true;
        }
        self.events += 1;
    }
}

fn is_flash_fade(value: i32) -> bool {
    value == 3 || value == 7 || value == 11 || value == -1
}

/// BeatmapEventDataLightsExtensions.GetLightColorTypeFromEventDataValue: 0 Color0, 1 Color1
fn color_type(value: i32) -> i32 {
    match value {
        -1..=4 => 0,
        5..=8 => 1,
        9..=12 => 2,
        _ => 0,
    }
}

/// GetOnEventDataValue (a streak's start color defaults to Color0, never None).
fn on_value(color: i32) -> i32 {
    match color {
        1 => 5,
        2 => 9,
        _ => 1,
    }
}

/// GetFlashAndFadeToBlackEventDataValue.
fn flash_fade_value(color: i32) -> i32 {
    match color {
        1 => 7,
        2 => 11,
        _ => 3,
    }
}

/// Mathf.Approximately: |a - b| < max(1e-6 · max(|a|, |b|), Mathf.Epsilon · 8).
fn approximately(a: f32, b: f32) -> bool {
    (b - a).abs() < (1e-6 * a.abs().max(b.abs())).max(f32::EPSILON * 8.0)
}

/// BeatmapDataStrobeFilterTransform.CreateTransformedData on `map` in place; `reduction`
pub fn apply(map: &mut Beatmap, timeline: &BpmTimeline, reduction: (bool, bool)) -> FilterStats {
    let mut stats = FilterStats {
        basic_before: map.basic_events.len(),
        ..Default::default()
    };
    for g in &mut map.light_color_event_box_groups {
        for b in &mut g.boxes {
            for e in &mut b.events {
                if e.strobe_frequency != 0 {
                    stats.strobes_cleared += 1;
                }
                e.strobe_frequency = 0;
            }
        }
    }
    let (remove_compress_expand, remove_rotate_rings) = reduction;
    let src = std::mem::take(&mut map.basic_events);
    // the game iterates its time-sorted items: equal times in insertion (file) order
    let mut order: Vec<(f32, usize)> = src
        .iter()
        .enumerate()
        .map(|(i, e)| (timeline.beat_to_time(e.beat), i))
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f32, BasicEvent)> = Vec::with_capacity(src.len());
    let mut streaks: [Streak; 5] = Default::default();
    for &(t, i) in &order {
        let e = &src[i];
        if (remove_compress_expand && e.event_type == 9)
            || (remove_rotate_rings && e.event_type == 8)
        {
            stats.removed_ring_events += 1;
            continue;
        }
        if !(0..=4).contains(&e.event_type) || matches!(e.value, 4 | 8 | 12) {
            out.push((t, e.clone()));
            continue;
        }
        let s = &mut streaks[e.event_type as usize];
        if s.active {
            if t - s.last_time < 0.1 {
                s.add(e, t, i);
                continue;
            }
            if !approximately(s.start_time, s.last_time) {
                let (first_beat, last_beat) = (src[s.original].beat, src[s.last].beat);
                out.push((
                    s.start_time,
                    BasicEvent {
                        beat: first_beat,
                        event_type: e.event_type,
                        value: on_value(s.start_color),
                        float_value: e.float_value,
                        custom_data: src[s.original].custom_data.clone(),
                    },
                ));
                let end_value = if s.last_on {
                    on_value(s.last_color)
                } else {
                    flash_fade_value(s.last_color)
                };
                out.push((
                    s.last_time,
                    BasicEvent {
                        beat: last_beat,
                        event_type: e.event_type,
                        value: end_value,
                        float_value: e.float_value,
                        custom_data: src[s.last].custom_data.clone(),
                    },
                ));
                stats.collapsed += 1;
                stats.dropped += s.events - 2;
            } else {
                out.push((s.start_time, src[s.original].clone()));
                stats.dropped += s.events - 1;
            }
        }
        s.start(e, t, i);
    }
    for s in streaks.iter().filter(|s| s.active) {
        out.push((s.start_time, src[s.original].clone()));
        stats.dropped += s.events - 1;
    }
    // InsertBeatmapEventDataInOrder: after the items of an equal time (a stable sort)
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    map.basic_events = out.into_iter().map(|(_, e)| e).collect();
    stats.basic_after = map.basic_events.len();
    stats
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(beat: f32, event_type: i32, value: i32) -> BasicEvent {
        BasicEvent {
            beat,
            event_type,
            value,
            float_value: 1.0,
            custom_data: None,
        }
    }

    fn map(events: Vec<BasicEvent>) -> (Beatmap, BpmTimeline) {
        let mut m = Beatmap::parse(
            br#"{"_version":"2.2.0","_notes":[],"_obstacles":[],"_events":[]}"#,
            None,
            None,
        )
        .unwrap();
        m.basic_events = events;
        let tl = BpmTimeline::new(&m, 60.0);
        (m, tl)
    }

    fn values(m: &Beatmap) -> Vec<(f32, i32, i32)> {
        m.basic_events
            .iter()
            .map(|e| (e.beat, e.event_type, e.value))
            .collect()
    }

    #[test]
    fn strobe_streak_collapses_to_start_and_end() {
        let mut ev_list = Vec::new();
        for k in 0..10 {
            ev_list.push(ev(1.0 + k as f32 * 0.05, 1, if k % 2 == 0 { 2 } else { 6 }));
        }
        ev_list.push(ev(3.0, 1, 0));
        let (mut m, tl) = map(ev_list);
        let st = apply(&mut m, &tl, (false, false));
        assert_eq!(values(&m), vec![(1.0, 1, 1), (1.45, 1, 5), (3.0, 1, 0)]);
        assert_eq!(st.collapsed, 1);
        assert_eq!(st.dropped, 8);
    }

    #[test]
    fn streak_ending_off_or_flash_fade_ends_with_flash_and_fade() {
        let (mut m, tl) = map(vec![
            ev(1.0, 0, 5),
            ev(1.05, 0, 0),
            ev(1.1, 0, 1),
            ev(1.15, 0, 3),
            ev(2.0, 0, 1),
        ]);
        apply(&mut m, &tl, (false, false));
        assert_eq!(values(&m), vec![(1.0, 0, 5), (1.15, 0, 3), (2.0, 0, 1)]);
        let (mut m, tl) = map(vec![
            ev(1.0, 2, 0),
            ev(1.05, 2, 10),
            ev(1.1, 2, 0),
            ev(2.0, 2, 1),
        ]);
        apply(&mut m, &tl, (false, false));
        assert_eq!(values(&m), vec![(1.0, 2, 9), (1.1, 2, 3), (2.0, 2, 1)]);
    }

    #[test]
    fn single_moment_streak_and_fades_pass() {
        let (mut m, tl) = map(vec![
            ev(1.0, 3, 1),
            ev(1.0, 3, 2),
            ev(1.02, 3, 4),
            ev(2.0, 3, 0),
        ]);
        let st = apply(&mut m, &tl, (false, false));
        assert_eq!(values(&m), vec![(1.0, 3, 1), (1.02, 3, 4), (2.0, 3, 0)]);
        assert_eq!(st.collapsed, 0);
        assert_eq!(st.dropped, 1);
    }

    #[test]
    fn other_types_pass_and_kaleidoscope_drops_event_9() {
        let (mut m, tl) = map(vec![
            ev(1.0, 5, 1),
            ev(1.01, 8, 0),
            ev(1.02, 9, 0),
            ev(1.03, 12, 3),
            ev(1.04, 14, 1),
        ]);
        let st = apply(&mut m, &tl, intensity_reduction("KaleidoscopeEnvironment"));
        assert_eq!(
            values(&m),
            vec![(1.0, 5, 1), (1.01, 8, 0), (1.03, 12, 3), (1.04, 14, 1)]
        );
        assert_eq!(st.removed_ring_events, 1);
        let (mut m, tl) = map(vec![ev(1.02, 9, 0)]);
        apply(&mut m, &tl, intensity_reduction("WeaveEnvironment"));
        assert_eq!(m.basic_events.len(), 1);
    }

    #[test]
    fn new_events_take_the_closing_events_float_value() {
        let mut list = vec![ev(1.0, 4, 1), ev(1.05, 4, 5)];
        list.push(BasicEvent {
            beat: 3.0,
            event_type: 4,
            value: 1,
            float_value: 0.25,
            custom_data: None,
        });
        let (mut m, tl) = map(list);
        apply(&mut m, &tl, (false, false));
        let fv: Vec<f32> = m.basic_events.iter().map(|e| e.float_value).collect();
        assert_eq!(fv, vec![0.25, 0.25, 0.25]);
    }

    #[test]
    fn new_events_take_their_streak_events_custom_data() {
        let cd = |s: &str| Some(serde_json::value::RawValue::from_string(s.to_string()).unwrap());
        let with = |beat: f32, value: i32, data: &str| BasicEvent {
            beat,
            event_type: 1,
            value,
            float_value: 1.0,
            custom_data: cd(data),
        };
        let list = vec![
            with(1.0, 5, r#"{"_color":[0.9,0,0.3,2],"_lightID":[1,2]}"#),
            with(1.05, 5, r#"{"_color":[0.9,0,0.3,2],"_lightID":[15,16]}"#),
            with(1.1, 5, r#"{"_color":[0.9,0,0.3,2],"_lightID":[29,30]}"#),
            with(3.0, 5, r#"{"_color":[0.1,0.54,0.68,2],"_lightID":[1,2]}"#),
        ];
        let (mut m, tl) = map(list);
        apply(&mut m, &tl, (false, false));
        let data: Vec<Option<&str>> = m
            .basic_events
            .iter()
            .map(|e| e.custom_data.as_deref().map(|r| r.get()))
            .collect();
        assert_eq!(
            data,
            vec![
                Some(r#"{"_color":[0.9,0,0.3,2],"_lightID":[1,2]}"#),
                Some(r#"{"_color":[0.9,0,0.3,2],"_lightID":[29,30]}"#),
                Some(r#"{"_color":[0.1,0.54,0.68,2],"_lightID":[1,2]}"#),
            ]
        );
    }
}
