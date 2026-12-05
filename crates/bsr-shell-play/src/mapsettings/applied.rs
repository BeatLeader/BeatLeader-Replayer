use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_parse_int, js_round, js_trim};
use bsr_shell_core::query::ZenWalls;

pub(super) struct Invalid;

pub(super) type Read = fn(&Json) -> Result<Option<Json>, Invalid>;

fn finite(value: &Json) -> Option<f64> {
    match value {
        Json::Num(n) if n.is_finite() => Some(*n),
        _ => None,
    }
}

/// Heck's Convert.ChangeType: a number is true when non-zero; strings only where Heck parses them (graphics).
fn as_bool(value: &Json, strings: bool) -> Result<bool, Invalid> {
    match value {
        Json::Bool(b) => Ok(*b),
        _ if finite(value).is_some() => Ok(finite(value) != Some(0.0)),
        Json::Str(text) if strings => match js_trim(text).to_lowercase().as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(Invalid),
        },
        _ => Err(Invalid),
    }
}

/// .NET Convert.ToInt32: a double rounds half to even.
fn as_int(value: &Json, strings: bool) -> Result<f64, Invalid> {
    match value {
        Json::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        _ if finite(value).is_some() => {
            let n = finite(value).unwrap();
            let rounded = js_round(n);
            Ok(if (n % 1.0).abs() == 0.5 {
                2.0 * js_round(n / 2.0)
            } else {
                rounded
            })
        }
        Json::Str(text) if strings => {
            let trimmed = js_trim(text);
            let digits = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                Ok(js_parse_int(trimmed, 10))
            } else {
                Err(Invalid)
            }
        }
        _ => Err(Invalid),
    }
}

fn as_float(value: &Json) -> Result<f64, Invalid> {
    match value {
        Json::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        _ => finite(value).ok_or(Invalid),
    }
}

/// Heck's SettableSetting<bool> casts the raw value: a bool only.
fn strict_bool(value: &Json) -> Result<bool, Invalid> {
    match value {
        Json::Bool(b) => Ok(*b),
        _ => Err(Invalid),
    }
}

const EFFECTS_PRESETS: [(&str, &str); 3] = [
    ("AllEffects", "all"),
    ("StrobeFilter", "strobeFilter"),
    ("NoEffects", "none"),
];
const MIRROR_QUALITIES: [&str; 4] = ["off", "medium", "medium", "high"];

fn read_bool(value: &Json) -> Result<Option<Json>, Invalid> {
    Ok(Some(Json::Bool(as_bool(value, false)?)))
}

fn read_not_bool(value: &Json) -> Result<Option<Json>, Invalid> {
    Ok(Some(Json::Bool(!as_bool(value, false)?)))
}

fn read_unit_float(value: &Json) -> Result<Option<Json>, Invalid> {
    Ok(Some(Json::Num(as_float(value)?.clamp(0.0, 1.0))))
}

fn read_effects_preset(value: &Json) -> Result<Option<Json>, Invalid> {
    let name = value.as_str().ok_or(Invalid)?;
    let (_, setting) = EFFECTS_PRESETS
        .iter()
        .find(|(preset, _)| *preset == name)
        .ok_or(Invalid)?;
    Ok(Some(Json::str(setting)))
}

/// The viewer has no override environments: true applies nothing.
fn read_override_environments(value: &Json) -> Result<Option<Json>, Invalid> {
    Ok((!as_bool(value, false)?).then(|| Json::str("map")))
}

fn read_mirror(value: &Json) -> Result<Option<Json>, Invalid> {
    let level = as_int(value, true)?.clamp(0.0, 3.0) as usize;
    Ok(Some(Json::str(MIRROR_QUALITIES[level])))
}

fn read_main_effect(value: &Json) -> Result<Option<Json>, Invalid> {
    Ok(Some(Json::Bool(as_int(value, true)? != 0.0)))
}

fn read_graphics_bool(value: &Json) -> Result<Option<Json>, Invalid> {
    Ok(Some(Json::Bool(as_bool(value, true)?)))
}

fn read_shockwaves(value: &Json) -> Result<Option<Json>, Invalid> {
    Ok(Some(Json::str(if as_int(value, true)? > 0.0 {
        "1"
    } else {
        "0"
    })))
}

fn read_strict_bool(value: &Json) -> Result<Option<Json>, Invalid> {
    Ok(Some(Json::Bool(strict_bool(value)?)))
}

fn read_zen_walls(value: &Json) -> Result<Option<Json>, Invalid> {
    let walls = if strict_bool(value)? {
        ZenWalls::All
    } else {
        ZenWalls::NoWalls
    };
    Ok(Some(Json::str(walls.as_str())))
}

fn is_expert_plus(difficulty: &str) -> bool {
    difficulty.eq_ignore_ascii_case("expertplus")
}

