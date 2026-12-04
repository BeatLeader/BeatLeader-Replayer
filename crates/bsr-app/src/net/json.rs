//! Lenient JSON replies: a missing, null or mistyped field reads as its default, as `value["a"].as_str()` chains do.
//! Every field of a reply struct goes through one of these helpers, so an object never fails to deserialize.

use serde::de::{DeserializeOwned, Deserializer};
use serde::Deserialize;
use serde_json::Value;

/// None for invalid JSON; a top level that is no object reads as the default.
pub(crate) fn parse<T: DeserializeOwned + Default>(bytes: &[u8]) -> Option<T> {
    serde_json::from_slice::<Value>(bytes).ok().map(from_value)
}

/// None for invalid JSON or a top level that is no array.
pub(crate) fn parse_list<T: DeserializeOwned + Default>(bytes: &[u8]) -> Option<Vec<T>> {
    opt_list_of(serde_json::from_slice::<Value>(bytes).ok()?)
}

pub(crate) fn from_value<T: DeserializeOwned + Default>(value: Value) -> T {
    if value.is_object() {
        T::deserialize(value).unwrap_or_default()
    } else {
        T::default()
    }
}

pub(crate) fn string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Value::deserialize(d)?.as_str().unwrap_or("").to_owned())
}

pub(crate) fn opt_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Value::deserialize(d)?.as_str().map(str::to_owned))
}

pub(crate) fn number<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Value::deserialize(d)?.as_f64().unwrap_or(0.0))
}

pub(crate) fn opt_number<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    Ok(Value::deserialize(d)?.as_f64())
}

pub(crate) fn opt_u64<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    Ok(Value::deserialize(d)?.as_u64())
}

/// A whole number that fits i64; else 0.
pub(crate) fn integer<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(Value::deserialize(d)?.as_i64().unwrap_or(0))
}

/// None when missing or null; anything else reads as an object (no object: the default).
pub(crate) fn opt_object<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = Value::deserialize(d)?;
    Ok((!value.is_null()).then(|| from_value(value)))
}

pub(crate) fn flag<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(Value::deserialize(d)?.as_bool().unwrap_or(false))
}

pub(crate) fn opt_bool<'de, D: Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    Ok(Value::deserialize(d)?.as_bool())
}

/// An id sent as a number or a string.
pub(crate) fn id<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(id_of(&Value::deserialize(d)?))
}

/// A string, or a whole number as its digits; else empty.
pub(crate) fn text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(id_of(&Value::deserialize(d)?).unwrap_or_default())
}

pub(crate) fn id_of(value: &Value) -> Option<String> {
    value
        .as_u64()
        .map(|n| n.to_string())
        .or_else(|| value.as_str().map(str::to_owned))
}

/// The field's value whenever the key is there, null included.
pub(crate) fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

pub(crate) fn object<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    Ok(from_value(Value::deserialize(d)?))
}

/// Elements that are no objects read as defaults; no array reads as empty.
pub(crate) fn list<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    Ok(opt_list_of(Value::deserialize(d)?).unwrap_or_default())
}

/// An array's elements as they are; no array reads as empty.
pub(crate) fn values<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Value>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Array(items) => items,
        _ => Vec::new(),
    })
}

/// None when it is no array.
pub(crate) fn opt_list<'de, D, T>(d: D) -> Result<Option<Vec<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    Ok(opt_list_of(Value::deserialize(d)?))
}

fn opt_list_of<T: DeserializeOwned + Default>(value: Value) -> Option<Vec<T>> {
    match value {
        Value::Array(items) => Some(items.into_iter().map(from_value).collect()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Song {
        #[serde(deserialize_with = "string")]
        name: String,
        #[serde(deserialize_with = "id")]
        id: Option<String>,
        #[serde(deserialize_with = "opt_number")]
        bpm: Option<f64>,
        #[serde(deserialize_with = "list")]
        parts: Vec<Song>,
        #[serde(deserialize_with = "present")]
        extra: Option<Value>,
    }

    #[test]
    fn reads_as_value_chains_do() {
        let s: Song = parse(
            br#"{"name": 5, "id": 12, "bpm": "x", "parts": [1, {"name": "a"}], "extra": null}"#,
        )
        .unwrap();
        assert_eq!(s.name, "");
        assert_eq!(s.id.as_deref(), Some("12"));
        assert_eq!(s.bpm, None);
        assert_eq!(s.parts.len(), 2);
        assert_eq!(s.parts[1].name, "a");
        assert_eq!(s.extra, Some(Value::Null));
        let s: Song = parse(b"[1, 2]").unwrap();
        assert!(s.name.is_empty() && s.id.is_none() && s.extra.is_none());
        assert!(parse::<Song>(b"{").is_none());
        let s: Song = parse(br#"{"id": "abc"}"#).unwrap();
        assert_eq!(s.id.as_deref(), Some("abc"));
    }
}
