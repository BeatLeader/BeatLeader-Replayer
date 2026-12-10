//! Safari 26's WGSL front end rejects two f32 literal forms that Safari 27 accepts: digits only above i64::MAX
//! (`100000000000000000000f`) and a value that rounds to an f64 above f32::MAX (`3.4028235e38f`). An unsuffixed
//! literal used as f32 fails the same way ("cannot be represented as 'f32'").

use std::ops::Range;

/// `value` (finite) with the `f` suffix: its shortest form, or its exact value's exponent form where the shortest
/// one rounds above f32::MAX.
pub fn f32_literal(value: f32) -> String {
    debug_assert!(value.is_finite());
    let shortest = format!("{value:?}");
    if above_f32_max(&shortest) {
        format!("{:e}f", f64::from(value))
    } else {
        format!("{shortest}f")
    }
}

/// `wgsl` with every rejected `f` literal written by [`f32_literal`].
pub fn rewrite_rejected(wgsl: &str) -> String {
    let mut out = String::with_capacity(wgsl.len());
    let mut copied = 0;
    for literal in literals(wgsl).filter(|l| l.rejected() && l.suffix == Some(b'f')) {
        let Ok(value) = wgsl[literal.body.clone()].parse::<f32>() else {
            continue;
        };
        if !value.is_finite() {
            continue;
        }
        out.push_str(&wgsl[copied..literal.body.start]);
        out.push_str(&f32_literal(value));
        copied = literal.body.end + 1;
    }
    out.push_str(&wgsl[copied..]);
    out
}

/// The literals of `wgsl` Safari 26 rejects, as written.
pub fn rejected(wgsl: &str) -> Vec<&str> {
    literals(wgsl)
        .filter(Literal::rejected)
        .map(|l| &wgsl[l.text])
        .collect()
}

struct Literal<'a> {
    text: Range<usize>,
    body: Range<usize>,
    body_text: &'a str,
    hex: bool,
    digits_only: bool,
    suffix: Option<u8>,
}

impl Literal<'_> {
    fn rejected(&self) -> bool {
        if self.hex || !matches!(self.suffix, None | Some(b'f')) {
            return false;
        }
        (self.digits_only && self.body_text.parse::<i64>().is_err())
            || above_f32_max(self.body_text)
    }
}

fn above_f32_max(decimal: &str) -> bool {
    decimal
        .parse::<f64>()
        .is_ok_and(|v| v.abs() > f64::from(f32::MAX))
}

fn literals(wgsl: &str) -> impl Iterator<Item = Literal<'_>> {
    let bytes = wgsl.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < bytes.len() {
            let c = bytes[i];
            let next = bytes.get(i + 1).copied();
            if c == b'/' && next == Some(b'/') {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            } else if c == b'/' && next == Some(b'*') {
                i = block_comment_end(bytes, i);
            } else if c.is_ascii_alphabetic() || c == b'_' {
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
            } else if c.is_ascii_digit() || (c == b'.' && next.is_some_and(|n| n.is_ascii_digit()))
            {
                let literal = literal_at(wgsl, i);
                i = literal.text.end;
                return Some(literal);
            } else {
                i += 1;
            }
        }
        None
    })
}

/// WGSL block comments nest.
fn block_comment_end(bytes: &[u8], start: usize) -> usize {
    let mut depth = 0;
    let mut i = start;
    while i < bytes.len() {
        match (bytes[i], bytes.get(i + 1)) {
            (b'/', Some(b'*')) => {
                depth += 1;
                i += 2;
            }
            (b'*', Some(b'/')) => {
                depth -= 1;
                i += 2;
                if depth == 0 {
                    return i;
                }
            }
            _ => i += 1,
        }
    }
    i
}

