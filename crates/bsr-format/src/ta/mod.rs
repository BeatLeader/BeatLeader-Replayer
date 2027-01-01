//! TournamentAssistant's TARF recordings and live packets as BSOR: the bytes the page's TypeScript adapters wrote
//! (JavaScript numbers written to f32 / i32 fields, NaN and -0 written as 0).

pub mod live;
pub mod packed_json;
pub mod saber;
pub mod schema;
pub mod scoresaber_hsv;
pub mod tarf;
mod wire;

pub use wire::WireError;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{is_js_whitespace, js_trim};

use crate::bsor::{Quat, Vec3};

// The page lowercased the names below with JavaScript's toLowerCase. ASCII lowercase decides the same: no other
// character lowercases to their letters (U+212A KELVIN SIGN gives 'k', U+0130 'i' with a combining dot).

/// BSOR's legacy name-length recovery recognizes its canonical platform strings; TA sends labels such as "PC".
fn bsor_platform(value: &str) -> &'static str {
    let platform = js_trim(value).to_ascii_lowercase();
    if platform == "oculuspc" {
        "oculuspc"
    } else if ["oculus", "quest", "android"]
        .iter()
        .any(|word| platform.contains(word))
    {
        "oculus"
    } else {
        "steam"
    }
}

const MODIFIERS: [(&str, &[&str]); 14] = [
    ("NF", &["NoFail", "NoFailOn0Energy"]),
    ("IF", &["InstaFail"]),
    ("BE", &["BatteryEnergy"]),
    ("NB", &["NoBombs"]),
    ("NO", &["NoObstacles"]),
    ("NA", &["NoArrows"]),
    ("GN", &["GhostNotes"]),
    ("DA", &["DisappearingArrows"]),
    ("SC", &["SmallCubes"]),
    ("PM", &["ProMode"]),
    ("SA", &["StrictAngles"]),
    ("SS", &["SlowSong", "SlowerSong"]),
    ("FS", &["FastSong", "FasterSong"]),
    ("SF", &["SuperFastSong"]),
];

fn bsor_modifiers(names: &[String]) -> String {
    fn code(name: &str) -> &str {
        let key = name
            .chars()
            .filter(|&c| !is_js_whitespace(c) && c != '_')
            .collect::<String>();
        MODIFIERS
            .iter()
            .find(|(_, names)| names.iter().any(|n| n.eq_ignore_ascii_case(&key)))
            .map_or(name, |(code, _)| code)
    }
    names
        .iter()
        .map(|name| code(name))
        .collect::<Vec<_>>()
        .join(",")
}

/// A JavaScript number written to an f32 field (`n || 0`).
fn js_f32(n: f64) -> f32 {
    if n.is_nan() || n == 0.0 {
        0.0
    } else {
        n as f32
    }
}

fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 {
        x: js_f32(f64::from(x)),
        y: js_f32(f64::from(y)),
        z: js_f32(f64::from(z)),
    }
}

fn quat(x: f32, y: f32, z: f32, w: f32) -> Quat {
    Quat {
        x: js_f32(f64::from(x)),
        y: js_f32(f64::from(y)),
        z: js_f32(f64::from(z)),
        w: js_f32(f64::from(w)),
    }
}

/// Beat Saber's EnvironmentEffectsFilterPreset (all effects 0, strobe filter 1, no effects 10) as the viewer's
/// effects filter: 0, 1 or 2.
fn effects_filter(preset: i32) -> Option<i32> {
    match preset {
        0 => Some(0),
        1 => Some(1),
        10 => Some(2),
        _ => None,
    }
}

/// A color scheme's names in a replay header's colors (`environment0`, `environment0Boost`), which the color
/// settings read: saber A and B, obstacles, the environment's two colors and white, then their boosts.
fn scheme_json(colors: [Option<[f32; 4]>; 9], supports_boost: Option<bool>) -> String {
    const NAMES: [&str; 9] = [
        "saberA",
        "saberB",
        "obstacle",
        "environment0",
        "environment1",
        "environmentWhite",
        "environment0Boost",
        "environment1Boost",
        "environmentWhiteBoost",
    ];
    let color = |[r, g, b, a]: [f32; 4]| {
        Json::Obj(
            [("r", r), ("g", g), ("b", b), ("a", a)]
                .into_iter()
                .map(|(k, v)| (k.to_owned(), Json::Num(f64::from(v))))
                .collect(),
        )
    };
    let mut object: Vec<(String, Json)> = NAMES
        .into_iter()
        .zip(colors)
        .filter_map(|(name, c)| Some((name.to_owned(), color(c?))))
        .collect();
    if let Some(boost) = supports_boost {
        object.push(("supportsEnvironmentBoost".to_owned(), Json::Bool(boost)));
    }
    Json::Obj(object).stringify()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platforms_and_modifiers() {
        let platforms = [
            " OculusPC ",
            "\u{feff}oculuspc",
            "Quest 3",
            "Android",
            "PC",
            "",
            "steam",
            "Andro\u{130}d",
        ];
        assert_eq!(
            platforms.map(bsor_platform),
            ["oculuspc", "oculuspc", "oculus", "oculus", "steam", "steam", "steam", "steam"]
        );
        assert_eq!(bsor_modifiers(&["NoFa\u{130}l".into()]), "NoFa\u{130}l");
        let names = [
            "FasterSong",
            "no fail",
            "Ghost_Notes",
            "Weird",
            "DA",
            "\u{a0}Slower\tSong",
        ]
        .map(String::from);
        assert_eq!(bsor_modifiers(&names), "FS,NF,GN,Weird,DA,SS");
        assert_eq!(bsor_modifiers(&[]), "");
    }

    #[test]
    fn javascript_numbers_to_f32() {
        assert_eq!(js_f32(f64::NAN).to_bits(), 0);
        assert_eq!(js_f32(-0.0).to_bits(), 0);
        assert_eq!(js_f32(1.7), 1.7f32);
        assert_eq!(js_f32(1e300), f32::INFINITY);
    }
}
