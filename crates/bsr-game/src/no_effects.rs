//! The "No effects" environment effects preset: a path of the beatmap loaders, not a transform of the loaded events.
//!
//! - Every level reads the environment's EnvironmentInfoSO.defaultLightshowAsset; under NoEffects a v4 difficulty's own
//!   lightshow file is not read at all, and no light event conversion runs.
//! - v2 / v3: no basic event, color boost, keyword or event box group is converted (BPM and lane rotations stay); then
//!   the default lightshow when there is one, else DefaultEnvironmentEventsFactory.InsertDefaultEvents. (The game's v2
//!   IL would insert the default events for every v2 level; CustomJSONData's FixV2_6_0AndEarlierDefaultEnvironmentEvents
//!   limits it to this case, as the game shows.)
//! - v4: the default lightshow, else the default events.
//! - InsertDefaultEvents: (0 s, Event0, 1, 1) and (0 s, Event4, 1, 1): back lasers and center lights in the first color.
//! - The default lightshow's beats convert on the level's own BPM timeline.
//!
//! Custom events and the map's customData (Chroma's environment enhancement) are not light show events and stay.
//! Environments with a default lightshow: the 25 below (the TextAssets byte for byte; through 1.46).

use bsr_format::beatmap::BasicEvent;
use bsr_format::LoadedMap;

/// EnvironmentInfoSO._defaultLightshowAsset by _serializedName.
const DEFAULT_LIGHTSHOWS: &[(&str, &[u8])] = &[
    ("BritneyEnvironment", include_bytes!("../data/default_lightshows/BritneyEnvironment.json")),
    ("ColdplayEnvironment", include_bytes!("../data/default_lightshows/ColdplayEnvironment.json")),
    ("ColliderEnvironment", include_bytes!("../data/default_lightshows/ColliderEnvironment.json")),
    ("DaftPunkEnvironment", include_bytes!("../data/default_lightshows/DaftPunkEnvironment.json")),
    ("Dragons2Environment", include_bytes!("../data/default_lightshows/Dragons2Environment.json")),
    ("EDMEnvironment", include_bytes!("../data/default_lightshows/EDMEnvironment.json")),
    ("GridEnvironment", include_bytes!("../data/default_lightshows/GridEnvironment.json")),
    ("Halloween2026Environment", include_bytes!("../data/default_lightshows/Halloween2026Environment.json")),
    ("HipHopEnvironment", include_bytes!("../data/default_lightshows/HipHopEnvironment.json")),
    ("HipHopMixtape2Environment", include_bytes!("../data/default_lightshows/HipHopMixtape2Environment.json")),
    ("LatticeEnvironment", include_bytes!("../data/default_lightshows/LatticeEnvironment.json")),
    ("LinkinPark2Environment", include_bytes!("../data/default_lightshows/LinkinPark2Environment.json")),
    ("LizzoEnvironment", include_bytes!("../data/default_lightshows/LizzoEnvironment.json")),
    ("MetallicaEnvironment", include_bytes!("../data/default_lightshows/MetallicaEnvironment.json")),
    ("Monstercat2Environment", include_bytes!("../data/default_lightshows/Monstercat2Environment.json")),
    ("Panic2Environment", include_bytes!("../data/default_lightshows/Panic2Environment.json")),
    ("PrismEnvironment", include_bytes!("../data/default_lightshows/PrismEnvironment.json")),
    ("ProdigyEnvironment", include_bytes!("../data/default_lightshows/ProdigyEnvironment.json")),
    ("PyroEnvironment", include_bytes!("../data/default_lightshows/PyroEnvironment.json")),
    ("QueenEnvironment", include_bytes!("../data/default_lightshows/QueenEnvironment.json")),
    ("RockMixtapeEnvironment", include_bytes!("../data/default_lightshows/RockMixtapeEnvironment.json")),
    ("TheRollingStonesEnvironment", include_bytes!("../data/default_lightshows/TheRollingStonesEnvironment.json")),
    ("TheSecondEnvironment", include_bytes!("../data/default_lightshows/TheSecondEnvironment.json")),
    ("TheWeekndEnvironment", include_bytes!("../data/default_lightshows/TheWeekndEnvironment.json")),
    ("WeaveEnvironment", include_bytes!("../data/default_lightshows/WeaveEnvironment.json")),
];

pub fn default_lightshow(environment: &str) -> Option<&'static [u8]> {
    DEFAULT_LIGHTSHOWS.iter().find(|(name, _)| *name == environment).map(|(_, data)| *data)
}

/// What the No effects light events are made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    DefaultLightshow,
    /// DefaultEnvironmentEventsFactory's two events.
    DefaultEvents,
}

/// A copy of `map` with all mapped lighting events stripped and no default lightshow inserted (`lights=none`).
pub fn lights_off(map: &LoadedMap) -> LoadedMap {
    let mut out = map.clone();
    let b = &mut out.beatmap;
    b.basic_events.clear();
    b.color_boost_events.clear();
    b.light_color_event_box_groups.clear();
    b.light_rotation_event_box_groups.clear();
    b.light_translation_event_box_groups.clear();
    b.fx_event_box_groups.clear();
    b.special_event_keywords.clear();
    b.use_normal_events_as_compatible_events = false;
    b.lightshow_custom_data = Default::default();
    out
}

/// A copy of `map` as the game loads it under No effects in the level's `environment`.
pub fn filtered(map: &LoadedMap, environment: &str) -> (LoadedMap, Source) {
    let mut out = lights_off(map);
    let b = &mut out.beatmap;
    let source = match default_lightshow(environment).map(|ls| b.load_lightshow(ls)) {
        Some(Ok(())) => Source::DefaultLightshow,
        // the TextAssets are the game's; a parse failure is a bug here (the test below loads every one)
        Some(Err(e)) => panic!("default lightshow of {environment}: {e:?}"),
        None => {
            for event_type in [0, 4] {
                b.basic_events.push(BasicEvent { beat: 0.0, event_type, value: 1, float_value: 1.0, custom_data: None });
            }
            Source::DefaultEvents
        }
    };
    (out, source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsr_format::beatmap::Beatmap;

    #[test]
    fn every_default_lightshow_loads() {
        for (name, data) in DEFAULT_LIGHTSHOWS {
            let mut m = Beatmap::parse(br#"{"version":"3.3.0"}"#, None, None).unwrap();
            m.load_lightshow(data).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            let groups = m.light_color_event_box_groups.len() + m.light_rotation_event_box_groups.len() + m.light_translation_event_box_groups.len() + m.fx_event_box_groups.len();
            assert!(groups > 0, "{name}: no event box groups");
        }
        // Queen: an Event0-type basic event of value 5 and an Event40 (keyword) one, 80 groups
        let mut m = Beatmap::parse(br#"{"version":"3.3.0"}"#, None, None).unwrap();
        m.load_lightshow(default_lightshow("QueenEnvironment").unwrap()).unwrap();
        let basic: Vec<(f32, i32, i32, f32)> = m.basic_events.iter().map(|e| (e.beat, e.event_type, e.value, e.float_value)).collect();
        assert_eq!(basic, vec![(0.0, 0, 5, 1.0), (0.0, 40, 0, 0.0)]);
        let groups = m.light_color_event_box_groups.len() + m.light_rotation_event_box_groups.len() + m.light_translation_event_box_groups.len() + m.fx_event_box_groups.len();
        assert_eq!(groups, 80);
        assert!(default_lightshow("BigMirrorEnvironment").is_none());
    }
}
