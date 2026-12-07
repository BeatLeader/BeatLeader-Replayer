//! A JSON field as JavaScript reads it: its truthiness, its text, a number.

use bsr_shell_core::json::Json;

pub(crate) fn is_truthy(value: Option<&Json>) -> bool {
    value.is_some_and(Json::truthy)
}

/// JS `String(value || '')`.
pub(crate) fn text_or_empty(value: Option<&Json>) -> String {
    truthy_text(value).unwrap_or_default()
}

/// JS `value ? String(value) : undefined`.
pub(crate) fn truthy_text(value: Option<&Json>) -> Option<String> {
    value.filter(|value| value.truthy()).map(Json::to_js_string)
}

/// JS `String(value)` of a field that is there ("null" for null), '' for a missing one.
pub(crate) fn defined_text(value: Option<&Json>) -> String {
    value.map_or_else(String::new, Json::to_js_string)
}

/// A number field; anything else is none.
pub(crate) fn number(value: Option<&Json>) -> Option<f64> {
    value.and_then(Json::as_f64)
}

/// A truthy number field.
pub(crate) fn truthy_number(value: Option<&Json>) -> Option<f64> {
    number(value).filter(|n| *n != 0.0 && !n.is_nan())
}
