//! The map's own editor bookmarks (a name and a colour per beat), for the map viewer's timeline:
//! - v2 `_customData._bookmarks: [{_time, _name, _color?}]` (MMA2 writes no colour; ChroMapper's `_color` is RGBA 0..1);
//! - v3 `customData.bookmarks: [{b, n, c}]` (ChroMapper; `c` RGB or RGBA 0..1), with
//!   `customData.bookmarksUseOfficialBpmEvents: true` on every current save;
//! - v4: the same list in the beatmap's (or the lightshow's) `customData`.
//!
//! Entries are read in any spelling (`b` / `_time` / `beat`, ...): an editor's spelling does not follow the file version.
//! A bookmark's beat is on the map's BPM timeline, except in a v3 / v4 list saved before ChroMapper switched to the
//! official BPM events (no `bookmarksUseOfficialBpmEvents`): those beats are at the info's constant BPM.

use bsr_format::json::CustomData;
use bsr_format::{Beatmap, BpmTimeline, MapVersion};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Bookmark {
    /// The JSON beat on the map's timeline.
    pub beat: f32,
    pub time: f32,
    pub name: String,
    /// RGBA 0..1 (alpha 1 when the file gives three components).
    pub color: Option<[f32; 4]>,
}

/// The difficulty's bookmarks in time order (stable for equal times).
pub fn bookmarks(beatmap: &Beatmap, timeline: &BpmTimeline, info_bpm: f32) -> Vec<Bookmark> {
    let mut out = Vec::new();
    for data in [&beatmap.custom_data, &beatmap.lightshow_custom_data] {
        let official = flag(data, "bookmarksUseOfficialBpmEvents");
        for key in ["bookmarks", "_bookmarks"] {
            let Some(list) = data.get(key).and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok()) else { continue };
            let Some(list) = list.as_array() else { continue };
            // a v3 / v4 list without the flag was saved at the info's constant BPM
            let constant_bpm = beatmap.version != MapVersion::V2 && key == "bookmarks" && official != Some(true) && info_bpm > 0.0;
            for entry in list {
                let Some(mut beat) = number(entry, &["b", "_time", "beat", "time"]) else { continue };
                if constant_bpm {
                    beat = timeline.time_to_beat(beat * 60.0 / info_bpm);
                }
                let name = ["n", "_name", "name"].iter().find_map(|k| entry.get(*k)).and_then(Value::as_str).unwrap_or("").trim().to_owned();
                let color = ["c", "_color", "color"].iter().find_map(|k| entry.get(*k)).and_then(color);
                out.push(Bookmark { beat, time: timeline.beat_to_time(beat), name, color });
            }
        }
    }
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    // (a list copied into both files of a v4 map: once)
    out.dedup_by(|a, b| a.beat == b.beat && a.name == b.name);
    out
}

fn flag(data: &CustomData, key: &str) -> Option<bool> {
    data.get(key).and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok()).and_then(|v| v.as_bool())
}

fn number(entry: &Value, keys: &[&str]) -> Option<f32> {
    keys.iter().find_map(|k| entry.get(*k)).and_then(Value::as_f64).map(|v| v as f32).filter(|v| v.is_finite())
}

