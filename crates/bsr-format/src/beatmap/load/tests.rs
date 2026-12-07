use super::v2::v2_before_2_5_0;
use super::*;

#[test]
fn version_compare() {
    assert!(v2_before_2_5_0(""));
    assert!(v2_before_2_5_0("2.0.0"));
    assert!(v2_before_2_5_0("2.2.0"));
    assert!(v2_before_2_5_0("2.5"));
    assert!(!v2_before_2_5_0("2.5.0"));
    assert!(!v2_before_2_5_0("2.6.0"));
}

#[test]
fn v2_events_split() {
    let json = br#"{"_version":"2.2.0","_notes":[{"_time":2,"_type":1,"_cutDirection":3},{"_time":1,"_type":3},{"_time":1.5,"_type":2}],
        "_obstacles":[{"_time":1,"_type":1,"_duration":2,"_width":1}],
        "_events":[{"_time":0,"_type":100,"_value":140},{"_time":1,"_type":5,"_value":1},{"_time":2,"_type":14,"_value":3},{"_time":3,"_type":1,"_value":1,"_floatValue":0.5}],
        "_customData":{"_customEvents":[{"_time":4,"_type":"AnimateTrack","_data":{"_track":"a"}}],"_environment":[]}}"#;
    let m = Beatmap::parse(json, None, None).unwrap();
    assert_eq!(m.version, MapVersion::V2);
    assert_eq!(m.notes.len(), 2);
    assert_eq!(m.notes[0].kind, NoteKind::Bomb);
    assert_eq!(m.notes[1].color, ColorType::B);
    assert_eq!((m.obstacles[0].line_layer, m.obstacles[0].height), (2, 3));
    assert_eq!(
        m.bpm_events,
        vec![BpmEvent {
            beat: 0.0,
            bpm: 140.0
        }]
    );
    assert_eq!(m.color_boost_events.len(), 1);
    assert_eq!(
        m.rotation_events,
        vec![RotationEvent {
            beat: 2.0,
            rotation: -15.0
        }]
    );
    assert_eq!(m.basic_events.len(), 2);
    // pre-2.5.0: every float value is 1
    assert_eq!(m.basic_events[1].float_value, 1.0);
    assert_eq!(m.custom_events.len(), 1);
    assert_eq!(m.custom_events[0].kind, "AnimateTrack");
    assert!(
        m.custom_data.get("_environment").is_some() && m.custom_data.get("_customEvents").is_none()
    );
}

#[test]
fn v3_fakes_and_boxes() {
    let json = br#"{"version":"3.3.0","colorNotes":[{"b":2,"c":0,"d":1},{"b":1,"c":1}],"bombNotes":[],"obstacles":[],
        "burstSliders":[{"b":1,"sc":4}],
        "lightColorEventBoxGroups":[{"b":1,"g":2,"e":[{"f":{"f":1,"p":1,"r":1},"e":[{"b":0,"i":2,"c":1,"s":1}]}]}],
        "vfxEventBoxGroups":[{"b":1,"g":3,"t":1,"e":[{"l":[1,0]}]}],"_fxEventsCollection":{"_fl":[{"b":0,"v":0.5},{"b":1,"v":1,"i":3}],"_il":[]},
        "customData":{"fakeColorNotes":[{"b":1.5,"c":0}],"customEvents":[{"b":3,"t":"AssignPathAnimation","d":{}}]}}"#;
    let m = Beatmap::parse(json, None, None).unwrap();
    assert_eq!(m.version, MapVersion::V3);
    assert_eq!(
        m.notes.iter().map(|n| (n.beat, n.fake)).collect::<Vec<_>>(),
        vec![(1.0, false), (1.5, true), (2.0, false)]
    );
    assert_eq!(m.cuttable_count(), 2 + 3);
    let ev = m.light_color_event_box_groups[0].boxes[0].events[0];
    assert!(ev.use_previous && ev.ease == -1);
    assert!(m.light_color_event_box_groups[0].boxes[0].filter.reversed);
    let fx = &m.fx_event_box_groups[0].boxes[0].events;
    assert_eq!((fx[0].value, fx[0].ease, fx[1].value), (1.0, 3, 0.5));
    assert_eq!(m.custom_events.len(), 1);
    assert!(m.custom_data.is_empty());
}

#[test]
fn v4_index_tables() {
    let beatmap = br#"{"version":"4.1.0","colorNotes":[{"b":4},{"b":5,"i":1,"r":15}],"colorNotesData":[{"x":2,"y":1,"d":7},{"y":2,"d":4,"c":1}],
        "arcs":[{"hb":4,"tb":5,"ti":1}],"arcsData":[{"m":1,"tm":0.5}],"obstacles":[{"b":3}],"obstaclesData":[{"y":4,"d":0.5,"w":1,"h":3}]}"#;
    let lightshow = br#"{"version":"4.0.0","basicEvents":[{},{"b":2,"i":1}],"basicEventsData":[{"t":4,"i":5,"f":1},{"t":6}],
        "colorBoostEvents":[{"b":1}],"colorBoostEventsData":[{"b":1}],
        "eventBoxGroups":[{"t":1,"b":8,"g":1,"e":[{"f":0,"e":0,"l":[{"b":0.5,"i":0}]}]}],
        "indexFilters":[{"f":2,"p":1,"r":1}],"lightColorEventBoxes":[{"w":1,"d":1,"s":2,"t":2,"b":1,"e":3}],"lightColorEvents":[{"p":0,"e":5,"c":2,"b":0.75}]}"#;
    let audio = br#"{"version":"4.0.0","songFrequency":44100,"bpmData":[{"si":0,"ei":441000,"sb":0,"eb":20}]}"#;
    let m = Beatmap::parse(beatmap, Some(lightshow), Some(audio)).unwrap();
    assert_eq!(m.version, MapVersion::V4);
    assert_eq!(
        (
            m.notes[0].line_index,
            m.notes[0].cut_direction,
            m.notes[0].rotation
        ),
        (2, 7, None)
    );
    assert_eq!(
        (m.notes[1].color, m.notes[1].rotation),
        (ColorType::B, Some(15))
    );
    assert_eq!(
        (
            m.arcs[0].tail_line_layer,
            m.arcs[0].tail_control_point_length_multiplier
        ),
        (2, 0.5)
    );
    assert_eq!(m.obstacles[0].line_layer, 4);
    assert_eq!(m.basic_events.len(), 2);
    assert_eq!(
        (m.basic_events[0].event_type, m.basic_events[0].value),
        (4, 5)
    );
    assert!(m.color_boost_events[0].boost);
    let b = &m.light_color_event_box_groups[0].boxes[0];
    assert!(b.filter.reversed && b.brightness_distribution_affects_first);
    assert_eq!(
        (b.events[0].beat, b.events[0].ease, b.events[0].color),
        (0.5, 5, 2)
    );
    assert_eq!(m.audio_data.as_ref().unwrap().regions.len(), 1);
}
