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

fn skip_digits(bytes: &[u8], from: usize) -> usize {
    from + bytes[from..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count()
}

pub fn js_parse_float(text: &str) -> f64 {
    let text = text.trim_start_matches(is_js_whitespace);
    let bytes = text.as_bytes();
    let mut end = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        end += 1;
    }
    if text[end..].starts_with("Infinity") {
        return if bytes.first() == Some(&b'-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let integer_start = end;
    end = skip_digits(bytes, end);
    let mut mantissa_digits = end - integer_start;
    if bytes.get(end) == Some(&b'.') {
        let dot = end;
        let fraction_start = dot + 1;
        end = skip_digits(bytes, fraction_start);
        mantissa_digits += end - fraction_start;
        if mantissa_digits == 0 {
            end = dot;
        }
    }
    if mantissa_digits == 0 {
        return f64::NAN;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let mut exponent_start = end + 1;
        if matches!(bytes.get(exponent_start), Some(b'+' | b'-')) {
            exponent_start += 1;
        }
        let exponent_end = skip_digits(bytes, exponent_start);
        if exponent_end > exponent_start {
            end = exponent_end;
        }
    }
    // Rust's parser takes "1." and ".5" as parseFloat does.
    text[..end].parse::<f64>().unwrap_or(f64::NAN)
}

/// JS parseInt(text, radix), radix 2..=36.
pub fn js_parse_int(text: &str, radix: u32) -> f64 {
    let text = text.trim_start_matches(is_js_whitespace);
    let (negative, mut digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    if radix == 16 {
        digits = digits
            .strip_prefix("0x")
            .or_else(|| digits.strip_prefix("0X"))
            .unwrap_or(digits);
    }
    let count = digits
        .bytes()
        .take_while(|&b| char::from(b).is_digit(radix))
        .count();
    let digits = &digits[..count];
    if digits.is_empty() {
        return f64::NAN;
    }
    let magnitude = match radix {
        // str::parse is correctly rounded, as V8's Strtod.
        10 => digits.parse().unwrap_or(f64::NAN),
        2 | 4 | 8 | 16 | 32 => power_of_two_radix_value(digits, radix),
        _ => chunked_radix_value(digits, radix),
    };
    if negative {
        -magnitude
    } else {
        magnitude
    }
}

const SIGNIFICAND_BITS: u32 = 53;

fn digit_values(digits: &str, radix: u32) -> impl Iterator<Item = u32> + '_ {
    digits
        .bytes()
        .map(move |b| char::from(b).to_digit(radix).unwrap_or(0))
        .skip_while(|&value| value == 0)
}

/// 2^exponent; infinity past f64's range.
fn power_of_two(exponent: u64) -> f64 {
    const BIAS: u64 = 1023;
    const FRACTION_BITS: u32 = 52;
    if exponent > BIAS {
        f64::INFINITY
    } else {
        f64::from_bits((exponent + BIAS) << FRACTION_BITS)
    }
}

/// The exact value of digits in a radix 2^k, rounded half to even at any length (V8's InternalStringToIntDouble).
fn power_of_two_radix_value(digits: &str, radix: u32) -> f64 {
    let bits_per_digit = radix.trailing_zeros();
    let mut values = digit_values(digits, radix);
    let mut significand: u64 = 0;
    for value in values.by_ref() {
        significand = (significand << bits_per_digit) | u64::from(value);
        if significand >> SIGNIFICAND_BITS != 0 {
            break;
        }
    }
    let overflow = significand >> SIGNIFICAND_BITS;
    if overflow == 0 {
        return significand as f64;
    }
    let dropped_bits = u64::BITS - overflow.leading_zeros();
    let dropped = significand & ((1 << dropped_bits) - 1);
    let half = 1 << (dropped_bits - 1);
    significand >>= dropped_bits;
    let mut exponent = u64::from(dropped_bits);
    let mut zero_tail = true;
    for value in values {
        zero_tail &= value == 0;
        exponent += u64::from(bits_per_digit);
    }
    if dropped > half || (dropped == half && ((significand & 1) == 1 || !zero_tail)) {
        significand += 1;
    }
    if significand >> SIGNIFICAND_BITS != 0 {
        significand >>= 1;
        exponent += 1;
    }
    significand as f64 * power_of_two(exponent)
}

/// V8's loop for the other radixes: 32-bit chunks folded into a double, an approximation past 2^53 the spec allows.
fn chunked_radix_value(digits: &str, radix: u32) -> f64 {
    const MAXIMUM_MULTIPLIER: u32 = u32::MAX / 36;
    let mut values = digit_values(digits, radix).peekable();
    let mut result = 0.0;
    while values.peek().is_some() {
        let (mut part, mut multiplier) = (0u32, 1u32);
        while let Some(&value) = values.peek() {
            let next_multiplier = multiplier * radix;
            if next_multiplier > MAXIMUM_MULTIPLIER {
                break;
            }
            part = part * radix + value;
            multiplier = next_multiplier;
            values.next();
        }
        result = result * f64::from(multiplier) + f64::from(part);
    }
    result
}

/// JS Number(text): the spec's StringToNumber.
pub fn js_string_to_number(text: &str) -> f64 {
    let text = js_trim(text);
    if text.is_empty() {
        return 0.0;
    }
    let radix = match text.as_bytes() {
        [b'0', b'x' | b'X', _, ..] => Some(16),
        [b'0', b'o' | b'O', _, ..] => Some(8),
        [b'0', b'b' | b'B', _, ..] => Some(2),
        _ => None,
    };
    if let Some(radix) = radix {
        let digits = &text[2..];
        return if digits.chars().all(|c| c.is_digit(radix)) {
            power_of_two_radix_value(digits, radix)
        } else {
            f64::NAN
        };
    }
    if text.strip_prefix(['+', '-']).unwrap_or(text) == "Infinity" {
        return if text.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    // Rust's float grammar without inf / nan is StrDecimalLiteral's.
    let decimal = text
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'));
    if decimal {
        text.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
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

    fn is_negative_zero(n: f64) -> bool {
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
        assert_eq!(js_parse_float("  12.5px"), 12.5);
        assert_eq!(js_parse_float("1e3x"), 1000.0);
        assert_eq!(js_parse_float("1ex"), 1.0);
        assert_eq!(js_parse_float(".5"), 0.5);
        assert!(js_parse_float("true").is_nan());
        assert!(js_parse_float("").is_nan());
        assert_eq!(js_parse_float("-Infinity"), f64::NEG_INFINITY);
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
    fn parse_int_as_v8() {
        let bits = |text: &str, radix| js_parse_int(text, radix).to_bits();
        let long =
            |head: &str, zeros: usize, tail: &str| format!("{head}{}{tail}", "0".repeat(zeros));
        for (text, radix, expected) in [
            (
                "123456789012345678901234567890".to_owned(),
                10,
                0x45f8_ee90_ff6c_373e,
            ),
            ("9007199254740993".to_owned(), 10, 0x4340_0000_0000_0000),
            (long("1", 400, ""), 10, 0x7ff0_0000_0000_0000),
            ("5e3019a09f999a6b7".to_owned(), 16, 0x4417_8c06_6827_e667),
            ("20000000000001".to_owned(), 16, 0x4340_0000_0000_0000),
            ("20000000000003".to_owned(), 16, 0x4340_0000_0000_0002),
            ("200000000000011".to_owned(), 16, 0x4380_0000_0000_0001),
            (long("20000000000001", 28, "1"), 16, 0x4a80_0000_0000_0001),
            ("0x1fffffffffffff7ff".to_owned(), 16, 0x43ff_ffff_ffff_ffff),
            ("f".repeat(300), 16, 0x7ff0_0000_0000_0000),
            (long("", 40, "1f"), 16, 0x403f_0000_0000_0000),
            (long(&long("1", 52, "1"), 40, "1"), 2, 0x45d0_0000_0000_0001),
            (long(&long("1", 52, "1"), 40, ""), 2, 0x45c0_0000_0000_0000),
            ("7".repeat(30), 8, 0x4590_0000_0000_0000),
            ("3".repeat(40), 4, 0x44f0_0000_0000_0000),
            ("vvvvvvvvvvvvvvvv".to_owned(), 32, 0x44f0_0000_0000_0000),
            (
                "12345678901234567890abc".to_owned(),
                36,
                0x470c_3d44_ca2c_2ffd,
            ),
            (
                "00012345678901234567890abc".to_owned(),
                36,
                0x470c_3d44_ca2c_2ffd,
            ),
            ("zzzzzzzzzzzzzzzzzzzz".to_owned(), 36, 0x4665_1716_8a45_23fd),
            ("2".repeat(40), 3, 0x43e5_1716_8a45_23fd),
            ("-0x1f".to_owned(), 16, 0xc03f_0000_0000_0000),
            ("  +42abc".to_owned(), 10, 0x4045_0000_0000_0000),
            ("0x1g".to_owned(), 16, 0x3ff0_0000_0000_0000),
            ("  -0XfF".to_owned(), 16, 0xc06f_e000_0000_0000),
            ("0x10".to_owned(), 10, 0),
            ("Z".to_owned(), 36, 0x4041_8000_0000_0000),
            ("10".to_owned(), 2, 0x4000_0000_0000_0000),
        ] {
            assert_eq!(bits(&text, radix), expected, "{text} in radix {radix}");
        }
        for (text, radix) in [("-0", 10), ("-000", 10), ("-0x0", 16)] {
            assert!(is_negative_zero(js_parse_int(text, radix)), "{text}");
        }
        for (text, radix) in [("0x", 16), ("-", 10), ("0X", 16), ("z1", 35)] {
            assert!(js_parse_int(text, radix).is_nan(), "{text}");
        }
    }

    #[test]
    fn string_to_number_as_javascript() {
        for (text, expected) in [
            ("", 0.0),
            (" \n\t", 0.0),
            ("0x1F", 31.0),
            ("0X1f", 31.0),
            ("0o17", 15.0),
            ("0O17", 15.0),
            ("0b101", 5.0),
            ("0B11", 3.0),
            ("1e3", 1000.0),
            (".5", 0.5),
            ("5.", 5.0),
            ("+.5", 0.5),
            ("-.5e-1", -0.05),
            ("+Infinity", f64::INFINITY),
            ("-Infinity", f64::NEG_INFINITY),
            ("Infinity", f64::INFINITY),
            ("\u{feff} 12 \u{2029}", 12.0),
            ("1e400", f64::INFINITY),
            ("1e-400", 0.0),
            ("00012", 12.0),
            ("0.1e+2", 10.0),
            ("1.7976931348623158e308", f64::MAX),
        ] {
            assert_eq!(js_string_to_number(text), expected, "{text:?}");
        }
        let fs = "f".repeat(40);
        let ones = "1".repeat(70);
        let sevens = "7".repeat(50);
        for (text, expected) in [
            (format!("0x{fs}"), 0x49f0_0000_0000_0000),
            (format!("0b{ones}"), 0x4450_0000_0000_0000),
            (format!("0o{sevens}"), 0x4950_0000_0000_0000),
            ("0x1fffffffffffff7ff".to_owned(), 0x43ff_ffff_ffff_ffff),
            ("0x10000000000000180".to_owned(), 0x43f0_0000_0000_0000),
            (
                "123456789012345678901234567890".to_owned(),
                0x45f8_ee90_ff6c_373e,
            ),
            (format!("0x{}", "f".repeat(300)), 0x7ff0_0000_0000_0000),
        ] {
            assert_eq!(js_string_to_number(&text).to_bits(), expected, "{text}");
        }
        assert!(is_negative_zero(js_string_to_number("-0")));
        for text in [
            "-0x10",
            "+0x10",
            "0x",
            "0b2",
            "0o8",
            ".",
            "infinity",
            "inf",
            "NaN",
            "1_000",
            "\u{85} 1",
            "\u{180e}1",
            "12px",
            "1 2",
            "+-1",
            "0x1.5",
            "1e",
            "e1",
        ] {
            assert!(js_string_to_number(text).is_nan(), "{text:?}");
        }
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
