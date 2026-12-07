//! Numbers and texts as JavaScript reads and writes them.

mod parse;

pub use parse::{js_parse_float, js_parse_int, js_string_to_number};

/// JS Number.prototype.toString().
pub fn js_number(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n.is_infinite() {
        let infinity = if n > 0.0 { "Infinity" } else { "-Infinity" };
        return infinity.into();
    }
    if n == 0.0 {
        return "0".into();
    }
    if (1e-6..1e21).contains(&n.abs()) {
        // Rust's Display is JS's here: the shortest round-trip digits, never exponential.
        return format!("{n}");
    }
    let exponential = format!("{n:e}");
    match exponential.split_once('e') {
        // JavaScript always writes the exponent's sign.
        Some((mantissa, exponent)) if !exponent.starts_with('-') => {
            format!("{mantissa}e+{exponent}")
        }
        _ => exponential,
    }
}

/// JS WhiteSpace and LineTerminator (trim, `\s`, parseFloat, parseInt, Number): unlike char::is_whitespace, U+FEFF
/// is one and U+0085 is not.
pub fn is_js_whitespace(c: char) -> bool {
    const SPACES: [char; 14] = [
        '\t', '\n', '\u{b}', '\u{c}', '\r', ' ', '\u{a0}', '\u{1680}', '\u{2028}', '\u{2029}',
        '\u{202f}', '\u{205f}', '\u{3000}', '\u{feff}',
    ];
    SPACES.contains(&c) || ('\u{2000}'..='\u{200a}').contains(&c)
}

/// JS String.prototype.trim.
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// JS Math.round: halves round up; [-0.5, -0] gives -0.
pub fn js_round(x: f64) -> f64 {
    if x.is_sign_negative() && x >= -0.5 {
        return -0.0;
    }
    let floor = x.floor();
    if x - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// JS Math.max: NaN wins, +0 over -0.
pub fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() {
            b
        } else {
            a
        }
    } else if a > b {
        a
    } else {
        b
    }
}

/// JS Math.min: NaN wins, -0 under +0.
pub fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() {
            a
        } else {
            b
        }
    } else if a < b {
        a
    } else {
        b
    }
}

/// JS ToUint32 (`>>> 0`).
pub fn to_uint32(v: f64) -> u32 {
    if !v.is_finite() {
        return 0;
    }
    v.trunc().rem_euclid(4_294_967_296.0) as u32
}

/// JS `| 0`.
pub fn to_int32(v: f64) -> i32 {
    to_uint32(v) as i32
}

/// JS toFixed: ties away from zero; -0 has no sign.
pub fn js_to_fixed(n: f64, digits: usize) -> String {
    if !n.is_finite() || n.abs() >= 1e21 {
        return js_number(n);
    }
    let magnitude = n.abs();
    // Rust rounds an exact midpoint to even: one ulp up rounds it away from zero.
    let exact = format!("{magnitude:.90}");
    let dot = exact.find('.').unwrap_or(exact.len());
    let rest = exact.as_bytes().get(dot + 1 + digits..).unwrap_or(&[]);
    let is_tie = rest.first() == Some(&b'5') && rest[1..].iter().all(|&c| c == b'0');
    let rounded = if is_tie {
        f64::from_bits(magnitude.to_bits() + 1)
    } else {
        magnitude
    };
    let fixed = format!("{:.*}", digits, rounded);
    if n < 0.0 {
        format!("-{fixed}")
    } else {
        fixed
    }
}

