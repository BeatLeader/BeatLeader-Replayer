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
