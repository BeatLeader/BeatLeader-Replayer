use super::{is_js_whitespace, js_trim};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::number::tests::is_negative_zero;

    #[test]
    fn parse_float_as_javascript() {
        assert_eq!(js_parse_float("  12.5px"), 12.5);
        assert_eq!(js_parse_float("1e3x"), 1000.0);
        assert_eq!(js_parse_float("1ex"), 1.0);
        assert_eq!(js_parse_float(".5"), 0.5);
        assert!(js_parse_float("true").is_nan());
        assert!(js_parse_float("").is_nan());
        assert_eq!(js_parse_float("-Infinity"), f64::NEG_INFINITY);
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
}
