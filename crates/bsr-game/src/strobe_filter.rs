//! The "Strobe filter" environment effects preset: BeatmapDataStrobeFilterTransform, a transform of the loaded beatmap,
//! so every consumer of its events (the light show, Chroma, the particle event effects) sees the filtered events.
//!
//! - Every v3 / v4 light color event loses its strobe (DisableStrobe: strobeBeatFrequency 0).
//! - With the environment's EnvironmentIntensityReductionOptions, events 9 (compressExpand) / 8 (rotateRings) go.
//! - Basic events other than types 0-4, and 0-4 events with a fade value (4, 8, 12), pass unchanged.
//! - Per type 0-4, a streak takes every next event less than 0.1 s (kMaxSecondsToConsiderStrobe) after its last one.
//!   When a later event ends it, a streak of one moment (Mathf.Approximately) puts back its first event; a longer one
//!   becomes an "on" event of its first colored event's color at the start and, at the last switch, "on" of the last
//!   event's color if that one was on, else its flash-and-fade-to-black. Both take the float value of the event that
//!   ended the streak (the game's argument), and the customData of the streak's first / last events. CustomJSONData's
//!   StrobeFilterCustomify gives both the closing event's customData: a mod bug, the intended behaviour is kept here.
//! - A streak still open at the end puts back only its first event.
//! - "on" = value != 0 and not a flash-and-fade value (3 / 7 / 11 / -1).
//!
//! The new events keep the beats of the streak's first / last events. InsertBeatmapEventDataInOrder places an event
//! after the items of an equal time: the output keeps (time, insertion) order.

use bsr_format::beatmap::{BasicEvent, Beatmap};
use bsr_format::BpmTimeline;

/// EnvironmentEffectsFilterPreset (plus `Off` for all lights dark).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EffectsFilter {
    #[default]
    AllEffects,
    StrobeFilter,
    /// Beat Saber's static lights (default lightshow or Event0/Event4).
    NoEffects,
    /// All mapped environment lights off.
    Off,
}

/// The map the light show runs on under `preset` in `environment`: None for All effects (the map itself), the strobe
/// filter's transform, the No effects load ([`crate::no_effects::filtered`]), or all light events stripped.
pub fn light_map(map: &bsr_format::LoadedMap, environment: &str, preset: EffectsFilter) -> Option<bsr_format::LoadedMap> {
    match preset {
        EffectsFilter::AllEffects => None,
        EffectsFilter::StrobeFilter => Some(filtered(map, environment).0),
        EffectsFilter::NoEffects => Some(crate::no_effects::filtered(map, environment).0),
        EffectsFilter::Off => Some(crate::no_effects::lights_off(map)),
    }
}

/// A copy of `map` with the strobe filter applied in the map's `environment`.
pub fn filtered(map: &bsr_format::LoadedMap, environment: &str) -> (bsr_format::LoadedMap, FilterStats) {
    let mut out = map.clone();
    let timeline = BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
    let stats = apply(&mut out.beatmap, &timeline, intensity_reduction(environment));
    (out, stats)
}

/// EnvironmentInfoSO._environmentIntensityReductionOptions: (compressExpand, rotateRings) RemoveWithStrobeFilter. Of the
/// game's EnvironmentInfoSOs (through 1.46) only Kaleidoscope removes compressExpand; none removes rotateRings.
pub fn intensity_reduction(environment: &str) -> (bool, bool) {
    (environment == "KaleidoscopeEnvironment", false)
}

/// What the transform changed (diagnostics / tests).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FilterStats {
    pub basic_before: usize,
    pub basic_after: usize,
    /// Streaks of more than one moment collapsed into their two events.
    pub collapsed: usize,
    /// Events of types 0-4 dropped inside streaks.
    pub dropped: usize,
    /// Events 8 / 9 removed by the environment's reduction options.
    pub removed_ring_events: usize,
    /// Light color events whose non-zero strobe frequency was cleared.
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
    /// Source indices of the streak's first and last events.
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

/// BeatmapEventDataLightsExtensions.GetLightColorTypeFromEventDataValue: 0 Color0, 1 Color1, 2 ColorW.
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

