use bsr_shell_core::number::js_round;

/// JS `parseInt(hex.slice(at, at + 2), 16) / 255`.
fn hex_pair(hex: &str, at: usize) -> f64 {
    let pair: String = hex.chars().skip(at).take(2).collect();
    let text = pair.trim_start();
    let (negative, text) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let digits: String = text.chars().take_while(char::is_ascii_hexdigit).collect();
    let value = if digits.is_empty() {
        f64::NAN
    } else {
        i64::from_str_radix(&digits, 16).map_or(f64::NAN, |value| value as f64)
    };
    (if negative { -value } else { value }) / 255.0
}

pub fn hex_to_hsl(hex: &str) -> [f64; 3] {
    let (r, g, b) = (hex_pair(hex, 1), hex_pair(hex, 3), hex_pair(hex, 5));
    // Math.max / Math.min: NaN if any is NaN.
    let (max, min) = if r.is_nan() || g.is_nan() || b.is_nan() {
        (f64::NAN, f64::NAN)
    } else {
        (r.max(g).max(b), r.min(g).min(b))
    };
    let lightness = (max + min) / 2.0;
    if max == min {
        return [0.0, 0.0, lightness];
    }
    let range = max - min;
    let saturation = if lightness > 0.5 {
        range / (2.0 - max - min)
    } else {
        range / (max + min)
    };
    let hue = if max == r {
        (g - b) / range + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / range + 2.0
    } else {
        (r - g) / range + 4.0
    };
    [hue / 6.0, saturation, lightness]
}

fn hue_to_rgb(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        p + (q - p) * 6.0 * t
    } else if t < 1.0 / 2.0 {
        q
    } else if t < 2.0 / 3.0 {
        p + (q - p) * (2.0 / 3.0 - t) * 6.0
    } else {
        p
    }
}

/// JS `Math.round(channel * 255).toString(16).padStart(2, '0')`.
fn hex_channel(channel: f64) -> String {
    let scaled = channel * 255.0;
    if scaled.is_nan() {
        return "NaN".to_owned();
    }
    let rounded = js_round(scaled);
    if rounded < 0.0 {
        format!("-{:x}", (-rounded) as i64)
    } else {
        format!("{:02x}", rounded as i64)
    }
}

fn hsl_to_hex(hue: f64, saturation: f64, lightness: f64) -> String {
    let (r, g, b) = if saturation == 0.0 {
        (lightness, lightness, lightness)
    } else {
        let q = if lightness < 0.5 {
            lightness * (1.0 + saturation)
        } else {
            lightness + saturation - lightness * saturation
        };
        let p = 2.0 * lightness - q;
        (
            hue_to_rgb(p, q, hue + 1.0 / 3.0),
            hue_to_rgb(p, q, hue),
            hue_to_rgb(p, q, hue - 1.0 / 3.0),
        )
    };
    format!("#{}{}{}", hex_channel(r), hex_channel(g), hex_channel(b))
}

pub fn brighten(hex: &str) -> String {
    let [hue, saturation, lightness] = hex_to_hsl(hex);
    // Math.max(0, h - 0.2) / Math.min(1, s + 0.1): NaN stays NaN.
    let hue = if (hue - 0.2).is_nan() {
        f64::NAN
    } else {
        (hue - 0.2).max(0.0)
    };
    let saturation = if (saturation + 0.1).is_nan() {
        f64::NAN
    } else {
        (saturation + 0.1).min(1.0)
    };
    hsl_to_hex(hue, saturation, lightness)
}
