use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_max, js_min, js_round, js_trim};
use bsr_shell_core::settings::{Settings, DEFAULT_COLORS, DEFAULT_SCHEME};

use super::{Applier, Call};
use crate::js::text_or_empty;

pub const PROFILE_KEYS: [&str; 9] = [
    "leftSaberColor",
    "rightSaberColor",
    "environmentColor0",
    "environmentColor1",
    "environmentColorW",
    "environmentColor0Boost",
    "environmentColor1Boost",
    "environmentColorWBoost",
    "obstaclesColor",
];

/// PROFILE_KEYS' order: `key as usize` indexes `Applier::profile`.
#[derive(Clone, Copy)]
enum ProfileKey {
    LeftSaber,
    RightSaber,
    Light0,
    Light1,
    LightW,
    Light0Boost,
    Light1Boost,
    LightWBoost,
    Obstacles,
}

impl ProfileKey {
    const ALL: [ProfileKey; 9] = [
        ProfileKey::LeftSaber,
        ProfileKey::RightSaber,
        ProfileKey::Light0,
        ProfileKey::Light1,
        ProfileKey::LightW,
        ProfileKey::Light0Boost,
        ProfileKey::Light1Boost,
        ProfileKey::LightWBoost,
        ProfileKey::Obstacles,
    ];

    fn unset_shows(self) -> &'static str {
        match self {
            ProfileKey::LeftSaber => "#bf2121",
            ProfileKey::RightSaber => "#335aff",
            ProfileKey::Light0 => default_color("redEventColor"),
            ProfileKey::Light1 => default_color("blueEventColor"),
            ProfileKey::Light0Boost => default_color("environment0BoostColor"),
            ProfileKey::Light1Boost => default_color("environment1BoostColor"),
            ProfileKey::Obstacles => default_color("wallColor"),
            ProfileKey::LightW | ProfileKey::LightWBoost => "#ffffff",
        }
    }
}

pub const SCHEME_KEYS: [&str; 7] = [
    "saberAColor",
    "saberBColor",
    "wallColor",
    "redEventColor",
    "blueEventColor",
    "environment0BoostColor",
    "environment1BoostColor",
];

const LISTENED_KEYS: [&str; 8] = [
    "redBGColor",
    "blueBGColor",
    "bombColor",
    "backgroundColor",
    "colorOverride",
    "colorOverrideType",
    "colorPreset",
    "applyPlayerSettings",
];

pub(super) fn is_color_key(key: &str) -> bool {
    SCHEME_KEYS.contains(&key) || LISTENED_KEYS.contains(&key)
}

const PROFILE_ROLES: [&str; 8] = [
    "tipper",
    "supporter",
    "sponsor",
    "creator",
    "rankedteam",
    "qualityteam",
    "juniorrankedteam",
    "admin",
];

fn profile_color(value: &Json) -> Option<String> {
    let hex = js_trim(value.as_str()?).strip_prefix('#')?;
    let valid = (hex.len() == 6 || hex.len() == 8) && hex.bytes().all(|c| c.is_ascii_hexdigit());
    valid.then(|| format!("#{}", hex[..6].to_ascii_lowercase()))
}

pub fn has_profile_role(role: &str) -> bool {
    let roles: Vec<String> = role.split(',').map(|r| js_trim(r).to_lowercase()).collect();
    PROFILE_ROLES
        .iter()
        .any(|allowed| roles.iter().any(|r| r == allowed))
}

pub fn profile_unset_shows(index: usize) -> &'static str {
    ProfileKey::ALL
        .get(index)
        .map_or("#ffffff", |key| key.unset_shows())
}

fn default_color(key: &str) -> &'static str {
    DEFAULT_COLORS
        .iter()
        .chain(DEFAULT_SCHEME.iter())
        .find(|(k, _)| *k == key)
        .map_or("", |(_, color)| color)
}

fn same_color(value: Option<&Json>, color: &str) -> bool {
    text_or_empty(value).to_lowercase() == color.to_lowercase()
}

pub fn colors_changed(settings: &Settings, profile: &[Option<String>; 9]) -> bool {
    let differs = |(key, default): &(&str, &str)| !same_color(settings.get(key), default);
    DEFAULT_COLORS.iter().any(differs)
        || DEFAULT_SCHEME.iter().any(differs)
        || profile.iter().any(Option::is_some)
}

