use bsr_shell_core::number::{js_max, js_min, js_parse_int, js_round};

/// JS `parseInt(hex.slice(at, at + 2), 16) / 255`: UTF-16 units; a halved surrogate pair stops parseInt as U+FFFD
/// does.
fn hex_pair(hex: &str, at: usize) -> f64 {
    let units: Vec<u16> = hex.encode_utf16().skip(at).take(2).collect();
    js_parse_int(&String::from_utf16_lossy(&units), 16) / 255.0
}

pub fn hex_to_hsl(hex: &str) -> [f64; 3] {
    let (r, g, b) = (hex_pair(hex, 1), hex_pair(hex, 3), hex_pair(hex, 5));
    let (max, min) = (js_max(js_max(r, g), b), js_min(js_min(r, g), b));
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
    hsl_to_hex(
        js_max(0.0, hue - 0.2),
        js_min(1.0, saturation + 0.1),
        lightness,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_pairs_as_parse_int() {
        for hex in ["#0x1020", "#\u{85}f0000"] {
            assert!(
                hex_to_hsl(hex).iter().all(|value| value.is_nan()),
                "{hex:?}"
            );
            assert_eq!(brighten(hex), "#NaNNaNNaN", "{hex:?}");
        }
        assert_eq!(
            hex_to_hsl("#\u{feff}10000"),
            [0.0, 1.0, 0.00196078431372549]
        );
        assert_eq!(brighten("#\u{feff}10000"), "#010000");
    }
}
