//! Heck / Noodle / Chroma customData read straight from the map's JSON text, with CustomData.Get's semantics. Objects
//! are shallow (members stay raw text until read): a serde_json::Value tree of a big Noodle map costs more than the
//! rest of the level setup.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;

use glam::{Quat, Vec3, Vec4};
use serde::de::{self, Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::value::RawValue;

/// Sorted by key, the last of duplicate keys kept (what serde_json::Map gives).
pub type Obj<'a> = BTreeMap<Cow<'a, str>, &'a RawValue>;

pub fn object(text: &str) -> Option<Obj<'_>> {
    let mut de = serde_json::Deserializer::from_str(text);
    let obj = de.deserialize_map(ObjVisitor).ok()?;
    de.end().ok()?;
    Some(obj)
}

struct ObjVisitor;

impl<'de> Visitor<'de> for ObjVisitor {
    type Value = Obj<'de>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an object")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Obj<'de>, A::Error> {
        let mut out = BTreeMap::new();
        while let Some(Text(key)) = map.next_key::<Text<'de>>()? {
            let value: &'de RawValue = map.next_value()?;
            out.insert(key, value);
        }
        Ok(out)
    }
}

/// A JSON string, borrowed from the text when it has no escapes.
struct Text<'a>(Cow<'a, str>);

impl<'de> Deserialize<'de> for Text<'de> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_str(TextVisitor)
    }
}

struct TextVisitor;

impl<'de> Visitor<'de> for TextVisitor {
    type Value = Text<'de>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a string")
    }
    fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<Text<'de>, E> {
        Ok(Text(Cow::Borrowed(v)))
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Text<'de>, E> {
        Ok(Text(Cow::Owned(v.to_owned())))
    }
    fn visit_string<E: de::Error>(self, v: String) -> Result<Text<'de>, E> {
        Ok(Text(Cow::Owned(v)))
    }
}

fn text(r: &RawValue) -> &str {
    r.get().trim_start()
}

pub fn is_null(r: &RawValue) -> bool {
    text(r) == "null"
}

pub fn string(r: &RawValue) -> Option<Cow<'_, str>> {
    let t = text(r);
    if !t.starts_with('"') {
        return None;
    }
    serde_json::from_str::<Text>(t).ok().map(|s| s.0)
}

/// CustomData.Get<float?>: a number or bool through double, or a numeric string; None otherwise.
struct F32Of(Option<f32>);

impl<'de> Deserialize<'de> for F32Of {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(F32Visitor).map(F32Of)
    }
}

struct F32Visitor;