/// The page's times: '1:01', '4:03:59'; `precise` adds the milliseconds ('1:01.250'). Negative and non-finite: 0.
pub fn format_seconds(time: f64, precise: bool) -> String {
    let time = if time.is_finite() && time >= 0.0 {
        time
    } else {
        0.0
    };
    let hours = to_int32(time / 3600.0);
    let minutes = to_int32((time % 3600.0) / 60.0);
    let seconds = to_int32(time) % 60;
    let mut text = String::new();
    if hours > 0 {
        text += &format!("{hours}:{}", if minutes < 10 { "0" } else { "" });
    }
    text += &format!("{minutes}:{}{seconds}", if seconds < 10 { "0" } else { "" });
    if precise {
        let millis = js_round((time - time.floor()) * 1000.0);
        text += &format!(".{:0>3}", js_number(millis));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn is_negative_zero(n: f64) -> bool {
        n == 0.0 && n.is_sign_negative()
    }

    #[test]
    fn numbers_as_javascript() {
        for (n, text) in [
            (0.3, "0.3"),
            (1.0, "1"),
            (-0.0, "0"),
            (100.0, "100"),
            (1e21, "1e+21"),
            (1.5e-7, "1.5e-7"),
            (1e-7, "1e-7"),
            (1e-6, "0.000001"),
            (123456789012.5, "123456789012.5"),
            (0.1 + 0.2, "0.30000000000000004"),
        ] {
            assert_eq!(js_number(n), text, "{n}");
        }
    }

    #[test]
    fn whitespace_as_javascript() {
        const SPACES: [u32; 25] = [
            0x9, 0xa, 0xb, 0xc, 0xd, 0x20, 0xa0, 0x1680, 0x2000, 0x2001, 0x2002, 0x2003, 0x2004,
            0x2005, 0x2006, 0x2007, 0x2008, 0x2009, 0x200a, 0x2028, 0x2029, 0x202f, 0x205f, 0x3000,
            0xfeff,
        ];
        for c in (0..=0xffff).filter_map(char::from_u32) {
            let code = u32::from(c);
            assert_eq!(is_js_whitespace(c), SPACES.contains(&code), "U+{code:04X}");
        }
        assert_eq!(js_trim("\u{feff} x\u{3000}\u{2029}"), "x");
        assert_eq!(js_trim("\u{85}x\u{180e}"), "\u{85}x\u{180e}");
        assert!(js_parse_float("\u{85}1").is_nan());
        assert_eq!(js_parse_float("\u{feff}1.5"), 1.5);
        assert!(js_parse_float("\u{180e}1").is_nan());
        assert_eq!(js_parse_float("\u{3000}-2e1x"), -20.0);
        assert!(js_parse_int("\u{85}7", 10).is_nan());
        assert_eq!(js_parse_int("\u{2028}7", 10), 7.0);
        assert_eq!(js_parse_int("\u{feff}ff", 16), 255.0);
    }

    #[test]
    fn round_as_javascript() {
        for x in [-0.4, -0.5, -0.0, -1e-300, -0.49999999999999994] {
            assert!(is_negative_zero(js_round(x)), "{x}");
        }
        for (x, expected) in [
            (-0.5000000000000001, -1.0),
            (0.49999999999999994, 0.0),
            (0.5, 1.0),
            (2.5, 3.0),
            (-2.5, -2.0),
            (-1.5, -1.0),
            (4503599627370497.0, 4503599627370497.0),
            (-4503599627370497.0, -4503599627370497.0),
            (f64::NEG_INFINITY, f64::NEG_INFINITY),
        ] {
            assert_eq!(js_round(x).to_bits(), f64::to_bits(expected), "{x}");
        }
        assert!(js_round(f64::NAN).is_nan());
    }

    #[test]
    fn max_min_as_javascript() {
        assert!(js_max(f64::NAN, 1.0).is_nan() && js_max(1.0, f64::NAN).is_nan());
        assert!(js_min(f64::NAN, 1.0).is_nan() && js_min(1.0, f64::NAN).is_nan());
        for (a, b) in [(-0.0, 0.0), (0.0, -0.0)] {
            assert!(js_max(a, b).is_sign_positive() && is_negative_zero(js_min(a, b)));
        }
        assert!(is_negative_zero(js_max(-0.0, -0.0)) && is_negative_zero(js_min(-0.0, -0.0)));
        assert_eq!((js_max(2.0, 3.0), js_min(2.0, 3.0)), (3.0, 2.0));
        assert_eq!(
            (
                js_max(f64::NEG_INFINITY, -1.0),
                js_min(f64::NEG_INFINITY, -1.0)
            ),
            (-1.0, f64::NEG_INFINITY)
        );
    }
}
