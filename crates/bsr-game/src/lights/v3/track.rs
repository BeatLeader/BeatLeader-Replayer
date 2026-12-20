use super::super::clock::BoostTimeline;
use super::super::scheme::{Color, ColorScheme};
use super::{
    expand_color, expand_fx, expand_rotation, expand_translation, find_active, fx_at, rotation_at,
    translation_at, ColorTimeline, FxEv, GroupDef, RotEv, TransEv,
};
use bsr_format::beatmap::Beatmap;
use bsr_format::BpmTimeline;

/// The active event's color slot and brightness, the slot it fades to and how far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorState {
    pub slot: i32,
    pub brightness: f32,
    pub to_slot: i32,
    pub mix: f32,
    pub strobe: i32,
}

pub struct GroupTrack {
    pub count: i32,
    timeline: BpmTimeline,
    boost: BoostTimeline,
    colors: Vec<ColorTimeline>,
    rotation: [Vec<Vec<RotEv>>; 3],
    translation: [Vec<Vec<TransEv>>; 3],
    fx: Vec<Vec<FxEv>>,
}

fn per_element<T: Clone>(n: usize) -> Vec<Vec<T>> {
    vec![Vec::new(); n]
}

impl GroupTrack {
    /// `map` holds the group's event box groups (other groups are ignored), its BPM and color boost events.
    pub fn new(map: &Beatmap, info_bpm: f32, group_id: i32, count: i32) -> GroupTrack {
        let timeline = BpmTimeline::new(map, info_bpm);
        let defs = [GroupDef {
            group_id,
            start_light_id: 0,
            count,
            white: None,
            ignore_effect_manager: false,
        }];
        let n = count.max(0) as usize;
        let mut colors = expand_color(map, &timeline, &defs);
        colors.retain(|c| (0..count).contains(&c.light_id));
        colors.sort_by_key(|c| c.light_id);
        let mut rotation = [per_element(n), per_element(n), per_element(n)];
        for ((_, axis, element), list) in expand_rotation(map, &timeline, &defs) {
            if (0..3).contains(&axis) && (0..count).contains(&element) {
                rotation[axis as usize][element as usize] = list;
            }
        }
        let mut translation = [per_element(n), per_element(n), per_element(n)];
        for ((_, axis, element), list) in expand_translation(map, &timeline, &defs) {
            if (0..3).contains(&axis) && (0..count).contains(&element) {
                translation[axis as usize][element as usize] = list;
            }
        }
        let mut fx = per_element(n);
        for ((_, element), list) in expand_fx(map, &timeline, &defs) {
            if (0..count).contains(&element) {
                fx[element as usize] = list;
            }
        }
        let boost = BoostTimeline::new(
            map.color_boost_events
                .iter()
                .map(|e| (timeline.beat_to_time(e.beat), e.boost))
                .collect(),
        );
        GroupTrack {
            count,
            timeline,
            boost,
            colors,
            rotation,
            translation,
            fx,
        }
    }

    pub fn time(&self, beat: f32) -> f32 {
        self.timeline.beat_to_time(beat)
    }

    pub fn has_color(&self) -> bool {
        self.colors.iter().any(|c| !c.events.is_empty())
    }

    pub fn has_rotation(&self, axis: usize) -> bool {
        self.rotation[axis].iter().any(|l| !l.is_empty())
    }

    pub fn has_translation(&self, axis: usize) -> bool {
        self.translation[axis].iter().any(|l| !l.is_empty())
    }

    pub fn has_fx(&self) -> bool {
        self.fx.iter().any(|l| !l.is_empty())
    }

    /// LightColorGroupEffect's color (alpha = brightness), boost and strobe included.
    pub fn color(
        &self,
        element: i32,
        time: f32,
        scheme: &ColorScheme,
        cursor: &mut usize,
    ) -> Color {
        match self.colors.get(element as usize) {
            Some(c) => c.sample(time, scheme, &self.boost, cursor).0,
            None => [0.0; 4],
        }
    }

    /// None before the element's first color event (the light is off).
    pub fn color_state(&self, element: i32, time: f32) -> Option<ColorState> {
        let events = &self.colors.get(element as usize)?.events;
        let i = find_active(events, |e| e.t, time, &mut 0)?;
        let e = &events[i];
        let next = events.get(i + 1).filter(|n| n.ease != -1);
        let (to_slot, to_bri, mix) = match next {
            Some(n) if n.t > e.t => (
                n.slot,
                n.brightness,
                ((time - e.t) / (n.t - e.t)).clamp(0.0, 1.0),
            ),
            _ => (e.slot, e.brightness, 0.0),
        };
        Some(ColorState {
            slot: e.slot as i32,
            brightness: e.brightness + (to_bri - e.brightness) * mix,
            to_slot: to_slot as i32,
            mix,
            strobe: e.strobe_freq,
        })
    }

    /// LightRotationGroupEffect's angle in degrees.
    pub fn rotation(&self, axis: usize, element: i32, time: f32, cursor: &mut usize) -> f32 {
        self.rotation
            .get(axis)
            .and_then(|a| a.get(element as usize))
            .map_or(0.0, |l| rotation_at(l, time, cursor))
    }

    /// LightTranslationGroupEffect in event units: translation + distribution, as with limits -1..1.
    pub fn translation(&self, axis: usize, element: i32, time: f32, cursor: &mut usize) -> f32 {
        self.translation
            .get(axis)
            .and_then(|a| a.get(element as usize))
            .map_or(0.0, |l| {
                translation_at(l, time, [-1.0, 1.0], [-1.0, 1.0], false, cursor)
            })
    }

    /// FloatFxGroupEffect's value.
    pub fn fx(&self, element: i32, time: f32, cursor: &mut usize) -> f32 {
        self.fx
            .get(element as usize)
            .map_or(0.0, |l| fx_at(l, time, cursor))
    }
}
