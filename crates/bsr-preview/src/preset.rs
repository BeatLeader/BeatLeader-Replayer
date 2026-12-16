use bsr_format::zip::{read_zip, read_zip_entry, stored_zip};
use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;

/// Models/RootType.cs, by ordinal.
pub const ROOT_NAMES: [&str; 14] = [
    "Saber",
    "Controller",
    "Platform",
    "Headset",
    "MenuPointer",
    "MenuLaser",
    "MenuCursor",
    "NoteBody",
    "NoteArrow",
    "NoteDot",
    "ChainHeadBody",
    "ChainLink",
    "Bomb",
    "ChainTail",
];

pub const SABER: i64 = 0;
pub const CONTROLLER: i64 = 1;
pub const PLATFORM: i64 = 2;
pub const HEADSET: i64 = 3;
pub const MENU_POINTER: i64 = 4;
pub const MENU_LASER: i64 = 5;
pub const MENU_CURSOR: i64 = 6;
pub const NOTE_BODY: i64 = 7;
pub const NOTE_ARROW: i64 = 8;
pub const NOTE_DOT: i64 = 9;
pub const CHAIN_HEAD_BODY: i64 = 10;
pub const CHAIN_LINK: i64 = 11;
pub const BOMB: i64 = 12;
pub const CHAIN_TAIL: i64 = 13;

pub struct PresetFile {
    pub bytes: Vec<u8>,
    pub main: i64,
    pub filled: Vec<i64>,
}

const PRESET_JSON: &str = "preset.json";
const JSON_LIMIT: usize = 64 << 20;

pub fn read(bytes: Vec<u8>) -> Result<PresetFile, String> {
    let json = preset_json(&bytes)?;
    let text = std::str::from_utf8(&json).map_err(|e| format!("{PRESET_JSON}: {e}"))?;
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("{PRESET_JSON}: {e}"))?;
    let member = |o: &serde_json::Value, key: &str| {
        o.as_object().and_then(|m| {
            m.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v.clone())
        })
    };
    let main = member(&v, "RootSettings")
        .and_then(|r| member(&r, "Type"))
        .map_or(Ok(SABER), |t| root_type(&t))?;
    let has_modules = |o: &serde_json::Value| {
        member(o, "Modules")
            .and_then(|m| m.as_array().map(|a| !a.is_empty()))
            .unwrap_or(false)
    };
    let filled = match member(&v, "Roots").and_then(|r| r.as_array().cloned()) {
        Some(roots) => roots
            .iter()
            .filter(|r| has_modules(r))
            .filter_map(|r| member(r, "Type").and_then(|t| root_type(&t).ok()))
            .collect(),
        None if has_modules(&v) => vec![main],
        None => Vec::new(),
    };
    Ok(PresetFile {
        bytes,
        main,
        filled,
    })
}

/// A Type value: the ordinal, or the name (Newtonsoft's StringEnumConverter), case aside.
fn root_type(v: &serde_json::Value) -> Result<i64, String> {
    let n = match v {
        serde_json::Value::Number(n) => n.as_i64(),
        serde_json::Value::String(s) => ROOT_NAMES
            .iter()
            .position(|n| n.eq_ignore_ascii_case(s.trim()))
            .map(|i| i as i64),
        _ => None,
    };
    n.filter(|n| (0..ROOT_NAMES.len() as i64).contains(n))
        .ok_or_else(|| format!("{PRESET_JSON}: unknown root type {v}"))
}

pub fn root_name(t: i64) -> &'static str {
    usize::try_from(t)
        .ok()
        .and_then(|i| ROOT_NAMES.get(i))
        .copied()
        .unwrap_or("?")
}

fn preset_json(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.starts_with(b"PK") {
        Ok(read_zip_entry(bytes, PRESET_JSON, JSON_LIMIT)
            .map_err(|e| format!("preset: {e}"))?
            .ok_or(format!("preset: no {PRESET_JSON}"))?
            .data)
    } else {
        Ok(bytes.to_vec())
    }
}

