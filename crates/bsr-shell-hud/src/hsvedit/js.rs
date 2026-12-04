use bsr_shell_core::json::{obj_set, Json};
use bsr_shell_core::number::{js_parse_int, js_to_fixed};

/// JS Number(value); None is undefined.
pub fn to_number(value: Option<&Json>) -> f64 {
    match value {
        None => f64::NAN,
        Some(Json::Null) => 0.0,
        Some(Json::Bool(b)) => f64::from(u8::from(*b)),
        Some(Json::Num(n)) => *n,
        Some(Json::Str(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                0.0
            } else if let Some(hex) = trimmed
                .strip_prefix("0x")
                .or_else(|| trimmed.strip_prefix("0X"))
            {
                if !hex.is_empty() && hex.bytes().all(|c| c.is_ascii_hexdigit()) {
                    js_parse_int(hex, 16)
                } else {
                    f64::NAN
                }
            } else if trimmed == "Infinity" || trimmed == "+Infinity" {
                f64::INFINITY
            } else if trimmed == "-Infinity" {
                f64::NEG_INFINITY
            } else if trimmed
                .bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'))
            {
                trimmed.parse().unwrap_or(f64::NAN)
            } else {
                f64::NAN
            }
        }
        Some(Json::Arr(items)) if items.is_empty() => 0.0,
        Some(Json::Arr(items)) if items.len() == 1 => {
            to_number(Some(&Json::Str(items[0].to_js_string())))
        }
        Some(_) => f64::NAN,
    }
}

/// JS Math.min: NaN wins.
pub(super) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// JS Math.max: NaN wins.
pub(super) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// Number(value.toFixed(digits)).
pub(super) fn fixed_number(value: f64, digits: usize) -> f64 {
    if !value.is_finite() {
        return value;
    }
    js_to_fixed(value, digits).parse().unwrap_or(value)
}

/// JS `===`: objects and arrays compare by identity, so never equal here.
pub(super) fn strict_equal(a: Option<&Json>, b: Option<&Json>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(Json::Num(x)), Some(Json::Num(y))) => x == y,
        (Some(Json::Str(x)), Some(Json::Str(y))) => x == y,
        (Some(Json::Bool(x)), Some(Json::Bool(y))) => x == y,
        (Some(Json::Null), Some(Json::Null)) => true,
        _ => false,
    }
}

pub(super) fn threshold(item: &Json) -> f64 {
    to_number(item.get("threshold"))
}

pub(super) fn set(object: &mut Json, key: &str, value: Json) {
    if let Json::Obj(entries) = object {
        obj_set(entries, key, value);
    }
}

pub(super) fn list_mut<'a>(json: &'a mut Json, key: &str) -> Option<&'a mut Vec<Json>> {
    let Json::Obj(entries) = json else {
        return None;
    };
    match entries.iter_mut().find(|(k, _)| k == key) {
        Some((_, Json::Arr(items))) => Some(items),
        _ => None,
    }
}

pub(super) fn white() -> Json {
    Json::Arr(vec![Json::Num(1.0); 4])
}

pub(super) fn white_region() -> Json {
    Json::Obj(vec![
        ("threshold".into(), Json::Num(0.0)),
        ("text".into(), Json::str("%s")),
        ("color".into(), white()),
    ])
}
