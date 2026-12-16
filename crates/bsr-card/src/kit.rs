//! The cards' difficulty and mode names, and how they write numbers.

use bsr_shell_core::number::{js_number, js_round, js_to_fixed};

use crate::colors::Rgb;

pub(crate) struct Difficulty {
    pub(crate) name: String,
    pub(crate) short: String,
    pub(crate) color: Rgb,
}

/// Easy to Expert+, the order the chips list them in.
pub(crate) const DIFFICULTY_ORDER: [&str; 5] = ["Easy", "Normal", "Hard", "Expert", "ExpertPlus"];

/// By its game name (ExpertPlus); another is shown as it is, in grey.
pub(crate) fn difficulty(key: &str) -> Difficulty {
    let (name, short, color) = match key {
        "Easy" => ("Easy", "E", Rgb(0x00, 0x9F, 0x48)),
        "Normal" => ("Normal", "N", Rgb(0x1C, 0x9C, 0xFF)),
        "Hard" => ("Hard", "H", Rgb(0xFF, 0x63, 0x47)),
        "Expert" => ("Expert", "Ex", Rgb(0xE3, 0x36, 0xAC)),
        "ExpertPlus" => ("Expert+", "Ex+", Rgb(0x8F, 0x48, 0xDB)),
        other => (other, other, Rgb(0x6E, 0x6E, 0x78)),
    };
    Difficulty {
        name: name.to_owned(),
        short: short.to_owned(),
        color,
    }
}

/// A characteristic's short name in front of a badge (nothing for Standard).
pub(crate) fn mode_prefix(mode: Option<&str>) -> String {
    match mode {
        None | Some("Standard") | Some("") => String::new(),
        Some(mode) => {
            let short = match mode {
                "OneSaber" => "1S",
                "NoArrows" => "NA",
                "90Degree" => "90",
                "360Degree" => "360",
                "Lawless" => "LL",
                "Lightshow" => "LS",
                "Legacy" => "Leg",
                other => return format!("{} ", other.chars().take(3).collect::<String>()),
            };
            format!("{short} ")
        }
    }
}

/// m:ss.
pub(crate) fn duration(seconds: f64) -> String {
    let minutes = js_number((seconds / 60.0).floor());
    let rest = js_number(js_round(seconds % 60.0));
    format!("{minutes}:{rest:0>2}")
}

/// Rounded half up to hundredths, with two decimals.
pub(crate) fn fixed2(value: f64) -> String {
    js_to_fixed(js_round(value * 100.0) / 100.0, 2)
}

/// A whole number with its thousands separated by commas.
pub(crate) fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_as_the_page() {
        assert_eq!(duration(158.0), "2:38");
        assert_eq!(duration(199.4), "3:19");
        assert_eq!(js_number(19.7), "19.7");
        assert_eq!(js_number(228.0), "228");
        assert_eq!(grouped(1204), "1,204");
        assert_eq!(grouped(128), "128");
        assert_eq!(grouped(1_000_000), "1,000,000");
        assert_eq!(mode_prefix(Some("OneSaber")), "1S ");
        assert_eq!(mode_prefix(Some("Standard")), "");
        assert_eq!(mode_prefix(Some("ReBeat_Standard")), "ReB ");
    }

    #[test]
    fn rounds_as_javascript() {
        assert_eq!(duration(0.49999999999999994), "0:00");
        assert_eq!(duration(59.5), "0:60");
        assert_eq!(duration(-0.4), "-1:00");
        assert_eq!(fixed2(13.31), "13.31");
        assert_eq!(fixed2(0.905), "0.91");
        assert_eq!(fixed2(-0.125), "-0.12");
        assert_eq!(fixed2(-0.0001), "0.00");
    }
}