pub fn on_saber_anchor(file: &PresetFile) -> Result<Vec<u8>, String> {
    let edit = |json: &[u8]| retarget(json, file.main);
    if !file.bytes.starts_with(b"PK") {
        return edit(&file.bytes);
    }
    let mut entries = read_zip(&file.bytes).map_err(|e| format!("preset: {e}"))?;
    let entry = entries
        .iter_mut()
        .find(|e| e.name == PRESET_JSON)
        .ok_or(format!("preset: no {PRESET_JSON}"))?;
    entry.data = edit(&entry.data)?;
    Ok(stored_zip(
        entries.iter().map(|e| (e.name.as_str(), e.data.as_slice())),
    ))
}

fn retarget(json: &[u8], main: i64) -> Result<Vec<u8>, String> {
    let text = std::str::from_utf8(json).map_err(|e| format!("{PRESET_JSON}: {e}"))?;
    let doc: &RawValue = serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| format!("{PRESET_JSON}: {e}"))?;
    let doc = Members::of(doc);
    let mut types = Vec::new();
    if let Some(t) = doc
        .member("RootSettings")
        .and_then(|r| Members::of(r).member("Type"))
    {
        types.push(t);
    }
    let roots = doc
        .member("Roots")
        .and_then(|r| serde_json::from_str::<Vec<&RawValue>>(r.get()).ok());
    for t in roots
        .into_iter()
        .flatten()
        .filter_map(|r| Members::of(r).member("Type"))
    {
        if serde_json::from_str(t.get())
            .ok()
            .and_then(|v| root_type(&v).ok())
            == Some(main)
        {
            types.push(t);
        }
    }
    let mut spans: Vec<_> = types
        .iter()
        .map(|t| {
            let start = t.get().as_ptr() as usize - json.as_ptr() as usize;
            start..start + t.get().len()
        })
        .collect();
    spans.sort_by_key(|s| s.start);
    let mut out = Vec::with_capacity(json.len());
    let mut at = 0;
    for s in spans {
        out.extend_from_slice(&json[at..s.start]);
        out.push(b'0');
        at = s.end;
    }
    out.extend_from_slice(&json[at..]);
    Ok(out)
}

/// An object's members in the order written, each value as its text (none when not an object).
struct Members<'a>(Vec<(String, &'a RawValue)>);

impl<'a> Members<'a> {
    fn of(value: &'a RawValue) -> Members<'a> {
        serde_json::from_str(value.get()).unwrap_or(Members(Vec::new()))
    }

    /// Newtonsoft matches member names regardless of case.
    fn member(&self, key: &str) -> Option<&'a RawValue> {
        self.0
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|&(_, value)| value)
    }
}

impl<'de> Deserialize<'de> for Members<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Object;
        impl<'de> Visitor<'de> for Object {
            type Value = Members<'de>;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Members<'de>, A::Error> {
                let mut members = Vec::new();
                while let Some(member) = map.next_entry()? {
                    members.push(member);
                }
                Ok(Members(members))
            }
        }
        deserializer.deserialize_map(Object)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retarget_keeps_the_rest_as_written() {
        let json = br#"{"Version": 2, "RootSettings": {"Description": "x", "Type": "MenuLaser"}, "Roots": [{"Type": 5, "Modules": [{"$type": "a", "Type": 5}]}, {"Type": 4, "Modules": []}]}"#;
        let out = retarget(json, MENU_LASER).unwrap();
        assert_eq!(
            std::str::from_utf8(&out).unwrap(),
            r#"{"Version": 2, "RootSettings": {"Description": "x", "Type": 0}, "Roots": [{"Type": 0, "Modules": [{"$type": "a", "Type": 5}]}, {"Type": 4, "Modules": []}]}"#
        );
        let file = read(out).unwrap();
        assert_eq!((file.main, file.filled), (SABER, vec![SABER]));
    }

    #[test]
    fn version_one_fills_its_main_root() {
        let file = read(br#"{"Version": 1, "RootSettings": {"Type": 6}, "Modules": [{"ModuleId": "reezonate.blur-saber"}]}"#.to_vec()).unwrap();
        assert_eq!((file.main, file.filled), (MENU_CURSOR, vec![MENU_CURSOR]));
        let none = read(br#"{"Modules": []}"#.to_vec()).unwrap();
        assert_eq!((none.main, none.filled.len()), (SABER, 0));
    }
}
