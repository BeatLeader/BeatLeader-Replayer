use serde::Deserialize;

use super::*;

/// Map-level customData, read in the main pass (Noodle maps keep most of their megabytes here). Custom events are
/// typed on the way, Noodle's fake arrays are typed by the v3 normalization only, the rest stays raw.
#[derive(Default)]
pub(super) struct MapCustomData {
    rest: CustomData,
    custom_events: Vec<CustomEventItem>,
    /// Apart, so the other version's key goes back to the raw members.
    v2_custom_events: Vec<CustomEventItem>,
    fakes: Vec<(String, RawJson)>,
}

const FAKE_ARRAYS: [&str; 4] = [
    "fakeColorNotes",
    "fakeBombNotes",
    "fakeObstacles",
    "fakeBurstSliders",
];

impl<'de> Deserialize<'de> for MapCustomData {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = MapCustomData;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a customData object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = MapCustomData::default();
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "customEvents" => out.custom_events.extend(
                            map.next_value::<Option<Vec<CustomEventItem>>>()?
                                .unwrap_or_default(),
                        ),
                        "_customEvents" => out.v2_custom_events.extend(
                            map.next_value::<Option<Vec<CustomEventItem>>>()?
                                .unwrap_or_default(),
                        ),
                        k if FAKE_ARRAYS.contains(&k) => {
                            let raw = map.next_value::<RawJson>()?;
                            out.fakes.push((key, raw));
                        }
                        _ => {
                            let raw = map.next_value::<RawJson>()?;
                            out.rest.entries.push((key, raw));
                        }
                    }
                }
                Ok(out)
            }
            // CustomJSONData's ReadToDictionary skips a customData that is not an object.
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(MapCustomData::default())
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(MapCustomData::default())
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(MapCustomData::default())
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(MapCustomData::default())
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(MapCustomData::default())
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(MapCustomData::default())
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(MapCustomData::default())
            }
        }
        d.deserialize_any(V)
    }
}

impl MapCustomData {
    /// (raw members, this version's custom events, fake arrays). The game ignores the other version's custom events
    /// key: it goes back into the raw members, re-encoded.
    pub(super) fn into_parts(
        self,
        v2: bool,
    ) -> (CustomData, Vec<CustomEvent>, Vec<(String, RawJson)>) {
        let mut rest = self.rest;
        let (events, other) = if v2 {
            (self.v2_custom_events, self.custom_events)
        } else {
            (self.custom_events, self.v2_custom_events)
        };
        let mut custom_events: Vec<CustomEvent> = events
            .into_iter()
            .map(|e| {
                if v2 {
                    CustomEvent {
                        beat: e.v2_time,
                        kind: e.v2_type,
                        data: e.v2_data,
                    }
                } else {
                    CustomEvent {
                        beat: e.beat,
                        kind: e.kind,
                        data: e.data,
                    }
                }
            })
            .collect();
        stable_sort_by_beat(&mut custom_events, |e| e.beat);
        if !other.is_empty() {
            let raw_data = |d: Option<RawJson>| {
                d.and_then(|d| serde_json::from_str(d.get()).ok())
                    .unwrap_or(serde_json::Value::Null)
            };
            let values: Vec<serde_json::Value> = other
                .into_iter()
                .map(|e| {
                    let mut members = serde_json::Map::new();
                    if v2 {
                        members.insert("b".into(), e.beat.into());
                        members.insert("t".into(), e.kind.into());
                        members.insert("d".into(), raw_data(e.data));
                    } else {
                        members.insert("_time".into(), e.v2_time.into());
                        members.insert("_type".into(), e.v2_type.into());
                        members.insert("_data".into(), raw_data(e.v2_data));
                    }
                    serde_json::Value::Object(members)
                })
                .collect();
            if let Ok(raw) = serde_json::value::to_raw_value(&values) {
                let key = if v2 { "customEvents" } else { "_customEvents" };
                rest.entries.push((key.to_owned(), raw));
            }
        }
        (rest, custom_events, self.fakes)
    }
}