impl<'de> Visitor<'de> for F32Visitor {
    type Value = Option<f32>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any value")
    }
    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Option<f32>, E> {
        Ok(Some(if v { 1.0 } else { 0.0 }))
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Option<f32>, E> {
        Ok(Some(v as f64 as f32))
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Option<f32>, E> {
        Ok(Some(v as f64 as f32))
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Option<f32>, E> {
        Ok(Some(v as f32))
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Option<f32>, E> {
        Ok(v.trim().parse::<f64>().ok().map(|x| x as f32))
    }
    fn visit_unit<E: de::Error>(self) -> Result<Option<f32>, E> {
        Ok(None)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Option<f32>, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(None)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Option<f32>, A::Error> {
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(None)
    }
}

pub fn f32(r: &RawValue) -> Option<f32> {
    serde_json::from_str::<F32Of>(text(r)).ok().and_then(|v| v.0)
}

/// CustomData.Get<bool?>: a bool, or a number != 0.
pub fn bool(r: &RawValue) -> Option<bool> {
    match text(r) {
        "true" => Some(true),
        "false" => Some(false),
        t if t.starts_with(|c: char| c == '-' || c.is_ascii_digit()) => number(t).map(|x| x != 0.0),
        _ => None,
    }
}

fn number(t: &str) -> Option<f64> {
    struct V;
    impl Visitor<'_> for V {
        type Value = f64;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("a number")
        }
        fn visit_u64<E: de::Error>(self, v: u64) -> Result<f64, E> {
            Ok(v as f64)
        }
        fn visit_i64<E: de::Error>(self, v: i64) -> Result<f64, E> {
            Ok(v as f64)
        }
        fn visit_f64<E: de::Error>(self, v: f64) -> Result<f64, E> {
            Ok(v)
        }
    }
    serde_json::Deserializer::from_str(t).deserialize_any(V).ok()
}

/// Convert.ToInt32(double) of [`f32`]: round half to even.
pub fn int(r: &RawValue) -> Option<i32> {
    f32(r).map(|x| (x as f64).round_ties_even() as i32)
}

/// Empty for anything but a list.
pub fn floats(r: Option<&RawValue>) -> Vec<Option<f32>> {
    let Some(t) = r.map(text).filter(|t| t.starts_with('[')) else { return Vec::new() };
    serde_json::from_str::<Vec<F32Of>>(t).map(|v| v.into_iter().map(|x| x.0).collect()).unwrap_or_default()
}

/// CustomData.GetVector3: a list of at least three numbers.
pub fn vec3(r: &RawValue) -> Option<Vec3> {
    let a = floats(Some(r));
    if a.len() < 3 {
        return None;
    }
    Some(Vec3::new(a[0].unwrap_or(0.0), a[1].unwrap_or(0.0), a[2].unwrap_or(0.0)))
}

/// CustomData.GetQuaternion: Quaternion.Euler of a three-number list.
pub fn quat(r: &RawValue) -> Option<Quat> {
    vec3(r).map(|e| crate::umath::euler_deg(e.x, e.y, e.z))
}

/// CustomData.GetColor: a list of 3 or 4 numbers (alpha 1 when absent).
pub fn color(r: &RawValue) -> Option<Vec4> {
    let a = floats(Some(r));
    if a.len() < 3 {
        return None;
    }
    let f = |i: usize, d: f32| a.get(i).copied().flatten().unwrap_or(d);
    Some(Vec4::new(f(0, 0.0), f(1, 0.0), f(2, 0.0), f(3, 1.0)))
}

struct StrOrSkip(Option<String>);

impl<'de> Deserialize<'de> for StrOrSkip {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Option<String>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("any value")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Option<String>, E> {
                Ok(Some(v.to_owned()))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Option<String>, E> {
                Ok(None)
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Option<String>, E> {
                Ok(None)
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Option<String>, E> {
                Ok(None)
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Option<String>, E> {
                Ok(None)
            }
            fn visit_unit<E: de::Error>(self) -> Result<Option<String>, E> {
                Ok(None)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Option<String>, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(None)
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Option<String>, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(None)
            }
        }
        d.deserialize_any(V).map(StrOrSkip)
    }
}

/// A string, or a list of strings (non-strings dropped).
pub fn track_names(r: &RawValue) -> Vec<String> {
    let t = text(r);
    if t.starts_with('"') {
        return string(r).map(|s| vec![s.into_owned()]).unwrap_or_default();
    }
    if !t.starts_with('[') {
        return Vec::new();
    }
    serde_json::from_str::<Vec<StrOrSkip>>(t).map(|v| v.into_iter().filter_map(|s| s.0).collect()).unwrap_or_default()
}

pub fn list(text: &str) -> Option<Vec<&RawValue>> {
    serde_json::from_str::<Vec<&RawValue>>(text.trim_start()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn raw(s: &str) -> Box<RawValue> {
        RawValue::from_string(s.to_owned()).unwrap()
    }

    #[test]
    fn same_reads_as_the_value_tree() {
        let cases = ["1", "-2", "0.1", "1e3", "-0", "true", "false", "\" 2.5 \"", "\"x\"", "null", "[1, \"a\", [2], {\"b\": 1}, 3]", "{\"a\": 1}", "[]", "[0.3, 7]"];
        for c in cases {
            let v: Value = serde_json::from_str(c).unwrap();
            let r = raw(c);
            assert_eq!(f32(&r).map(f32::to_bits), crate::heck::f32_of(&v).map(f32::to_bits), "{c}");
            let as_bool = match &v {
                Value::Bool(b) => Some(*b),
                Value::Number(n) => n.as_f64().map(|x| x != 0.0),
                _ => None,
            };
            assert_eq!(bool(&r), as_bool, "{c}");
            assert_eq!(string(&r).as_deref(), v.as_str(), "{c}");
            assert_eq!(track_names(&r), crate::heck::track_names(&v), "{c}");
            assert_eq!(color(&r), crate::heck::color_of(&v), "{c}");
            assert_eq!(is_null(&r), v.is_null(), "{c}");
        }
        // sorted keys, the last duplicate wins, escaped keys unescaped
        let o = object(r#"{"b": 1, "a": [2], "b": 3, "cA": "x"}"#).unwrap();
        let keys: Vec<&str> = o.keys().map(|k| k.as_ref()).collect();
        assert_eq!(keys, ["a", "b", "cA"]);
        assert_eq!(o["b"].get(), "3");
        assert!(object("[1]").is_none());
    }
}
