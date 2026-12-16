//! Hand-rolled: serde_json's default parse can be an ulp off, its float_roundtrip feature would change the engine's
//! map parsing through feature unification, and either adds 15-25 KB gzip to each shell wasm package.

mod build;
mod parse;
mod stringify;

pub use build::{object, optional_text, texts};
pub use parse::{parse, parse_or_null};

use crate::number::js_number;

pub type Object = Vec<(String, Json)>;

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Object),
}

impl Json {
    pub fn str(text: &str) -> Json {
        Json::Str(text.to_owned())
    }

    pub fn truthy(&self) -> bool {
        match self {
            Json::Null => false,
            Json::Bool(value) => *value,
            Json::Num(n) => *n != 0.0 && !n.is_nan(),
            Json::Str(text) => !text.is_empty(),
            Json::Arr(_) | Json::Obj(_) => true,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Obj(object) => Some(object),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        obj_get(self.as_object()?, key)
    }

    pub fn to_js_string(&self) -> String {
        match self {
            Json::Null => "null".into(),
            Json::Bool(value) => value.to_string(),
            Json::Num(n) => js_number(*n),
            Json::Str(text) => text.clone(),
            // Array.prototype.toString writes null entries empty.
            Json::Arr(items) => items
                .iter()
                .map(|item| match item {
                    Json::Null => String::new(),
                    _ => item.to_js_string(),
                })
                .collect::<Vec<_>>()
                .join(","),
            Json::Obj(_) => "[object Object]".into(),
        }
    }
}

/// JS `String(value)`: "undefined" for a missing value.
pub fn js_text(value: Option<&Json>) -> String {
    value.map_or_else(|| "undefined".to_owned(), Json::to_js_string)
}

impl From<bool> for Json {
    fn from(value: bool) -> Json {
        Json::Bool(value)
    }
}

impl From<f64> for Json {
    fn from(value: f64) -> Json {
        Json::Num(value)
    }
}

impl From<&str> for Json {
    fn from(text: &str) -> Json {
        Json::str(text)
    }
}

/// A canonical array index below 2^32 - 1: JavaScript orders such keys first, ascending.
fn array_index(key: &str) -> Option<u32> {
    let canonical = match key.as_bytes() {
        [b'0'] => true,
        [b'1'..=b'9', rest @ ..] => rest.iter().all(u8::is_ascii_digit),
        _ => false,
    };
    if !canonical {
        return None;
    }
    let index: u32 = key.parse().ok()?;
    (index != u32::MAX).then_some(index)
}

/// The length of the leading run without a quote, a backslash or a control character, eight bytes at a time.
fn plain_len(bytes: &[u8]) -> usize {
    const ONES: u64 = u64::from_le_bytes([1; 8]);
    const HIGH_BITS: u64 = ONES << 7;
    let is_special = |byte: &u8| matches!(byte, b'"' | b'\\' | 0..0x20);
    let mut at = 0;
    for &chunk in bytes.as_chunks::<8>().0 {
        let word = u64::from_le_bytes(chunk);
        let quotes = word ^ (ONES * u64::from(b'"'));
        let backslashes = word ^ (ONES * u64::from(b'\\'));
        let special = (quotes.wrapping_sub(ONES) & !quotes)
            | (backslashes.wrapping_sub(ONES) & !backslashes)
            | (word.wrapping_sub(ONES * 0x20) & !word);
        if special & HIGH_BITS != 0 {
            break;
        }
        at += 8;
    }
    at + bytes[at..]
        .iter()
        .position(is_special)
        .unwrap_or(bytes.len() - at)
}

pub fn obj_set(object: &mut Object, key: &str, value: Json) {
    if let Some(entry) = object.iter_mut().find(|(k, _)| k == key) {
        entry.1 = value;
        return;
    }
    let at = match array_index(key) {
        Some(index) => object
            .iter()
            .position(|(k, _)| array_index(k).is_none_or(|other| other > index))
            .unwrap_or(object.len()),
        None => object.len(),
    };
    object.insert(at, (key.to_owned(), value));
}

pub fn obj_get<'a>(object: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    object
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, value)| value)
}

pub fn obj_remove(object: &mut Object, key: &str) -> Option<Json> {
    let index = object.iter().position(|(k, _)| k == key)?;
    Some(object.remove(index).1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_order() {
        let text = r#"{"b":1,"a":[true,null,"x\né😀"],"c":{"z":0.1,"y":-2.5e-8}}"#;
        let value = parse(text).unwrap();
        assert_eq!(
            value.stringify(),
            r#"{"b":1,"a":[true,null,"x\né😀"],"c":{"z":0.1,"y":-2.5e-8}}"#
        );
        assert_eq!(parse("{}").unwrap().stringify_pretty(), "{}");
        assert_eq!(
            parse(r#"{"a":[1,{}]}"#).unwrap().stringify_pretty(),
            "{\n  \"a\": [\n    1,\n    {}\n  ]\n}"
        );
        assert!(parse("01").is_err() && parse("[1,]").is_err() && parse("{\"a\":1} x").is_err());
    }

    #[test]
    fn unicode_escapes_take_four_hex_digits() {
        assert_eq!(parse(r#""A""#), Ok(Json::str("A")));
        assert_eq!(parse(r#""😀""#), Ok(Json::str("😀")));
        for text in [r#""\u+041""#, r#""\u-041""#, r#""\u 041""#, r#""\u004G""#] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn parsed_objects_match_obj_set() {
        const KEYS: [&str; 12] = [
            "0",
            "1",
            "7",
            "10",
            "01",
            "4294967294",
            "4294967295",
            "a",
            "b",
            "",
            "-1",
            "1.0",
        ];
        let mut state: u64 = 1;
        let mut random = |bound: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) as usize % bound
        };
        for _ in 0..200 {
            let count = [0, 1, 5, 32, 33, 40, 100, 300][random(8)];
            let mut text = String::from("{");
            let mut expected = Object::new();
            for value in 0..count {
                let key = match random(3) {
                    0 => KEYS[random(KEYS.len())].to_owned(),
                    1 => random(2 * count + 1).to_string(),
                    _ => format!("k{}", random(count + 1)),
                };
                if value > 0 {
                    text.push(',');
                }
                text.push_str(&format!("\"{key}\":{value}"));
                obj_set(&mut expected, &key, Json::Num(value as f64));
            }
            text.push('}');
            assert_eq!(parse(&text), Ok(Json::Obj(expected)), "{text}");
        }
    }
}