/// [r, g, b] / [r, g, b, a] in 0..1; components above 1 in a 0..255 list are scaled down.
fn color(v: &Value) -> Option<[f32; 4]> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    let mut c = [1.0f32; 4];
    for (i, x) in a.iter().take(4).enumerate() {
        c[i] = x.as_f64()? as f32;
    }
    if c[..3].iter().any(|&x| x > 1.0) {
        for x in &mut c[..3] {
            *x /= 255.0;
        }
        if a.len() > 3 && c[3] > 1.0 {
            c[3] /= 255.0;
        }
    }
    Some(c.map(|x| x.clamp(0.0, 1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Beatmap {
        Beatmap::parse(json.as_bytes(), None, None).expect("beatmap")
    }

    fn marks(json: &str, bpm: f32) -> Vec<Bookmark> {
        let map = parse(json);
        let timeline = BpmTimeline::new(&map, bpm);
        bookmarks(&map, &timeline, bpm)
    }

    #[test]
    fn v2_mma2_and_chromapper() {
        // MMA2: no colour; ChroMapper v2: _color RGBA
        let m = marks(r#"{"_version":"2.2.0","_notes":[],"_obstacles":[],"_events":[],"_customData":{"_bookmarks":[{"_time":36,"_name":"a1"},{"_time":4,"_name":"i"},{"_time":8,"_name":"cm","_color":[1,0.5,0.25,1]}]}}"#, 120.0);
        assert_eq!(m.len(), 3);
        assert_eq!((m[0].beat, m[0].time, m[0].name.as_str(), m[0].color), (4.0, 2.0, "i", None));
        assert_eq!(m[1].color, Some([1.0, 0.5, 0.25, 1.0]));
        assert_eq!((m[2].beat, m[2].time), (36.0, 18.0));
    }

    #[test]
    fn v2_on_the_bpm_timeline() {
        // v2 BPM change (event type 100) to 60 at beat 8: beat 10 = 4 s + 2 s
        let m = marks(r#"{"_version":"2.6.0","_notes":[],"_obstacles":[],"_events":[{"_time":8,"_type":100,"_value":0,"_floatValue":60}],"_customData":{"_bookmarks":[{"_time":10,"_name":"x"}]}}"#, 120.0);
        assert_eq!((m[0].beat, m[0].time), (10.0, 6.0));
    }

    #[test]
    fn v3_chromapper() {
        // a current save (the flag on): JSON beats through the bpmEvents; colours with and without alpha
        let m = marks(r#"{"version":"3.3.0","bpmEvents":[{"b":0,"m":120},{"b":8,"m":60}],"colorNotes":[],"customData":{"bookmarks":[{"b":10,"n":"sabi","c":[1,0.25,0.257,1]},{"b":4,"n":"into","c":[0.25,0.36,1]}],"bookmarksUseOfficialBpmEvents":true}}"#, 100.0);
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].beat, m[0].time, m[0].name.as_str()), (4.0, 2.0, "into"));
        assert_eq!(m[0].color, Some([0.25, 0.36, 1.0, 1.0]));
        assert_eq!((m[1].beat, m[1].time), (10.0, 6.0));
    }

    #[test]
    fn v3_before_official_bpm_events() {
        // no flag: beats at the info's constant BPM (120: beat 10 = 5 s), placed back on the timeline (beat 9 there)
        let m = marks(r#"{"version":"3.2.0","bpmEvents":[{"b":0,"m":120},{"b":8,"m":60}],"colorNotes":[],"customData":{"bookmarks":[{"b":10,"n":"old"}]}}"#, 120.0);
        assert_eq!((m[0].time, m[0].beat), (5.0, 9.0));
        // without BPM changes both readings agree
        let m = marks(r#"{"version":"3.2.0","colorNotes":[],"customData":{"bookmarks":[{"b":10,"n":"old"}]}}"#, 120.0);
        assert_eq!((m[0].time, m[0].beat), (5.0, 10.0));
    }

    #[test]
    fn v4_beatmap_custom_data() {
        let m = marks(r#"{"version":"4.0.0","colorNotes":[],"colorNotesData":[],"customData":{"bookmarks":[{"b":2,"n":"v4","c":[0,1,0,1]}],"bookmarksUseOfficialBpmEvents":true}}"#, 60.0);
        assert_eq!((m[0].beat, m[0].time, m[0].name.as_str(), m[0].color), (2.0, 2.0, "v4", Some([0.0, 1.0, 0.0, 1.0])));
    }

    #[test]
    fn odd_entries() {
        // 0..255 colours scaled, entries without a beat skipped, a non-list ignored, names trimmed
        let m = marks(r#"{"version":"3.3.0","colorNotes":[],"customData":{"bookmarks":[{"b":1,"n":" a ","c":[255,128,0]},{"n":"no beat"},{"b":"x"}],"bookmarksUseOfficialBpmEvents":true}}"#, 60.0);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].name, "a");
        let c = m[0].color.unwrap();
        assert!((c[1] - 128.0 / 255.0).abs() < 1e-6 && c[3] == 1.0);
        assert!(marks(r#"{"version":"3.3.0","colorNotes":[],"customData":{"bookmarks":{"b":1}}}"#, 60.0).is_empty());
        assert!(marks(r#"{"version":"3.3.0","colorNotes":[]}"#, 60.0).is_empty());
    }
}