fn is_not_expert_plus(difficulty: &str) -> bool {
    !is_expert_plus(difficulty)
}

const PLAYER_OPTIONS: &str = "_playerOptions";
const ENVIRONMENTS: &str = "_environments";
const COLORS: &str = "_colors";
const GRAPHICS: &str = "_graphics";
const CHROMA: &str = "_chroma";

pub(super) struct Applied {
    pub(super) group: &'static str,
    pub(super) field: &'static str,
    pub(super) setting: &'static str,
    pub(super) read: Read,
    pub(super) when: Option<fn(&str) -> bool>,
    pub(super) missing: Option<bool>,
}

impl Applied {
    const fn new(
        group: &'static str,
        field: &'static str,
        setting: &'static str,
        read: Read,
    ) -> Applied {
        Applied {
            group,
            field,
            setting,
            read,
            when: None,
            missing: None,
        }
    }

    const fn only_for(self, when: fn(&str) -> bool) -> Applied {
        Applied {
            when: Some(when),
            ..self
        }
    }

    const fn missing_as(self, missing: bool) -> Applied {
        Applied {
            missing: Some(missing),
            ..self
        }
    }
}

pub(super) const APPLIED: [Applied; 18] = [
    Applied::new(PLAYER_OPTIONS, "_reduceDebris", "reducedDebris", read_bool),
    Applied::new(PLAYER_OPTIONS, "_noTextsAndHuds", "showHud", read_not_bool),
    Applied::new(
        PLAYER_OPTIONS,
        "_saberTrailIntensity",
        "saberTrailIntensity",
        read_unit_float,
    ),
    Applied::new(
        PLAYER_OPTIONS,
        "_hideNoteSpawnEffect",
        "hideNoteSpawnEffect",
        read_bool,
    ),
    // The game's SFX volume is the hit sounds' part of the master.
    Applied::new(PLAYER_OPTIONS, "_sfxVolume", "hitSoundMix", read_unit_float),
    Applied::new(
        PLAYER_OPTIONS,
        "_environmentEffectsFilterDefaultPreset",
        "environmentEffects",
        read_effects_preset,
    )
    .only_for(is_not_expert_plus),
    Applied::new(
        PLAYER_OPTIONS,
        "_environmentEffectsFilterExpertPlusPreset",
        "environmentEffects",
        read_effects_preset,
    )
    .only_for(is_expert_plus),
    Applied::new(
        ENVIRONMENTS,
        "_overrideEnvironments",
        "environment",
        read_override_environments,
    )
    .missing_as(false),
    Applied::new(COLORS, "_overrideDefaultColors", "colorOverride", read_bool).missing_as(false),
    Applied::new(
        GRAPHICS,
        "_mirrorGraphicsSettings",
        "mirrorQuality",
        read_mirror,
    ),
    Applied::new(
        GRAPHICS,
        "_mainEffectGraphicsSettings",
        "mainEffect",
        read_main_effect,
    ),
    Applied::new(
        GRAPHICS,
        "_smokeGraphicsSettings",
        "smokeGraphics",
        read_graphics_bool,
    ),
    Applied::new(
        GRAPHICS,
        "_screenDisplacementEffectsEnabled",
        "screenDisplacementEffects",
        read_graphics_bool,
    ),
    Applied::new(
        GRAPHICS,
        "_maxShockwaveParticles",
        "maxShockwaveParticles",
        read_shockwaves,
    ),
    Applied::new(
        CHROMA,
        "_disableChromaEvents",
        "chromaEventsDisabled",
        read_strict_bool,
    ),
    Applied::new(
        CHROMA,
        "_disableEnvironmentEnhancements",
        "chromaEnvironmentDisabled",
        read_strict_bool,
    ),
    Applied::new(
        CHROMA,
        "_disableNoteColoring",
        "chromaNoteColorsDisabled",
        read_strict_bool,
    ),
    Applied::new(CHROMA, "_forceZenModeWalls", "zenWalls", read_zen_walls),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_to_even() {
        assert_eq!(as_int(&Json::Num(2.5), false).ok(), Some(2.0));
        assert_eq!(as_int(&Json::Num(3.5), false).ok(), Some(4.0));
        assert_eq!(as_int(&Json::Num(-2.5), false).ok(), Some(-2.0));
        assert_eq!(as_int(&Json::Num(1.4), false).ok(), Some(1.0));
        let int_bits = |n: f64| as_int(&Json::Num(n), false).ok().map(f64::to_bits);
        for (n, expected) in [
            (0.49999999999999994, 0.0),
            (4503599627370497.0, 4503599627370497.0),
            (-4503599627370497.0, -4503599627370497.0),
            (-0.5, -0.0),
            (-0.4, -0.0),
        ] {
            assert_eq!(int_bits(n), Some(f64::to_bits(expected)), "{n}");
        }
    }
}
