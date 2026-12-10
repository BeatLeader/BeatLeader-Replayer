//! A setup document's values read leniently: numbers from text, clamped ranges, enum indices, preset and file ids.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_string_to_number, js_trim};

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// `typeof value === 'object'` for a value that isn't null.
pub(crate) fn is_object(value: &Json) -> bool {
    matches!(value, Json::Obj(_) | Json::Arr(_))
}

pub(crate) fn field<'a>(value: Option<&'a Json>, key: &str) -> Option<&'a Json> {
    value.and_then(|value| value.get(key))
}

pub(crate) fn number_or(value: Option<&Json>, default: f64) -> f64 {
    match value {
        Some(Json::Num(n)) if n.is_finite() => *n,
        Some(Json::Str(text)) if !js_trim(text).is_empty() => {
            let n = js_string_to_number(text);
            if n.is_finite() {
                n
            } else {
                default
            }
        }
        _ => default,
    }
}

pub(crate) fn clamped(value: Option<&Json>, low: f64, high: f64, default: f64) -> f64 {
    number_or(value, default).max(low).min(high)
}

pub(crate) fn is_integer(n: f64) -> bool {
    n.is_finite() && n.trunc() == n
}

pub(crate) fn enum_value(value: Option<&Json>) -> u8 {
    let n = number_or(value, 0.0);
    if is_integer(n) && (0.0..=3.0).contains(&n) {
        n as u8
    } else {
        0
    }
}

pub(crate) fn bool_or(value: Option<&Json>, default: bool) -> bool {
    match value {
        Some(Json::Bool(value)) => *value,
        _ => default,
    }
}

pub(crate) fn is_id(n: f64) -> bool {
    is_integer(n) && n > 0.0 && n <= MAX_SAFE_INTEGER
}

pub fn id_of(value: Option<&Json>) -> Option<f64> {
    let n = number_or(value, f64::NAN);
    is_id(n).then_some(n)
}

/// A local preset's id (a file or URL kept on this device): negative, so never a portal id.
pub fn is_local(id: f64) -> bool {
    is_integer(id) && (-MAX_SAFE_INTEGER..0.0).contains(&id)
}

/// A group's preset or file id: the portal's or a local preset's.
pub(crate) fn group_id_of(value: Option<&Json>) -> Option<f64> {
    let n = number_or(value, f64::NAN);
    (is_id(n) || is_local(n)).then_some(n)
}

pub(crate) fn strict_id(value: Option<&Json>) -> Option<f64> {
    match value {
        Some(Json::Num(n)) if is_id(*n) => Some(*n),
        _ => None,
    }
}