pub fn colors_reset_values() -> Vec<(&'static str, &'static str)> {
    DEFAULT_COLORS
        .iter()
        .chain(DEFAULT_SCHEME.iter())
        .copied()
        .chain([("colorPreset", "thefirst")])
        .collect()
}

pub fn profile_note(settings: &Settings, game_view: bool, own: bool) -> String {
    let mut parts = Vec::new();
    if game_view {
        parts.push("The game's view: the player's colors are not applied.");
    } else if !settings.truthy("applyPlayerSettings") {
        parts.push("Not applied: turn on Apply player's settings.");
    }
    parts.push(if own {
        "Your replay: a change is saved to your BeatLeader profile."
    } else {
        "Changes apply to this replay only."
    });
    parts.join(" ")
}

/// The replay header's color names and the `set_colors` keys they fill.
const RECORDED_KEYS: [(&str, &str); 9] = [
    ("saberA", "saberA"),
    ("saberB", "saberB"),
    ("obstacle", "walls"),
    ("environment0", "light0"),
    ("environment1", "light1"),
    ("environmentWhite", "lightW"),
    ("environment0Boost", "light0Boost"),
    ("environment1Boost", "light1Boost"),
    ("environmentWhiteBoost", "lightWBoost"),
];

/// {r, g, b} 0..1 as '#rrggbb'.
fn recorded_hex(color: &Json) -> String {
    let channel = |key: &str| {
        let value = color.get(key).and_then(Json::as_f64).unwrap_or(f64::NAN);
        let byte = js_round(js_max(0.0, js_min(1.0, value)) * 255.0);
        if byte.is_nan() {
            "NaN".to_owned()
        } else {
            format!("{:02x}", byte as u8)
        }
    };
    format!("#{}{}{}", channel("r"), channel("g"), channel("b"))
}