/// BeatmapDataStrobeFilterTransform.CreateTransformedData on `map` in place; `reduction` = [`intensity_reduction`] of the
/// map's environment.
pub fn apply(map: &mut Beatmap, timeline: &BpmTimeline, reduction: (bool, bool)) -> FilterStats {
    let mut stats = FilterStats { basic_before: map.basic_events.len(), ..Default::default() };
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
    let mut order: Vec<(f32, usize)> = src.iter().enumerate().map(|(i, e)| (timeline.beat_to_time(e.beat), i)).collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    // (time, event) in insertion order
    let mut out: Vec<(f32, BasicEvent)> = Vec::with_capacity(src.len());
    let mut streaks: [Streak; 5] = Default::default();
    for &(t, i) in &order {
        let e = &src[i];
        if (remove_compress_expand && e.event_type == 9) || (remove_rotate_rings && e.event_type == 8) {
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
                out.push((s.start_time, BasicEvent { beat: first_beat, event_type: e.event_type, value: on_value(s.start_color), float_value: e.float_value, custom_data: src[s.original].custom_data.clone() }));
                let end_value = if s.last_on { on_value(s.last_color) } else { flash_fade_value(s.last_color) };
                out.push((s.last_time, BasicEvent { beat: last_beat, event_type: e.event_type, value: end_value, float_value: e.float_value, custom_data: src[s.last].custom_data.clone() }));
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
        BasicEvent { beat, event_type, value, float_value: 1.0, custom_data: None }
    }

    fn map(events: Vec<BasicEvent>) -> (Beatmap, BpmTimeline) {
        let mut m = Beatmap::parse(br#"{"_version":"2.2.0","_notes":[],"_obstacles":[],"_events":[]}"#, None, None).unwrap();
        m.basic_events = events;
        // 60 BPM: a beat is a second
        let tl = BpmTimeline::new(&m, 60.0);
        (m, tl)
    }

    fn values(m: &Beatmap) -> Vec<(f32, i32, i32)> {
        m.basic_events.iter().map(|e| (e.beat, e.event_type, e.value)).collect()
    }

    #[test]
    fn strobe_streak_collapses_to_start_and_end() {
        // a red / blue strobe on type 1 at 20 Hz, then an event 1 s later
        let mut ev_list = Vec::new();
        for k in 0..10 {
            ev_list.push(ev(1.0 + k as f32 * 0.05, 1, if k % 2 == 0 { 2 } else { 6 }));
        }
        ev_list.push(ev(3.0, 1, 0));
        let (mut m, tl) = map(ev_list);
        let st = apply(&mut m, &tl, (false, false));
        // start: on of the first color (2 -> Color0 -> 1) at 1.0; end: the last (6, on, Color1) -> 5 at 1.45; the
        // closing event's streak stays open: its first event at the end
        assert_eq!(values(&m), vec![(1.0, 1, 1), (1.45, 1, 5), (3.0, 1, 0)]);
        assert_eq!(st.collapsed, 1);
        assert_eq!(st.dropped, 8);
    }

    #[test]
    fn streak_ending_off_or_flash_fade_ends_with_flash_and_fade() {
        let (mut m, tl) = map(vec![ev(1.0, 0, 5), ev(1.05, 0, 0), ev(1.1, 0, 1), ev(1.15, 0, 3), ev(2.0, 0, 1)]);
        apply(&mut m, &tl, (false, false));
        // first colored = 5 (Color1) -> 5; the last 3 (flash and fade, Color0) is not on -> 3
        assert_eq!(values(&m), vec![(1.0, 0, 5), (1.15, 0, 3), (2.0, 0, 1)]);
        // a streak starting off finds its color in the first colored event
        let (mut m, tl) = map(vec![ev(1.0, 2, 0), ev(1.05, 2, 10), ev(1.1, 2, 0), ev(2.0, 2, 1)]);
        apply(&mut m, &tl, (false, false));
        assert_eq!(values(&m), vec![(1.0, 2, 9), (1.1, 2, 3), (2.0, 2, 1)]);
    }

    #[test]
    fn single_moment_streak_and_fades_pass() {
        // two events at the same moment: a one-moment streak puts back only its first; a fade value passes untouched
        // and does not end or join the streak
        let (mut m, tl) = map(vec![ev(1.0, 3, 1), ev(1.0, 3, 2), ev(1.02, 3, 4), ev(2.0, 3, 0)]);
        let st = apply(&mut m, &tl, (false, false));
        assert_eq!(values(&m), vec![(1.0, 3, 1), (1.02, 3, 4), (2.0, 3, 0)]);
        assert_eq!(st.collapsed, 0);
        assert_eq!(st.dropped, 1);
    }

    #[test]
    fn other_types_pass_and_kaleidoscope_drops_event_9() {
        let (mut m, tl) = map(vec![ev(1.0, 5, 1), ev(1.01, 8, 0), ev(1.02, 9, 0), ev(1.03, 12, 3), ev(1.04, 14, 1)]);
        let st = apply(&mut m, &tl, intensity_reduction("KaleidoscopeEnvironment"));
        assert_eq!(values(&m), vec![(1.0, 5, 1), (1.01, 8, 0), (1.03, 12, 3), (1.04, 14, 1)]);
        assert_eq!(st.removed_ring_events, 1);
        let (mut m, tl) = map(vec![ev(1.02, 9, 0)]);
        apply(&mut m, &tl, intensity_reduction("WeaveEnvironment"));
        assert_eq!(m.basic_events.len(), 1);
    }

    #[test]
    fn new_events_take_the_closing_events_float_value() {
        let mut list = vec![ev(1.0, 4, 1), ev(1.05, 4, 5)];
        list.push(BasicEvent { beat: 3.0, event_type: 4, value: 1, float_value: 0.25, custom_data: None });
        let (mut m, tl) = map(list);
        apply(&mut m, &tl, (false, false));
        let fv: Vec<f32> = m.basic_events.iter().map(|e| e.float_value).collect();
        assert_eq!(fv, vec![0.25, 0.25, 0.25]);
    }

    #[test]
    fn new_events_take_their_streak_events_custom_data() {
        // FitBeat Chroma's case: a strobe across lightIDs 1-2 .. 29-30, then the next section's event on 1-2 in another
        // color; the start / end events keep the streak's own first / last customData, not the closing event's
        let cd = |s: &str| Some(serde_json::value::RawValue::from_string(s.to_string()).unwrap());
        let with = |beat: f32, value: i32, data: &str| BasicEvent { beat, event_type: 1, value, float_value: 1.0, custom_data: cd(data) };
        let list = vec![
            with(1.0, 5, r#"{"_color":[0.9,0,0.3,2],"_lightID":[1,2]}"#),
            with(1.05, 5, r#"{"_color":[0.9,0,0.3,2],"_lightID":[15,16]}"#),
            with(1.1, 5, r#"{"_color":[0.9,0,0.3,2],"_lightID":[29,30]}"#),
            with(3.0, 5, r#"{"_color":[0.1,0.54,0.68,2],"_lightID":[1,2]}"#),
        ];
        let (mut m, tl) = map(list);
        apply(&mut m, &tl, (false, false));
        let data: Vec<Option<&str>> = m.basic_events.iter().map(|e| e.custom_data.as_deref().map(|r| r.get())).collect();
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
