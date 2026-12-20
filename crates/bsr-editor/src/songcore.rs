//! SongCore's per-difficulty colors of a v2 Info (`_colorLeft` ...) as v4 color schemes. From a v4 Info SongCore
//! reads other keys (`colorLeft` ...), so these would stop working; the game applies the schemes itself.

use crate::info::{ColorSchemeDoc, InfoDoc, Rgba};
use crate::load::clean;
use bsr_format::json::CustomData;
use bsr_game::lights::scheme::{is_default, songcore_custom_colors, Color, SongCoreColors};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::collections::HashMap;

/// An environment's default ColorScheme (gamma space), for the colors a map leaves out.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentColors {
    pub saber_a: Color,
    pub saber_b: Color,
    pub obstacle: Color,
    pub color0: Color,
    pub color1: Color,
    pub color0_boost: Color,
    pub color1_boost: Color,
}

#[derive(Clone, Debug, Deserialize)]
pub struct EnvironmentDefaults {
    pub boost: bool,
    pub colors: Option<EnvironmentColors>,
}

const KEYS: [&str; 9] = [
    "_colorLeft",
    "_colorRight",
    "_envColorLeft",
    "_envColorRight",
    "_envColorWhite",
    "_envColorLeftBoost",
    "_envColorRightBoost",
    "_envColorWhiteBoost",
    "_obstacleColor",
];

fn rgba(c: Color) -> Rgba {
    Rgba {
        r: clean(c[0]),
        g: clean(c[1]),
        b: clean(c[2]),
        a: clean(c[3]),
    }
}

/// SongCore's override (SongDataMenuHooks.GetOverrideColorScheme) over the environment's scheme, as the scheme that
/// makes the game show the same: None when the game shows that already.
fn scheme(
    name: String,
    songcore: &SongCoreColors,
    env_boost: bool,
    env: &EnvironmentColors,
) -> Option<ColorSchemeDoc> {
    let notes = [
        songcore.color_left.unwrap_or(env.saber_a),
        songcore.color_right.unwrap_or(env.saber_b),
        songcore.obstacle.unwrap_or(env.obstacle),
    ];
    let color0 = songcore
        .env_left
        .or(songcore.color_left)
        .unwrap_or(env.color0);
    let color1 = songcore
        .env_right
        .or(songcore.color_right)
        .unwrap_or(env.color1);
    let boost0 = songcore.env_left_boost.unwrap_or(env.color0_boost);
    let boost1 = songcore.env_right_boost.unwrap_or(env.color1_boost);
    // SongCore turns boost on when both boost colors are set; an Info scheme always has it on
    let lights = if !is_default(boost0) && !is_default(boost1) {
        [color0, color1, boost0, boost1]
    } else {
        [color0, color1, color0, color1]
    };
    let native = if env_boost {
        [env.color0, env.color1, env.color0_boost, env.color1_boost]
    } else {
        [env.color0, env.color1, env.color0, env.color1]
    };
    let override_notes = notes != [env.saber_a, env.saber_b, env.obstacle];
    let override_lights = lights != native;
    (override_notes || override_lights).then(|| ColorSchemeDoc {
        name,
        use_override: true,
        override_notes,
        override_lights,
        saber_a: rgba(notes[0]),
        saber_b: rgba(notes[1]),
        obstacles: rgba(notes[2]),
        environment0: rgba(lights[0]),
        environment1: rgba(lights[1]),
        environment0_boost: rgba(lights[2]),
        environment1_boost: rgba(lights[3]),
        environment_w: None,
        environment_w_boost: None,
    })
}

fn without_keys(custom: &RawValue) -> Option<Box<RawValue>> {
    let kept: Vec<String> = CustomData::from_raw(Some(custom))
        .entries
        .iter()
        .filter(|(k, _)| !KEYS.contains(&k.as_str()))
        .map(|(k, v)| format!("{}:{}", serde_json::to_string(k).unwrap(), v.get()))
        .collect();
    if kept.is_empty() {
        return None;
    }
    RawValue::from_string(format!("{{{}}}", kept.join(","))).ok()
}

/// The info with each difficulty's SongCore colors as a scheme of its own and their keys removed. A difficulty with
/// an override scheme keeps its keys: SongCore ignores them for it.
pub fn to_schemes(
    info: &InfoDoc,
    environments: &HashMap<String, EnvironmentDefaults>,
    warnings: &mut Vec<String>,
) -> InfoDoc {
    let mut out = info.clone();
    let first_added = out.color_schemes.len();
    let InfoDoc {
        sets,
        color_schemes,
        ..
    } = &mut out;
    for set in sets {
        for entry in &mut set.difficulties {
            let overridden = entry
                .color_scheme
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| info.color_schemes.get(i))
                .is_some_and(|s| s.use_override);
            let Some(custom) = entry.custom_data.as_ref().filter(|_| !overridden) else {
                continue;
            };
            let value: serde_json::Value = serde_json::from_str(custom.get()).unwrap_or_default();
            let songcore = songcore_custom_colors(&value);
            if !songcore.any() {
                continue;
            }
            let label = format!("{} {}", set.characteristic, entry.difficulty);
            let environment = info.environment_for(&set.characteristic, &entry.difficulty);
            let Some((boost, colors)) = environments
                .get(environment)
                .and_then(|e| e.colors.as_ref().map(|c| (e.boost, c)))
            else {
                warnings.push(format!(
                    "{label}: SongCore colors are not converted: {environment}'s default colors are unknown."
                ));
                continue;
            };
            if songcore.env_white.is_some() || songcore.env_white_boost.is_some() {
                warnings.push(format!(
                    "{label}: SongCore's white light colors are dropped: v4 color schemes have none."
                ));
            }
            entry.custom_data = without_keys(custom);
            let Some(new) = scheme(label, &songcore, boost, colors) else {
                continue;
            };
            let same = |s: &ColorSchemeDoc| {
                ColorSchemeDoc {
                    name: new.name.clone(),
                    ..s.clone()
                } == new
            };
            let at = match color_schemes[first_added..].iter().position(same) {
                Some(i) => first_added + i,
                None => {
                    color_schemes.push(new);
                    color_schemes.len() - 1
                }
            };
            entry.color_scheme = Some(at as i32);
        }
    }
    out
}
