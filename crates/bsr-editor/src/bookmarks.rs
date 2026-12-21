//! Map bookmarks in difficulty customData (v3/v4 `customData.bookmarks` +
//! `bookmarksUseOfficialBpmEvents`, v2 `_customData._bookmarks`), read and
//! replaced as a JSON list with full undo/redo history.

use crate::doc::{Difficulty, Editing};
use bsr_format::MapVersion;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BookmarkEntry {
    pub b: f64,
    pub n: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub c: Option<[f64; 4]>,
}

fn key(diff: &Difficulty) -> &'static str {
    if diff.source_version == MapVersion::V2 {
        "_bookmarks"
    } else {
        "bookmarks"
    }
}

fn parse_color(v: &Value) -> Option<[f64; 4]> {
    let arr = v.as_array()?;
    if arr.len() < 3 {
        return None;
    }
    let mut r = arr[0].as_f64()?;
    let mut g = arr[1].as_f64()?;
    let mut b = arr[2].as_f64()?;
    let a = arr.get(3).and_then(Value::as_f64).unwrap_or(1.0);
    if !r.is_finite() || !g.is_finite() || !b.is_finite() || !a.is_finite() {
        return None;
    }
    if r > 1.0 || g > 1.0 || b > 1.0 {
        r /= 255.0;
        g /= 255.0;
        b /= 255.0;
    }
    Some([
        r.clamp(0.0, 1.0),
        g.clamp(0.0, 1.0),
        b.clamp(0.0, 1.0),
        a.clamp(0.0, 1.0),
    ])
}

/// Normalized JSON array `[{"b": beat, "n": name, "c": [r, g, b, a]?}]` sorted by beat.
pub fn bookmarks(diff: &Difficulty) -> String {
    let raw = diff
        .meta
        .custom(key(diff))
        .or_else(|| diff.meta.custom("bookmarks"))
        .or_else(|| diff.meta.custom("_bookmarks"));
    let mut out: Vec<BookmarkEntry> = Vec::new();
    if let Some(arr) = raw
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .and_then(|v| v.as_array().cloned())
    {
        for item in arr {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let Some(b) = obj
                .get("b")
                .or_else(|| obj.get("_time"))
                .and_then(Value::as_f64)
                .filter(|b| b.is_finite())
            else {
                continue;
            };
            let n = obj
                .get("n")
                .or_else(|| obj.get("_name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let c = obj
                .get("c")
                .or_else(|| obj.get("_color"))
                .and_then(parse_color);
            out.push(BookmarkEntry { b, n, c });
        }
    }
    out.sort_by(|a, b| a.b.total_cmp(&b.b));
    serde_json::to_string(&out).unwrap_or_else(|_| "[]".into())
}

/// Replaces the difficulty's bookmarks in the open edit; an empty array removes them.
pub fn set_bookmarks(edit: &mut Editing, entries: &str) -> Result<(), String> {
    let mut list: Vec<BookmarkEntry> =
        serde_json::from_str(entries).map_err(|e| e.to_string())?;
    list.retain(|e| e.b.is_finite());
    list.sort_by(|a, b| a.b.total_cmp(&b.b));
    let v2 = edit.diff.source_version == MapVersion::V2;
    let k = key(edit.diff);
    if list.is_empty() {
        edit.set_custom(k, None)?;
        return Ok(());
    }
    let json = if v2 {
        let items: Vec<Value> = list
            .iter()
            .map(|e| {
                let mut m = serde_json::Map::new();
                m.insert("_time".into(), Value::from(e.b));
                m.insert("_name".into(), Value::from(e.n.clone()));
                if let Some(c) = e.c {
                    m.insert("_color".into(), serde_json::json!(c));
                }
                Value::Object(m)
            })
            .collect();
        serde_json::to_string(&items).map_err(|e| e.to_string())?
    } else {
        serde_json::to_string(&list).map_err(|e| e.to_string())?
    };
    edit.set_custom(k, Some(&json))?;
    if !v2 {
        edit.set_custom("bookmarksUseOfficialBpmEvents", Some("true"))?;
    }
    Ok(())
}
