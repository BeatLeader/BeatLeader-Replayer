use bsr_shell_core::json::Json;
use bsr_shell_core::settings::Settings;

/// JS `value || fallback` on a number.
pub(crate) fn js_or(value: f64, fallback: f64) -> f64 {
    if value.is_nan() || value == 0.0 {
        fallback
    } else {
        value
    }
}

pub(crate) fn if_nan(value: f64, fallback: f64) -> f64 {
    if value.is_nan() {
        fallback
    } else {
        value
    }
}

pub(crate) fn not_false(settings: &Settings, key: &str) -> bool {
    settings.get(key) != Some(&Json::Bool(false))
}

/// A JS lookup object also resolves Object.prototype's names (NaN as a number).
const PROTOTYPE_NAMES: [&str; 12] = [
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
    "__proto__",
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
];

pub(crate) fn lookup(value: Option<&Json>, table: &[(&str, f64)]) -> Option<f64> {
    let name = value?.to_js_string();
    table
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, number)| *number)
        .or_else(|| PROTOTYPE_NAMES.contains(&name.as_str()).then_some(f64::NAN))
}

/// A setting's value as a number from a lookup table. An unknown value (missing, or a prototype name) falls back to
/// the setting's default value, which every table lists.
pub(crate) fn lookup_setting(settings: &Settings, key: &str, table: &[(&str, f64)]) -> f64 {
    lookup(settings.get(key), table)
        .or_else(|| lookup(Some(&Json::str(&settings.default_str(key))), table))
        .expect("the setting's default is in the table")
}

pub(crate) fn text_or_empty(value: Option<&Json>) -> String {
    value
        .filter(|value| value.truthy())
        .map_or_else(String::new, Json::to_js_string)
}

pub(crate) fn is_hex_color(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].bytes().all(|c| c.is_ascii_hexdigit())
}
