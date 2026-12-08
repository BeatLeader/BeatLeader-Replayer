use super::*;
use crate::replay::ReplayTrack;

fn map(json: &str) -> Beatmap {
    Beatmap::parse(json.as_bytes(), None, None).unwrap()
}

fn replay() -> ReplayTrack {
    ReplayTrack::default()
}

#[test]
fn animate_track_holds_repeats_and_nulls() {
    let m = map(r#"{"version":"3.2.0","colorNotes":[],"customData":{
                "pointDefinitions":{"up":[[0,0,0,0],[0,10,0,1]]},
                "customEvents":[
                  {"b":2,"t":"AnimateTrack","d":{"track":"a","duration":2,"position":"up","repeat":1}},
                  {"b":10,"t":"AnimateTrack","d":{"track":"a","position":"missing"}},
                  {"b":12,"t":"AnimateTrack","d":{"track":["a","b"],"dissolve":[[0,0],[1,1]],"duration":1,"easing":"easeInQuad"}}
                ]}}"#);
    let tl = BpmTimeline::new(&m, 60.0);
    let h = Heck::new(&m, &tl);
    let a = h.track_ids["a"];
    let b = h.track_ids["b"];
    let mut f = TrackFrame::default();
    let r = replay();
    let inputs = ProviderInputs::default();
    let mut at = |t: f32, track: u32, p: Prop| {
        h.evaluate(t, &r, &inputs, &mut f);
        h.prop(&f, track, p)
    };
    assert_eq!(at(1.0, a, Prop::Position), PropState::Unset);
    assert_eq!(
        at(3.0, a, Prop::Position),
        PropState::Value(PValue::V3(Vec3::new(0.0, 5.0, 0.0)))
    );
    assert_eq!(
        at(5.0, a, Prop::Position),
        PropState::Value(PValue::V3(Vec3::new(0.0, 5.0, 0.0)))
    );
    assert_eq!(
        at(8.0, a, Prop::Position),
        PropState::Value(PValue::V3(Vec3::new(0.0, 10.0, 0.0)))
    );
    assert_eq!(at(11.0, a, Prop::Position), PropState::Null);
    assert_eq!(
        at(12.5, b, Prop::Dissolve),
        PropState::Value(PValue::F(0.25))
    );
    assert_eq!(
        at(12.5, a, Prop::Dissolve),
        PropState::Value(PValue::F(0.25))
    );
    assert_eq!(
        at(3.0, a, Prop::Position),
        PropState::Value(PValue::V3(Vec3::new(0.0, 5.0, 0.0)))
    );
}

#[test]
fn v2_aliases_and_paths_crossfade() {
    let m = map(r#"{"_version":"2.2.0","_notes":[],"_customData":{
                "_customEvents":[
                  {"_time":0,"_type":"AnimateTrack","_data":{"_track":"t","_position":[[1,2,3,0]]}},
                  {"_time":0,"_type":"AssignPathAnimation","_data":{"_track":"t","_dissolve":[[0,0],[1,1]]}},
                  {"_time":4,"_type":"AssignPathAnimation","_data":{"_track":"t","_dissolve":[[1,0],[1,1]],"_duration":2,"_easing":"easeLinear"}}
                ]}}"#);
    let tl = BpmTimeline::new(&m, 60.0);
    let h = Heck::new(&m, &tl);
    let t = h.track_ids["t"];
    let mut f = TrackFrame::default();
    let r = replay();
    h.evaluate(1.0, &r, &ProviderInputs::default(), &mut f);
    // `_position` drives both Heck's position and Noodle's offsetPosition
    assert_eq!(
        h.value(&f, t, Prop::Position),
        Some(PValue::V3(Vec3::new(1.0, 2.0, 3.0)))
    );
    assert_eq!(
        h.value(&f, t, Prop::OffsetPosition),
        Some(PValue::V3(Vec3::new(1.0, 2.0, 3.0)))
    );
    assert_eq!(h.path(&f, t, PathProp::Dissolve, 0.5), Some(PValue::F(0.5)));
    h.evaluate(5.0, &r, &ProviderInputs::default(), &mut f);
    assert_eq!(
        h.path(&f, t, PathProp::Dissolve, 0.5),
        Some(PValue::F(0.75))
    );
    h.evaluate(7.0, &r, &ProviderInputs::default(), &mut f);
    assert_eq!(h.path(&f, t, PathProp::Dissolve, 0.5), Some(PValue::F(1.0)));
}

#[test]
fn malformed_list_drops_the_event() {
    let m = map(
        r#"{"version":"3.0.0","colorNotes":[],"customData":{"customEvents":[
                {"b":0,"t":"AnimateTrack","d":{"track":"x","position":[[0,0,0]],"dissolve":[[1,0]]}}]}}"#,
    );
    let tl = BpmTimeline::new(&m, 60.0);
    let h = Heck::new(&m, &tl);
    assert_eq!(h.malformed_events, 1);
    assert!(h.slots.is_empty());
}

#[test]
fn overshooting_path_crossfade_is_unclamped() {
    let m = map(
        r#"{"version":"3.0.0","colorNotes":[],"customData":{"customEvents":[
                {"b":0,"t":"AssignPathAnimation","d":{"track":"x","scale":[0,0,0]}},
                {"b":1,"t":"AssignPathAnimation","d":{"track":"x","scale":[1,1,1],"duration":1,"easing":"easeOutBack"}}]}}"#,
    );
    let tl = BpmTimeline::new(&m, 60.0);
    let h = Heck::new(&m, &tl);
    let x = h.track_ids["x"];
    let mut f = TrackFrame::default();
    h.evaluate(1.5, &replay(), &ProviderInputs::default(), &mut f);
    let v = h.path(&f, x, PathProp::Scale, 0.0).unwrap().v3();
    assert!((v.x - 1.375).abs() < 1e-5, "{v}");
}
