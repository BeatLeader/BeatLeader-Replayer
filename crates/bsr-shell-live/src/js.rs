//! A server value read as JavaScript reads one it does not check.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_string_to_number;

/// An element's text set from the value: null and undefined write none.
pub(crate) fn dom_text(value: Option<&Json>) -> String {
    match value {
        None | Some(Json::Null) => String::new(),
        Some(value) => value.to_js_string(),
    }
}

pub(crate) fn truthy(value: Option<&Json>) -> bool {
    value.is_some_and(Json::truthy)
}

/// `value[key]` when JavaScript reads it as present.
pub(crate) fn present<'a>(value: Option<&'a Json>, key: &str) -> Option<&'a Json> {
    value?.get(key).filter(|field| field.truthy())
}

/// `===` of two values read from JSON (an object or an array is only itself, never another one parsed).
pub(crate) fn strict_eq(a: Option<&Json>, b: Option<&Json>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(Json::Null), Some(Json::Null)) => true,
        (Some(Json::Bool(x)), Some(Json::Bool(y))) => x == y,
        (Some(Json::Num(x)), Some(Json::Num(y))) => x == y,
        (Some(Json::Str(x)), Some(Json::Str(y))) => x == y,
        _ => false,
    }
}

/// ToNumber.
pub(crate) fn to_number(value: Option<&Json>) -> f64 {
    match value {
        None => f64::NAN,
        Some(Json::Null) => 0.0,
        Some(Json::Bool(value)) => f64::from(u8::from(*value)),
        Some(Json::Num(n)) => *n,
        Some(Json::Str(text)) => js_string_to_number(text),
        Some(array @ Json::Arr(_)) => js_string_to_number(&array.to_js_string()),
        Some(Json::Obj(_)) => f64::NAN,
    }
}

/// `a > b`: two texts compare by UTF-16 code units, anything else as numbers.
pub(crate) fn greater(a: Option<&Json>, b: Option<&Json>) -> bool {
    match (a, b) {
        (Some(Json::Str(x)), Some(Json::Str(y))) => x.encode_utf16().cmp(y.encode_utf16()).is_gt(),
        _ => to_number(a) > to_number(b),
    }
}

/// String.prototype.slice(0, n) in UTF-16 code units (a pair cut in two keeps a replacement character).
pub(crate) fn utf16_slice(text: &str, n: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().take(n).collect();
    String::from_utf16_lossy(&units)
}
