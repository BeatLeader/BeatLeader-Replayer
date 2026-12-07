//! Lenient JSON reads shared by the info and difficulty readers, as CustomJSONData's Newtonsoft readers (v2/v3) and
//! Unity's JsonUtility (v4) read: numbers as doubles cast at the field, numeric strings accepted, absent or `null`
//! fields keep their defaults.

use std::fmt;

use serde::de::{self, DeserializeOwned, Deserializer, MapAccess, Visitor};
use serde::Deserialize;
use serde_json::value::RawValue;

pub type RawJson = Box<RawValue>;

/// customData members in file order, values unparsed. [`CustomData::get`] returns the last of duplicate keys, as
/// Newtonsoft's dictionary fill does.
#[derive(Clone, Debug, Default)]
pub struct CustomData {
    pub entries: Vec<(String, RawJson)>,
}

impl CustomData {
    pub fn get(&self, key: &str) -> Option<&RawValue> {
        self.entries
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| &**v)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn parse<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.get(key)
            .and_then(|raw| serde_json::from_str(raw.get()).ok())
    }

    pub(crate) fn from_raw(raw: Option<&RawValue>) -> CustomData {
        raw.and_then(|raw| serde_json::from_str::<CustomDataObject>(raw.get()).ok())
            .map(|o| o.0)
            .unwrap_or_default()
    }
}

struct CustomDataObject(CustomData);

impl<'de> Deserialize<'de> for CustomDataObject {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = CustomDataObject;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a customData object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::new();
                while let Some(key) = map.next_key::<String>()? {
                    entries.push((key, map.next_value::<RawJson>()?));
                }
                Ok(CustomDataObject(CustomData { entries }))
            }
        }
        d.deserialize_map(V)
    }
}

struct NumberVisitor;

impl<'de> Visitor<'de> for NumberVisitor {
    type Value = Option<f64>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a number")
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
        Ok(Some(v))
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
        Ok(Some(v as f64))
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
        Ok(Some(v as f64))
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
        Ok(v.trim().parse::<f64>().ok())
    }
    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value, E> {
        Ok(Some(if v { 1.0 } else { 0.0 }))
    }
    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_any(NumberVisitor)
    }
    // JsonUtility ignores mismatched fields
    fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        while seq.next_element::<de::IgnoredAny>()?.is_some() {}
        Ok(None)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        while map
            .next_entry::<de::IgnoredAny, de::IgnoredAny>()?
            .is_some()
        {}
        Ok(None)
    }
}

fn number<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    d.deserialize_any(NumberVisitor)
}

pub(crate) fn f32_<'de, D: Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    Ok(number(d)?.map_or(0.0, |v| v as f32))
}

pub(crate) fn f32_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f32>, D::Error> {
    Ok(number(d)?.map(|v| v as f32))
}

/// ReadAsInt32Safe. CustomJSONData fails the whole map on a fractional value; this truncates instead.
pub(crate) fn int_of(v: f64) -> i32 {
    if v.is_nan() {
        0
    } else {
        v.trunc().clamp(i32::MIN as f64, i32::MAX as f64) as i32
    }
}

pub(crate) fn i32_<'de, D: Deserializer<'de>>(d: D) -> Result<i32, D::Error> {
    Ok(number(d)?.map_or(0, int_of))
}

pub(crate) fn i32_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i32>, D::Error> {
    Ok(number(d)?.map(int_of))
}

/// Newtonsoft's ReadAsBoolean: numbers are true when non-zero.
pub(crate) fn bool_<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(number(d)?.is_some_and(|v| v != 0.0))
}

/// Numbers are accepted as their text (`"_version": 2`).
pub(crate) fn string_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    struct V;
    impl<'de> Visitor<'de> for V {
        type Value = Option<String>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("a string")
        }
        fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
            Ok(Some(v.to_owned()))
        }
        fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
            Ok(Some(v))
        }
        fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
            Ok(Some(v.to_string()))
        }
        fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
            Ok(Some(v.to_string()))
        }
        fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
            Ok(Some(v.to_string()))
        }
        fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value, E> {
            Ok(Some(v.to_string()))
        }
        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
            d.deserialize_any(V)
        }
        fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            while seq.next_element::<de::IgnoredAny>()?.is_some() {}
            Ok(None)
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            while map
                .next_entry::<de::IgnoredAny, de::IgnoredAny>()?
                .is_some()
            {}
            Ok(None)
        }
    }
    d.deserialize_any(V)
}

