use bsr_editor::doc::{Difficulty, History};
use bsr_editor::model::Kind;
use bsr_format::MapVersion;

fn bpm(d: &mut Difficulty, id: u32) -> String {
    d.store(Kind::Bpm).get_json(id).unwrap()
}

#[test]
fn one_open_step_takes_many_writes() {
    let mut d = Difficulty::new(MapVersion::V3);
    let mut h = History::default();
    let id = h
        .begin(&mut d, "add")
        .add(Kind::Bpm, r#"{"b":0,"m":120}"#)
        .unwrap();
    h.commit();
    let start = bpm(&mut d, id);
    for m in [121, 122, 123] {
        h.begin(&mut d, "drag")
            .set(Kind::Bpm, id, &format!(r#"{{"b":0,"m":{m}}}"#))
            .unwrap();
    }
    assert!(h.commit());
    assert_eq!(h.can_undo(), Some("drag"));
    h.undo(&mut d);
    assert_eq!(bpm(&mut d, id), start);
    assert_eq!(h.can_undo(), Some("add"));
}

#[test]
fn discard_takes_the_open_step_back_unrecorded() {
    let mut d = Difficulty::new(MapVersion::V3);
    let mut h = History::default();
    let id = h
        .begin(&mut d, "add")
        .add(Kind::Bpm, r#"{"b":0,"m":120}"#)
        .unwrap();
    h.commit();
    let start = bpm(&mut d, id);
    for m in [130, 140] {
        h.begin(&mut d, "drag")
            .set(Kind::Bpm, id, &format!(r#"{{"b":0,"m":{m}}}"#))
            .unwrap();
    }
    assert_eq!(h.discard(&mut d), vec![Kind::Bpm]);
    assert_eq!(bpm(&mut d, id), start);
    assert_eq!(h.can_undo(), Some("add"));
    assert_eq!(h.can_redo(), None);
    assert!(!h.commit());
    assert!(h.discard(&mut d).is_empty());
}

#[test]
fn undoing_back_returns_to_the_same_state() {
    let mut d = Difficulty::new(MapVersion::V3);
    let mut h = History::default();
    assert_eq!(h.state(), 0);
    let id = h
        .begin(&mut d, "add")
        .add(Kind::Bpm, r#"{"b":0,"m":120}"#)
        .unwrap();
    h.commit();
    let added = h.state();
    h.begin(&mut d, "edit")
        .set(Kind::Bpm, id, r#"{"b":0,"m":130}"#)
        .unwrap();
    h.commit();
    let edited = h.state();
    assert_ne!(edited, added);
    h.undo(&mut d);
    assert_eq!(h.state(), added);
    h.undo(&mut d);
    assert_eq!(h.state(), 0);
    h.redo(&mut d);
    h.redo(&mut d);
    assert_eq!(h.state(), edited);

    h.undo(&mut d);
    h.begin(&mut d, "other")
        .set(Kind::Bpm, id, r#"{"b":0,"m":130}"#)
        .unwrap();
    h.commit();
    assert_ne!(h.state(), edited);
    h.begin(&mut d, "drag")
        .set(Kind::Bpm, id, r#"{"b":0,"m":140}"#)
        .unwrap();
    let before = h.state();
    h.discard(&mut d);
    assert_eq!(h.state(), before);
}