/// None: undefined, left out of the JSON; Some(Null): null.
type ColorEntries = Vec<(&'static str, Option<Json>)>;

fn set_entry(entries: &mut ColorEntries, key: &str, color: Option<String>) {
    let entry = entries
        .iter_mut()
        .find(|(k, _)| *k == key)
        .expect("a set_colors key");
    entry.1 = Some(color.map_or(Json::Null, Json::Str));
}

impl Applier {
    pub fn profile_applies(&self, settings: &Settings) -> bool {
        !self.game_view && settings.truthy("applyPlayerSettings")
    }

    pub fn replay_player(
        &mut self,
        settings: &Settings,
        profile_settings: Option<&Json>,
    ) -> Vec<Call> {
        match profile_settings {
            None => self.profile = Default::default(),
            Some(profile) => {
                for (color, key) in self.profile.iter_mut().zip(PROFILE_KEYS) {
                    *color = profile.get(key).and_then(profile_color);
                }
            }
        }
        vec![self.colors(settings)]
    }

    /// The replay header's colors (None: none) as the base scheme: the viewer's overrides and the profile still win.
    pub fn recorded_colors(&mut self, settings: &Settings, colors: Option<&Json>) -> Vec<Call> {
        self.recorded = RECORDED_KEYS
            .iter()
            .filter_map(|(source, key)| {
                let color = colors?.get(source).filter(|color| color.truthy())?;
                Some((*key, recorded_hex(color)))
            })
            .collect();
        vec![self.colors(settings)]
    }

    fn profile_color_of(&self, key: ProfileKey) -> Option<String> {
        self.profile[key as usize]
            .clone()
            .filter(|color| !color.is_empty())
    }

    pub fn colors(&self, settings: &Settings) -> Call {
        let override_on = settings.truthy("colorOverride");
        let lights_on = override_on && !settings.is("colorOverrideType", "notes");
        let when = |on: bool, key: &str| {
            if on {
                settings.get(key).cloned()
            } else {
                Some(Json::Null)
            }
        };
        let unless_default = |key: &str| -> Json {
            match settings.get(key) {
                Some(value) if value.truthy() && !same_color(Some(value), default_color(key)) => {
                    value.clone()
                }
                _ => Json::Null,
            }
        };
        let back0 = unless_default("redBGColor");
        let back1 = unless_default("blueBGColor");
        let or_else = |value: &Json, fallback: Option<Json>| {
            if value.truthy() {
                Some(value.clone())
            } else {
                fallback
            }
        };
        let boost_unless = |back: &Json, key: &str| {
            if back.truthy() {
                Some(Json::Null)
            } else {
                when(lights_on, key)
            }
        };
        let mut entries: ColorEntries = vec![
            ("saberA", when(override_on, "saberAColor")),
            ("saberB", when(override_on, "saberBColor")),
            ("walls", when(override_on, "wallColor")),
            ("light0", when(lights_on, "redEventColor")),
            ("light1", when(lights_on, "blueEventColor")),
            ("light0Boost", when(lights_on, "environment0BoostColor")),
            ("light1Boost", when(lights_on, "environment1BoostColor")),
            ("back0", or_else(&back0, when(lights_on, "redEventColor"))),
            ("back1", or_else(&back1, when(lights_on, "blueEventColor"))),
            ("back0Boost", boost_unless(&back0, "environment0BoostColor")),
            ("back1Boost", boost_unless(&back1, "environment1BoostColor")),
            ("lightW", Some(Json::Null)),
            ("lightWBoost", Some(Json::Null)),
            ("bombs", Some(unless_default("bombColor"))),
        ];
        for (key, color) in &self.recorded {
            let entry = entries
                .iter_mut()
                .find(|(k, _)| k == key)
                .expect("a set_colors key");
            if !entry.1.as_ref().is_some_and(Json::truthy) {
                entry.1 = Some(Json::str(color));
            }
        }
        if self.profile_applies(settings) {
            self.apply_profile(&mut entries);
        }
        let object = entries
            .into_iter()
            .filter_map(|(key, value)| value.map(|value| (key.to_owned(), value)))
            .collect();
        Call::SetColors(Json::Obj(object).stringify())
    }

    fn set_if_in_profile(&self, entries: &mut ColorEntries, key: &str, profile_key: ProfileKey) {
        if let Some(color) = self.profile_color_of(profile_key) {
            set_entry(entries, key, Some(color));
        }
    }

    fn apply_profile(&self, entries: &mut ColorEntries) {
        self.set_if_in_profile(entries, "saberA", ProfileKey::LeftSaber);
        self.set_if_in_profile(entries, "saberB", ProfileKey::RightSaber);
        self.set_if_in_profile(entries, "walls", ProfileKey::Obstacles);
        let lights = [
            (
                ProfileKey::Light0,
                ProfileKey::Light0Boost,
                ["light0", "back0"],
                ["light0Boost", "back0Boost"],
            ),
            (
                ProfileKey::Light1,
                ProfileKey::Light1Boost,
                ["light1", "back1"],
                ["light1Boost", "back1Boost"],
            ),
        ];
        for (base, boost, base_keys, boost_keys) in lights {
            let base_color = self.profile_color_of(base);
            let boost_color = self.profile_color_of(boost);
            if base_color.is_some() {
                for key in base_keys {
                    set_entry(entries, key, base_color.clone());
                }
            }
            if base_color.is_some() || boost_color.is_some() {
                for key in boost_keys {
                    set_entry(entries, key, boost_color.clone());
                }
            }
        }
        self.set_if_in_profile(entries, "lightW", ProfileKey::LightW);
        self.set_if_in_profile(entries, "lightWBoost", ProfileKey::LightWBoost);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors_json(calls: Vec<Call>) -> Json {
        match calls.as_slice() {
            [Call::SetColors(json)] => bsr_shell_core::json::parse(json).unwrap(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn recorded_colors_under_the_overrides() {
        let mut settings =
            Settings::new(None, Vec::new(), bsr_shell_core::settings::Device::DESKTOP);
        let mut applier = Applier::new(false);
        let header = bsr_shell_core::json::parse(
            r#"{"saberA":{"r":1,"g":0.5,"b":0},"obstacle":{"r":0,"g":0,"b":2},"environmentWhite":null}"#,
        )
        .unwrap();
        let colors = colors_json(applier.recorded_colors(&settings, Some(&header)));
        assert_eq!(colors.get("saberA"), Some(&Json::str("#ff8000")));
        assert_eq!(colors.get("walls"), Some(&Json::str("#0000ff")));
        assert_eq!(colors.get("lightW"), Some(&Json::Null));
        settings.set("colorOverride", Json::Bool(true));
        let colors = colors_json(vec![applier.colors(&settings)]);
        assert_eq!(colors.get("saberA"), settings.get("saberAColor"));
        let none = colors_json(applier.recorded_colors(&settings, None));
        assert_eq!(none.get("walls"), settings.get("wallColor"));
    }
}
