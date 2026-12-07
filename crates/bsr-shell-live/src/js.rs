//! How the page's code reads a server value it does not check: a template literal's text, an element's text, `===`,
//! `>`, a number.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_string_to_number;

/// `${value}` and `String(value)`: "undefined" for a missing value.
pub(crate) fn tpl(value: Option<&Json>) -> String {
    value.map_or_else(|| "undefined".into(), Json::to_js_string)
}

/// An element's text set from the value: null and undefined write none.
pub(crate) fn dom_text(value: Option<&Json>) -> String {
    match value {
        None | Some(Json::Null) => String::new(),
        Some(v) => v.to_js_string(),
    }
}

pub(crate) fn truthy(value: Option<&Json>) -> bool {
    value.is_some_and(Json::truthy)
}

/// `value[key]` when JavaScript reads it as present.
pub(crate) fn present<'a>(value: Option<&'a Json>, key: &str) -> Option<&'a Json> {
    value?.get(key).filter(|v| v.truthy())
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
pub(crate) fn number(value: Option<&Json>) -> f64 {
    match value {
        None => f64::NAN,
        Some(Json::Null) => 0.0,
        Some(Json::Bool(b)) => f64::from(u8::from(*b)),
        Some(Json::Num(n)) => *n,
        Some(Json::Str(s)) => js_string_to_number(s),
        Some(v @ Json::Arr(_)) => js_string_to_number(&v.to_js_string()),
        Some(Json::Obj(_)) => f64::NAN,
    }
}

/// `a > b`: two texts compare by UTF-16 code units, anything else as numbers.
pub(crate) fn greater(a: Option<&Json>, b: Option<&Json>) -> bool {
    match (a, b) {
        (Some(Json::Str(x)), Some(Json::Str(y))) => x.encode_utf16().cmp(y.encode_utf16()).is_gt(),
        _ => number(a) > number(b),
    }
}

/// String.prototype.slice(0, n) in UTF-16 code units (a pair cut in two keeps a replacement character).
pub(crate) fn utf16_slice(text: &str, n: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().take(n).collect();
    String::from_utf16_lossy(&units)
}
