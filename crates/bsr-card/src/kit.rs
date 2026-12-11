//! The page kit's tables and formats (beatleader-server docs/preview-v2-kit.js).

use crate::score::Rgb;

pub struct Difficulty {
    pub name: String,
    pub short: String,
    pub color: Rgb,
}

/// Easy to Expert+, the order the chips list them in.
pub const ORDER: [&str; 5] = ["Easy", "Normal", "Hard", "Expert", "ExpertPlus"];

/// By its game name (ExpertPlus); another is shown as it is, in grey.
pub fn difficulty(key: &str) -> Difficulty {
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
pub fn mode_prefix(mode: Option<&str>) -> String {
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

/// JavaScript's String(number) for the numbers cards show (integers without a point).
pub fn js_number(value: f64) -> String {
    format!("{value}")
}

/// The page's duration(): m:ss.
pub fn duration(seconds: f64) -> String {
    format!(
        "{}:{:02}",
        (seconds / 60.0).floor(),
        js_round(seconds % 60.0)
    )
}

/// JavaScript's Math.round: halves up.
pub fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// `toLocaleString('en-US')` of a whole number: thousands separated by commas.
pub fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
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
}