pub(crate) fn string_<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(string_opt(d)?.unwrap_or_default())
}

/// `null` means empty (CustomJSONData's ReadArray accepts it).
pub(crate) fn seq<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}

pub(crate) fn i32_seq<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<i32>, D::Error> {
    #[derive(Deserialize)]
    struct I(#[serde(deserialize_with = "i32_")] i32);
    Ok(Option::<Vec<I>>::deserialize(d)?
        .unwrap_or_default()
        .into_iter()
        .map(|i| i.0)
        .collect())
}

pub(crate) fn string_seq<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    struct S(#[serde(deserialize_with = "string_opt")] Option<String>);
    Ok(Option::<Vec<S>>::deserialize(d)?
        .unwrap_or_default()
        .into_iter()
        .filter_map(|s| s.0)
        .collect())
}

pub(crate) fn raw_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<RawJson>, D::Error> {
    let raw = RawJson::deserialize(d)?;
    Ok(if raw.get() == "null" { None } else { Some(raw) })
}

pub(crate) fn parse_json<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_json::Error> {
    serde_json::from_slice(strip_utf8_bom(bytes))
        .or_else(|first| serde_json::from_str(&clean_json_text(bytes)).map_err(|_| first))
}

fn strip_utf8_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(bytes)
}

fn looks_utf16le(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xFE])
        || (bytes.len() >= 4 && bytes[0] != 0 && bytes[1] == 0 && bytes[3] == 0)
}

/// The JS loader's cleanup: UTF-16LE files (some BeatSaver maps), NULs, anything before the first `{`, and bare `NaN`
/// tokens (some editors write them).
pub(crate) fn clean_json_text(bytes: &[u8]) -> String {
    let decoded = if looks_utf16le(bytes) {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(strip_utf8_bom(bytes)).into_owned()
    };
    let trimmed = decoded.trim().replace('\u{0}', "");
    let start = trimmed.find('{').unwrap_or(0);
    replace_nan_tokens(&trimmed[start..])
}

/// `NaN` outside strings -> `0` (the JS loader also replaced them inside strings).
fn replace_nan_tokens(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    let mut last = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
        } else if b == b'"' {
            in_string = true;
        } else if b == b'N' && bytes[i..].starts_with(b"NaN") {
            out.push_str(&text[last..i]);
            out.push('0');
            i += 3;
            last = i;
            continue;
        }
        i += 1;
    }
    out.push_str(&text[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct T {
        #[serde(default, deserialize_with = "f32_")]
        a: f32,
        #[serde(default, deserialize_with = "i32_")]
        b: i32,
        #[serde(default, deserialize_with = "bool_")]
        c: bool,
    }

    #[test]
    fn lenient_numbers() {
        let t: T = parse_json(br#"{"a": "1.5", "b": -31.0, "c": 1}"#).unwrap();
        assert_eq!((t.a, t.b, t.c), (1.5, -31, true));
        let t: T = parse_json(br#"{"a": null, "b": null, "c": false}"#).unwrap();
        assert_eq!((t.a, t.b, t.c), (0.0, 0, false));
    }

    #[test]
    fn cleanup_paths() {
        let t: T = parse_json(b"\xEF\xBB\xBF{\"a\": NaN, \"b\": 2}").unwrap();
        assert_eq!((t.a, t.b), (0.0, 2));
        let utf16: Vec<u8> = "\u{feff}{\"b\": 7}"
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        let t: T = parse_json(&utf16).unwrap();
        assert_eq!(t.b, 7);
        assert_eq!(
            replace_nan_tokens(r#"{"s":"NaN","v":NaN}"#),
            r#"{"s":"NaN","v":0}"#
        );
    }

    #[test]
    fn custom_data_members() {
        let raw: RawJson = serde_json::from_str(r#"{"x": [1, 2], "y": {"z": 1}, "x": 3}"#).unwrap();
        let cd = CustomData::from_raw(Some(&raw));
        assert_eq!(cd.entries.len(), 3);
        assert_eq!(cd.get("x").unwrap().get(), "3");
        assert_eq!(cd.parse::<Vec<i32>>("y"), None);
        assert_eq!(cd.parse::<i32>("x"), Some(3));
    }
}
