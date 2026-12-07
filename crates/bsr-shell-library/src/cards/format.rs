//! Numbers as the website's leaderboard page and the cards write them.

use bsr_shell_core::number::{js_number, js_round, js_to_fixed};

/// The website's LeaderboardStats calculateHalfJumpDuration: (60 / bpm) · half jump · njs · 2.
pub fn default_jump_distance(bpm: f64, njs: f64, offset: f64) -> Option<f64> {
    let is_set = |value: f64| value != 0.0 && !value.is_nan();
    if !is_set(bpm) || !is_set(njs) {
        return None;
    }
    let mut half_jump = 4.0;
    let beat = 60.0 / bpm;
    let njs = if njs <= 0.01 { 10.0 } else { njs };
    while njs * beat * half_jump > 18.0 {
        half_jump /= 2.0;
    }
    half_jump += offset;
    if half_jump < 0.25 {
        half_jump = 0.25;
    }
    Some((60.0 / bpm) * half_jump * njs * 2.0)
}

/// The website's Value: Number.toLocaleString('en-US') with `digits` decimals: the number's shortest decimal digits
/// rounded half away from zero, grouped thousands; '' for anything but a finite number.
pub fn grouped_value(value: Option<f64>, digits: usize) -> String {
    let Some(value) = value.filter(|value| value.is_finite()) else {
        return String::new();
    };
    // Rust's Display: the shortest round-trip digits, never exponential
    let shortest = format!("{}", value.abs());
    let (integer, fraction) = shortest.split_once('.').unwrap_or((&shortest, ""));
    let mut all_digits: Vec<u8> = integer
        .bytes()
        .chain(fraction.bytes())
        .map(|byte| byte - b'0')
        .collect();
    let kept = integer.len() + digits;
    let round_up = fraction.len() > digits && all_digits[kept] >= 5;
    all_digits.resize(kept, 0);
    if round_up {
        let mut i = kept;
        loop {
            if i == 0 {
                all_digits.insert(0, 1);
                break;
            }
            i -= 1;
            if all_digits[i] == 9 {
                all_digits[i] = 0;
            } else {
                all_digits[i] += 1;
                break;
            }
        }
    }
    let integer_digits = all_digits.len() - digits;
    let mut out = String::new();
    if value.is_sign_negative() {
        out.push('-');
    }
    for (i, digit) in all_digits[..integer_digits].iter().enumerate() {
        if i > 0 && (integer_digits - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push((b'0' + digit) as char);
    }
    if digits > 0 {
        out.push('.');
        out.extend(
            all_digits[integer_digits..]
                .iter()
                .map(|digit| (b'0' + digit) as char),
        );
    }
    out
}

/// toFixed of a finite number, else ''.
pub fn fixed(value: Option<f64>, digits: usize) -> String {
    value
        .filter(|value| value.is_finite())
        .map_or_else(String::new, |value| js_to_fixed(value, digits))
}

/// Rounded, groups of three digits split by spaces: "652 451".
pub fn thousands(value: f64) -> String {
    let text = js_number(js_round(value));
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        out.push(*c);
        // a digit followed by groups of three digits up to the end
        let rest = &chars[i + 1..];
        if c.is_ascii_digit()
            && !rest.is_empty()
            && rest.len().is_multiple_of(3)
            && rest.iter().all(char::is_ascii_digit)
        {
            out.push(' ');
        }
    }
    out
}
