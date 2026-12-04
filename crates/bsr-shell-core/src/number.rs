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

fn trim_start_whitespace(text: &str) -> &str {
    text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

fn skip_digits(bytes: &[u8], from: usize) -> usize {
    from + bytes[from..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count()
}

pub fn js_parse_float(text: &str) -> f64 {
    let text = trim_start_whitespace(text);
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

/// JS parseInt(text, radix) for radix 10 or 16.
pub fn js_parse_int(text: &str, radix: u32) -> f64 {
    let text = trim_start_whitespace(text);
    let (negative, mut digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    if radix == 16 && (digits.starts_with("0x") || digits.starts_with("0X")) {
        digits = &digits[2..];
    }
    let values: Vec<u32> = digits.chars().map_while(|c| c.to_digit(radix)).collect();
    if values.is_empty() {
        return f64::NAN;
    }
    let magnitude = values
        .iter()
        .fold(0f64, |value, &digit| value * radix as f64 + digit as f64);
    if negative {
        -magnitude
    } else {
        magnitude
    }
}

/// JS Math.round: halves round up.
pub fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
