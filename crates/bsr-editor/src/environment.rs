//! Chroma's environment enhancement list of the difficulty (v3 customData.environment, v2 _environment), read and
//! replaced whole by the 3D view. Entries are kept as written: the view edits the fields it shows.

use crate::doc::{Difficulty, Editing};
use bsr_format::MapVersion;

fn key(diff: &Difficulty) -> &'static str {
    if diff.source_version == MapVersion::V2 {
        "_environment"
    } else {
        "environment"
    }
}

/// `{"v2": bool, "entries": [...] or null, "materials": {...} or null}`.
pub fn environment(diff: &Difficulty) -> String {
    let v2 = diff.source_version == MapVersion::V2;
    let get = |key: &str| diff.meta.custom(key).unwrap_or("null");
    format!(
        "{{\"v2\":{v2},\"entries\":{},\"materials\":{}}}",
        get(key(diff)),
        get(if v2 { "_materials" } else { "materials" })
    )
}

/// Replaces the list in the open edit (one undo step with the rest of it); an empty one removes it.
pub fn set_environment(edit: &mut Editing, entries: &str) -> Result<(), String> {
    let value: serde_json::Value = serde_json::from_str(entries).map_err(|e| e.to_string())?;
    let Some(list) = value.as_array() else {
        return Err("the environment list is not an array".into());
    };
    let key = key(edit.diff);
    // as the editor wrote it: key order kept
    edit.set_custom(key, (!list.is_empty()).then_some(entries))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::History;

    #[test]
    fn round_trip() {
        let mut diff = Difficulty::new(MapVersion::V3);
        let mut h = History::default();
        assert_eq!(
            environment(&diff),
            r#"{"v2":false,"entries":null,"materials":null}"#
        );
        let list = r#"[{"id":"Spectrogram","lookupMethod":"Contains","active":false}]"#;
        set_environment(&mut h.begin(&mut diff, "hide"), list).unwrap();
        assert!(h.commit());
        assert!(environment(&diff).contains(r#""entries":[{"id":"Spectrogram","#));
        set_environment(&mut h.begin(&mut diff, "clear"), "[]").unwrap();
        assert!(h.commit());
        assert!(diff.meta.custom_data.is_empty());
        assert!(set_environment(&mut h.begin(&mut diff, "bad"), "{}").is_err());
        h.commit();

        // one history with the objects: undo / redo in order
        assert_eq!(h.undo(&mut diff).unwrap().0, "clear");
        assert!(environment(&diff).contains("Spectrogram"));
        assert_eq!(h.undo(&mut diff).unwrap().0, "hide");
        assert!(diff.meta.custom_data.is_empty());
        h.redo(&mut diff);
        assert_eq!(diff.meta.custom("environment"), Some(list));
        let revision = h.revision;
        // the same list again is no change
        set_environment(&mut h.begin(&mut diff, "same"), list).unwrap();
        assert!(!h.commit());
        assert_eq!(h.revision, revision);

        let mut v2 = Difficulty::new(MapVersion::V2);
        let mut h = History::default();
        set_environment(
            &mut h.begin(&mut v2, "add"),
            r#"[{"_id":"x","_lookupMethod":"Exact"}]"#,
        )
        .unwrap();
        h.commit();
        assert_eq!(v2.meta.custom_data[0].0, "_environment");
    }

    #[test]
    fn mixed_with_objects() {
        use crate::model::Kind;
        let mut diff = Difficulty::new(MapVersion::V3);
        diff.meta.set_custom(
            "environment",
            Some(serde_json::value::RawValue::from_string("[1]".into()).unwrap()),
        );
        let mut h = History::default();
        let note = h
            .begin(&mut diff, "note")
            .add(Kind::Note, r#"{"b":1,"x":1,"y":0,"c":0,"d":1}"#)
            .unwrap();
        h.commit();
        set_environment(&mut h.begin(&mut diff, "env"), "[2]").unwrap();
        h.commit();
        {
            let mut e = h.begin(&mut diff, "both");
            e.remove(Kind::Note, note);
            set_environment(&mut e, "[3]").unwrap();
        }
        h.commit();
        assert_eq!(h.undo(&mut diff).unwrap().0, "both");
        assert_eq!(diff.meta.custom("environment"), Some("[2]"));
        assert_eq!(diff.notes.len(), 1);
        assert_eq!(h.undo(&mut diff).unwrap().0, "env");
        assert_eq!(diff.meta.custom("environment"), Some("[1]"));
        assert_eq!(h.undo(&mut diff).unwrap().0, "note");
        assert_eq!(diff.notes.len(), 0);
        h.redo(&mut diff);
        h.redo(&mut diff);
        h.redo(&mut diff);
        assert_eq!(diff.meta.custom("environment"), Some("[3]"));
        assert_eq!(diff.notes.len(), 0);
    }
}