fn literal_at(wgsl: &str, start: usize) -> Literal<'_> {
    let bytes = wgsl.as_bytes();
    let at = |i: usize| bytes.get(i).copied().unwrap_or(0);
    let hex = at(start) == b'0' && matches!(at(start + 1), b'x' | b'X');
    let mut i = start;
    let mut digits_only = true;
    if hex {
        i += 2;
        while at(i).is_ascii_hexdigit() || at(i) == b'.' {
            i += 1;
        }
        if matches!(at(i), b'p' | b'P') {
            i += 1;
            if matches!(at(i), b'+' | b'-') {
                i += 1;
            }
            while at(i).is_ascii_digit() {
                i += 1;
            }
        }
    } else {
        while at(i).is_ascii_digit() {
            i += 1;
        }
        if at(i) == b'.' {
            digits_only = false;
            i += 1;
            while at(i).is_ascii_digit() {
                i += 1;
            }
        }
        let exponent_digits = if matches!(at(i + 1), b'+' | b'-') {
            i + 2
        } else {
            i + 1
        };
        if matches!(at(i), b'e' | b'E') && at(exponent_digits).is_ascii_digit() {
            digits_only = false;
            i = exponent_digits;
            while at(i).is_ascii_digit() {
                i += 1;
            }
        }
    }
    let body = start..i;
    let suffix = matches!(at(i), b'f' | b'h' | b'i' | b'u').then(|| at(i));
    let end = i + usize::from(suffix.is_some());
    Literal {
        text: start..end,
        body: body.clone(),
        body_text: &wgsl[body],
        hex,
        digits_only,
        suffix,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compute(literal: &str) -> String {
        format!("@compute @workgroup_size(1) fn main() {{\n    let x: f32 = {literal};\n}}\n")
    }

    #[test]
    fn safari26_verdicts() {
        // compiled on an iPad, Safari 26.6.3
        let rejected_forms = [
            "100000000000000000000f",
            "9223372036854775808f",
            "10000000000000000000f",
            "18446744073709551616f",
            "340282350000000000000000000000000000000f",
            "340282346638528859811704183484516925440f",
            "3.4028235e38f",
            "3.40282347e38f",
            "3.4028234663852890e38f",
            "3.402823466385289e38f",
            "3.4028236e38f",
            "1e39f",
            "3.4028235e38",
            "340282350000000000000000000000000000000.0",
            "9223372036854775808",
        ];
        let accepted_forms = [
            "9223372036854775807f",
            "1000000000000000000f",
            "100000000000000000000.0f",
            "1e20f",
            "1.0000000200408773e20f",
            "340282346638528859811704183484516925440.0f",
            "3.4028234663852886e38f",
            "3.4028234663852887e38f",
            "3.4028234e38f",
            "0x1p+127f",
            "0x1.fffffep+127f",
            "1e-45f",
            "0.000000000000000000000000000000000000000000001f",
            "1.1754942e-38f",
            "0.10000000149011612f",
            "16777217f",
            "0f",
            "3.4028234663852886e38",
            "1e20",
            "9223372036854775807",
        ];
        for form in rejected_forms {
            assert_eq!(rejected(&compute(form)), [form], "{form}");
        }
        for form in accepted_forms {
            assert!(rejected(&compute(form)).is_empty(), "{form}");
        }
    }

    #[test]
    fn identifiers_and_comments_hold_no_literals() {
        let wgsl = "// 100000000000000000000f\n/* 3.4028235e38f /* nested */ 1e39f */\nlet t100000000000000000000f = vec4f(0.5);";
        assert!(rejected(wgsl).is_empty());
        assert_eq!(
            literals(wgsl).map(|l| &wgsl[l.text]).collect::<Vec<_>>(),
            ["0.5"]
        );
    }

    #[test]
    fn rewritten_literals_keep_their_value() {
        let wgsl = "let a = -100000000000000000000f; let b = vec2f(340282350000000000000000000000000000000f, 1f);";
        let rewritten = rewrite_rejected(wgsl);
        assert_eq!(
            rewritten,
            "let a = -1e20f; let b = vec2f(3.4028234663852886e38f, 1f);"
        );
        assert!(rejected(&rewritten).is_empty());
    }

    fn sample_values() -> impl Iterator<Item = f32> {
        let mut seed = 0x2545_f491_u32;
        let random = std::iter::from_fn(move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            Some(f32::from_bits(seed))
        });
        let edges = (0..=254u32).flat_map(|exponent| {
            [0, 1, 0x40_0000, 0x7f_fffe, 0x7f_ffff]
                .map(|mantissa| f32::from_bits(exponent << 23 | mantissa))
        });
        edges
            .chain(random.take(200_000))
            .filter(|v| v.is_finite())
            .flat_map(|v| [v, -v])
    }

    #[test]
    fn f32_literals_are_accepted_and_exact() {
        for value in sample_values() {
            let literal = f32_literal(value);
            assert!(rejected(&literal).is_empty(), "{literal}");
            let parsed: f32 = literal.trim_end_matches('f').parse().unwrap();
            assert_eq!(parsed.to_bits(), value.to_bits(), "{literal}");
        }
    }

    #[test]
    fn display_written_literals_are_rewritten_exactly() {
        for value in sample_values() {
            let display = format!("{value}f");
            let rewritten = rewrite_rejected(&display);
            assert!(rejected(&rewritten).is_empty(), "{display} -> {rewritten}");
            let parsed: f32 = rewritten.trim_end_matches('f').parse().unwrap();
            assert_eq!(
                parsed.to_bits(),
                value.to_bits(),
                "{display} -> {rewritten}"
            );
        }
    }
}
