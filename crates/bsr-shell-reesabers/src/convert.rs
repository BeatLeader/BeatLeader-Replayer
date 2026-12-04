use bsr_shell_core::json::Json;

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// JS WhiteSpace and LineTerminator.
fn is_js_space(c: char) -> bool {
    const SPACES: [char; 14] = [
        '\t', '\n', '\u{b}', '\u{c}', '\r', ' ', '\u{a0}', '\u{1680}', '\u{2028}', '\u{2029}',
        '\u{202f}', '\u{205f}', '\u{3000}', '\u{feff}',
    ];
    SPACES.contains(&c) || ('\u{2000}'..='\u{200a}').contains(&c)
}

pub(crate) fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

/// JS Number(string).
pub(crate) fn js_number_of(text: &str) -> f64 {
    let trimmed = js_trim(text);
    if trimmed.is_empty() {
        return 0.0;
    }
    match trimmed {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    if let &[b'0', prefix, _, ..] = trimmed.as_bytes() {
        let radix = match prefix {
            b'x' | b'X' => Some(16),
            b'o' | b'O' => Some(8),
            b'b' | b'B' => Some(2),
            _ => None,
        };
        if let Some(radix) = radix {
            let digits = &trimmed[2..];
            if !digits.chars().all(|c| c.is_digit(radix)) {
                return f64::NAN;
            }
            return u128::from_str_radix(digits, radix).map_or_else(
                |_| {
                    digits.chars().fold(0.0, |value, c| {
                        value * f64::from(radix) + f64::from(c.to_digit(radix).unwrap())
                    })
                },
                |value| value as f64,
            );
        }
    }
    // Rust's float grammar without inf / nan is StrDecimalLiteral's.
    let decimal = trimmed
        .bytes()
        .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'));
    if decimal {
        trimmed.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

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
            let n = js_number_of(text);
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
        Some(Json::Bool(b)) => *b,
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

pub(crate) fn strict_id(value: Option<&Json>) -> Option<f64> {
    match value {
        Some(Json::Num(n)) if is_id(*n) => Some(*n),
        _ => None,
    }
}
