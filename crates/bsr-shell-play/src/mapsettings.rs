//! web/map-settings.js's pure part: a map's settings request (Heck's SettingsSetter: the played difficulty's
//! `_settings`) as the viewer's settings, the not-applied fields for the banner, and the settings a Vivify map controls.

use bsr_shell_core::json::{obj_get, obj_set, Json};

type Obj = Vec<(String, Json)>;

/// The request for the settings' map layer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapRequest {
    pub values: Obj,
    pub sources: Obj,
    /// (path, raw value, reason): fields that do not apply to a replay.
    pub skipped: Vec<(String, Json, &'static str)>,
    /// (path, raw value): values Heck could not convert.
    pub invalid: Vec<(String, Json)>,
}

/// A value Heck could not convert.
struct Invalid;

fn finite(v: &Json) -> Option<f64> {
    match v {
        Json::Num(n) if n.is_finite() => Some(*n),
        _ => None,
    }
}

/// A number is true when non-zero; strings only where Heck parses them (`strings`: the graphics group).
fn as_bool(v: &Json, strings: bool) -> Result<bool, Invalid> {
    match v {
        Json::Bool(b) => Ok(*b),
        _ if finite(v).is_some() => Ok(finite(v) != Some(0.0)),
        Json::Str(s) if strings => match s.trim().to_lowercase().as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(Invalid),
        },
        _ => Err(Invalid),
    }
}

/// Convert.ToInt32: a double rounds half to even; integer strings where Heck parses them.
fn as_int(v: &Json, strings: bool) -> Result<f64, Invalid> {
    match v {
        Json::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        _ if finite(v).is_some() => {
            let v = finite(v).unwrap();
            let r = (v + 0.5).floor();
            Ok(if (v % 1.0).abs() == 0.5 { 2.0 * (v / 2.0 + 0.5).floor() } else { r })
        }
        Json::Str(s) if strings => {
            let t = s.trim();
            let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                Ok(bsr_shell_core::json::js_parse_int(t, 10))
            } else {
                Err(Invalid)
            }
        }
        _ => Err(Invalid),
    }
}

fn as_float(v: &Json) -> Result<f64, Invalid> {
    match v {
        Json::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        _ => finite(v).ok_or(Invalid),
    }
}

fn strict_bool(v: &Json) -> Result<bool, Invalid> {
    match v {
        Json::Bool(b) => Ok(*b),
        _ => Err(Invalid),
    }
}

fn preset(v: &Json) -> Result<Json, Invalid> {
    match v.as_str() {
        Some("AllEffects") => Ok(Json::str("all")),
        Some("StrobeFilter") => Ok(Json::str("strobeFilter")),
        Some("NoEffects") => Ok(Json::str("none")),
        _ => Err(Invalid),
    }
}

const MIRROR: [&str; 4] = ["off", "medium", "medium", "high"];

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

struct Applied {
    group: &'static str,
    field: &'static str,
    /// The settings key.
    key: &'static str,
    /// Ok(None): nothing to apply.
    read: fn(&Json) -> Result<Option<Json>, Invalid>,
    /// The difficulties it applies to.
    when: Option<fn(&str) -> bool>,
    /// The value when the group lacks the field.
    missing: Option<bool>,
}

fn is_expert_plus(d: &str) -> bool {
    d.eq_ignore_ascii_case("expertplus")
}

/// In map-settings.js's order.
const APPLIED: [Applied; 18] = [
    Applied { group: "_playerOptions", field: "_reduceDebris", key: "reducedDebris", read: |v| Ok(Some(Json::Bool(as_bool(v, false)?))), when: None, missing: None },
    Applied { group: "_playerOptions", field: "_noTextsAndHuds", key: "showHud", read: |v| Ok(Some(Json::Bool(!as_bool(v, false)?))), when: None, missing: None },
    Applied { group: "_playerOptions", field: "_saberTrailIntensity", key: "saberTrailIntensity", read: |v| Ok(Some(Json::Num(clamp01(as_float(v)?)))), when: None, missing: None },
    Applied { group: "_playerOptions", field: "_hideNoteSpawnEffect", key: "hideNoteSpawnEffect", read: |v| Ok(Some(Json::Bool(as_bool(v, false)?))), when: None, missing: None },
    // The game's SFX volume is the hit sounds' part of the master.
    Applied { group: "_playerOptions", field: "_sfxVolume", key: "hitSoundMix", read: |v| Ok(Some(Json::Num(clamp01(as_float(v)?)))), when: None, missing: None },
    Applied { group: "_playerOptions", field: "_environmentEffectsFilterDefaultPreset", key: "environmentEffects", read: |v| Ok(Some(preset(v)?)), when: Some(|d| !is_expert_plus(d)), missing: None },
    Applied { group: "_playerOptions", field: "_environmentEffectsFilterExpertPlusPreset", key: "environmentEffects", read: |v| Ok(Some(preset(v)?)), when: Some(is_expert_plus), missing: None },
    Applied { group: "_environments", field: "_overrideEnvironments", key: "environment", read: |v| Ok(if as_bool(v, false)? { None } else { Some(Json::str("map")) }), when: None, missing: Some(false) },
    Applied { group: "_colors", field: "_overrideDefaultColors", key: "colorOverride", read: |v| Ok(Some(Json::Bool(as_bool(v, false)?))), when: None, missing: Some(false) },
    Applied { group: "_graphics", field: "_mirrorGraphicsSettings", key: "mirrorQuality", read: |v| Ok(Some(Json::str(MIRROR[as_int(v, true)?.clamp(0.0, 3.0) as usize]))), when: None, missing: None },
    Applied { group: "_graphics", field: "_mainEffectGraphicsSettings", key: "mainEffect", read: |v| Ok(Some(Json::Bool(as_int(v, true)? != 0.0))), when: None, missing: None },
    Applied { group: "_graphics", field: "_smokeGraphicsSettings", key: "smokeGraphics", read: |v| Ok(Some(Json::Bool(as_bool(v, true)?))), when: None, missing: None },
    Applied { group: "_graphics", field: "_screenDisplacementEffectsEnabled", key: "screenDisplacementEffects", read: |v| Ok(Some(Json::Bool(as_bool(v, true)?))), when: None, missing: None },
    Applied { group: "_graphics", field: "_maxShockwaveParticles", key: "maxShockwaveParticles", read: |v| Ok(Some(Json::str(if as_int(v, true)? > 0.0 { "1" } else { "0" }))), when: None, missing: None },
    Applied { group: "_chroma", field: "_disableChromaEvents", key: "chromaEventsDisabled", read: |v| Ok(Some(Json::Bool(strict_bool(v)?))), when: None, missing: None },
    Applied { group: "_chroma", field: "_disableEnvironmentEnhancements", key: "chromaEnvironmentDisabled", read: |v| Ok(Some(Json::Bool(strict_bool(v)?))), when: None, missing: None },
    Applied { group: "_chroma", field: "_disableNoteColoring", key: "chromaNoteColorsDisabled", read: |v| Ok(Some(Json::Bool(strict_bool(v)?))), when: None, missing: None },
    // For the map preview's Zen Mode (replays never play Zen): true keeps every wall.
    Applied { group: "_chroma", field: "_forceZenModeWalls", key: "zenWalls", read: |v| Ok(Some(Json::str(if strict_bool(v)? { "all" } else { "none" }))), when: None, missing: None },
];

const RECORDED: &str = "recorded in the replay";
const RECORDED_MODIFIERS: &str = "recorded in the replay (its modifiers)";
const JUMP: &str = "the replay's jump distance applies (Note jump: Recorded)";
const OWN_SOUNDS: &str = "the viewer's hit sounds are its own mix";

/// The fields that do not apply to a replay, and why ('group.*': the whole group).
const NOT_APPLIED: [(&str, &str); 17] = [
    ("_playerOptions._leftHanded", RECORDED),
    ("_playerOptions._playerHeight", RECORDED),
    ("_playerOptions._automaticPlayerHeight", RECORDED),
    ("_playerOptions._noteJumpDurationTypeSettings", JUMP),
    ("_playerOptions._noteJumpFixedDuration", JUMP),
    ("_playerOptions._noteJumpStartBeatOffset", JUMP),
    ("_playerOptions._adaptiveSfx", OWN_SOUNDS),
    ("_playerOptions._noFailEffects", "no viewer setting (the MISS / X effects belong to Hit scores)"),
    ("_playerOptions._advancedHud", "the viewer's HUD is its own"),
    ("_playerOptions._autoRestart", "gameplay only"),
    ("_modifiers.*", RECORDED_MODIFIERS),
    ("_environments._overrideEnvironments", "true: the viewer keeps no override environments"),
    ("_graphics._burnMarkTrailsEnabled", "the viewer draws no saber burn marks"),
    ("_chroma._useCustomEnvironment", "needs your own saved environments"),
    ("_countersPlus.*", "Counters+ is not part of the viewer's HUD"),
    ("_uiTweaks.*", "UITweaks is not part of the viewer's HUD"),
    ("_noteTweaks.*", "NoteTweaks is not part of the viewer"),
];

fn not_applied(path: &str) -> Option<&'static str> {
    NOT_APPLIED.iter().find(|(p, _)| *p == path).map(|(_, r)| *r)
}

const GROUP_NAMES: [(&str, &str); 9] = [("_playerOptions", "Player Options"), ("_modifiers", "Modifiers"), ("_environments", "Environments"), ("_colors", "Colors"), ("_graphics", "Graphics"), ("_chroma", "Chroma"), ("_countersPlus", "Counters+"), ("_uiTweaks", "UITweaks"), ("_noteTweaks", "NoteTweaks")];

const FIELD_NAMES: [(&str, &str); 30] = [
    ("_leftHanded", "Left Handed Mode"),
    ("_playerHeight", "Player Height"),
    ("_automaticPlayerHeight", "Automatic Player Height"),
    ("_sfxVolume", "SFX Volume"),
    ("_noFailEffects", "No Fail Effects"),
    ("_advancedHud", "Advanced HUD"),
    ("_autoRestart", "Auto Restart on Fail"),
    ("_noteJumpDurationTypeSettings", "Jump Duration Type"),
    ("_noteJumpFixedDuration", "Jump Duration"),
    ("_noteJumpStartBeatOffset", "Note Jump Offset"),
    ("_adaptiveSfx", "Adaptive SFX"),
    ("_energyType", "Energy Type"),
    ("_noFailOn0Energy", "No Fail"),
    ("_instaFail", "1 Life"),
    ("_failOnSaberClash", "Fail on Saber Clash"),
    ("_enabledObstacleType", "Enabled Obstacles"),
    ("_fastNotes", "Fast Notes"),
    ("_strictAngles", "Strict Angles"),
    ("_disappearingArrows", "Disappearing Arrows"),
    ("_ghostNotes", "Ghost Notes"),
    ("_noBombs", "No Bombs"),
    ("_songSpeed", "Song Speed"),
    ("_noArrows", "No Arrows"),
    ("_proMode", "Pro Mode"),
    ("_zenMode", "Zen Mode"),
    ("_smallCubes", "Small Notes"),
    ("_overrideEnvironments", "Override Default Environments"),
    ("_burnMarkTrailsEnabled", "Burn Mark Trails"),
    ("_forceZenModeWalls", "Force Zen Mode Walls"),
    ("_useCustomEnvironment", "Use Custom Environment"),
];

const MOD_GROUPS: [&str; 3] = ["_countersPlus", "_uiTweaks", "_noteTweaks"];

fn lookup(table: &[(&'static str, &'static str)], k: &str) -> Option<&'static str> {
    table.iter().find(|(a, _)| *a == k).map(|(_, b)| *b)
}

/// `settings`: the raw `_settings`; `difficulty`: the played difficulty's name in the info.
pub fn map_request(settings: &Json, difficulty: &str) -> MapRequest {
    let mut out = MapRequest::default();
    let Json::Obj(settings) = settings else { return out };
    for f in &APPLIED {
        let Some(Json::Obj(group)) = obj_get(settings, f.group) else { continue };
        if f.when.is_some_and(|w| !w(difficulty)) {
            continue;
        }
        let has = obj_get(group, f.field).is_some_and(|v| *v != Json::Null);
        if !has && f.missing.is_none() {
            continue;
        }
        let raw = if has { obj_get(group, f.field).unwrap().clone() } else { Json::Bool(f.missing.unwrap()) };
        let path = format!("{}.{}", f.group, f.field);
        let value = match (f.read)(&raw) {
            Ok(v) => v,
            Err(Invalid) => {
                out.invalid.push((path, raw));
                continue;
            }
        };
        let Some(value) = value else {
            out.skipped.push((path.clone(), raw, not_applied(&path).unwrap_or("no viewer setting")));
            continue;
        };
        obj_set(&mut out.values, f.key, value);
        obj_set(&mut out.sources, f.key, Json::str(&format!("{path}: {}", if has { raw.stringify() } else { "absent (false)".to_owned() })));
    }
    for (g, group) in settings {
        let Json::Obj(group) = group else { continue };
        for (field, value) in group {
            let path = format!("{g}.{field}");
            if APPLIED.iter().any(|f| f.group == g && f.field == field) || *value == Json::Null {
                continue;
            }
            if let Some(reason) = not_applied(&path).or_else(|| not_applied(&format!("{g}.*"))) {
                out.skipped.push((path, value.clone(), reason));
            }
        }
    }
    out
}

/// (label, value, reason) per not-applied field; a mod's group in one line.
pub fn skipped_lines(skipped: &[(String, Json, &'static str)]) -> Vec<(String, String, &'static str)> {
    let mut lines = Vec::new();
    let mut groups: Vec<(String, Vec<&'static str>)> = Vec::new();
    for (path, value, reason) in skipped {
        let (g, f) = path.split_once('.').unwrap_or((path.as_str(), ""));
        if MOD_GROUPS.contains(&g) {
            match groups.iter_mut().find(|(k, _)| k == g) {
                Some((_, l)) => l.push(reason),
                None => groups.push((g.to_owned(), vec![reason])),
            }
            continue;
        }
        lines.push((format!("[{}] {}", lookup(&GROUP_NAMES, g).unwrap_or(g), lookup(&FIELD_NAMES, f).unwrap_or(f)), value.stringify(), *reason));
    }
    for (g, list) in groups {
        lines.push((format!("[{}] {} setting{}", lookup(&GROUP_NAMES, &g).unwrap_or(&g), list.len(), if list.len() > 1 { "s" } else { "" }), String::new(), list[0]));
    }
    lines
}

const VIVIFY_NOTES: &str = "Set by this Vivify map: its own notes, bombs and chains are drawn instead of the game's; the note size and highlights do not apply to them.";
const VIVIFY_TRAILS: &str = "Set by this Vivify map: it draws its own saber trails, at the game's length and width, whatever the trail style, length, width or tip trail.";
const VIVIFY_TRAIL_TYPE: &str = "This Vivify map draws its own saber trails: every trail type shows them; None hides all trails.";
const VIVIFY_SABERS: &str = "Set by this Vivify map: its own sabers are drawn at their own size.";
const TRAIL_KEYS: [&str; 7] = ["trailType", "trailLength", "gameTrailLength", "trailWidth", "tipTrail", "goodTdColor", "badTdColor"];

/// Player.vivify_controlled's settings -> (key, the tag's text, locked); "notes" stands for every Notes row.
pub fn vivify_marks(controlled: &Json) -> Vec<(String, &'static str, bool)> {
    let mut marks: Vec<(String, &'static str, bool)> = Vec::new();
    let Some(keys) = controlled.get("settings").and_then(Json::as_array) else { return marks };
    for k in keys {
        let Some(key) = k.as_str() else { continue };
        let m = match key {
            "notes" => (VIVIFY_NOTES, true),
            "trailType" => (VIVIFY_TRAIL_TYPE, false),
            k if TRAIL_KEYS.contains(&k) => (VIVIFY_TRAILS, true),
            "saberWidth" => (VIVIFY_SABERS, true),
            _ => ("Set by this Vivify map.", true),
        };
        match marks.iter_mut().find(|(k, _, _)| k == key) {
            Some(e) => (e.1, e.2) = m,
            None => marks.push((key.to_owned(), m.0, m.1)),
        }
    }
    marks
}

/// A numeric string as its number's text, so a range's "0.5" and a request's 0.5 compare equal.
pub fn norm(v: Option<&Json>) -> String {
    match v {
        None => "undefined".into(),
        // isFinite(Number(v)), hex forms aside.
        Some(Json::Str(s)) if !s.trim().is_empty() => match s.trim().parse::<f64>() {
            Ok(n) if n.is_finite() => bsr_shell_core::json::js_number(n),
            _ => s.clone(),
        },
        Some(v) => v.to_js_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_to_even() {
        assert_eq!(as_int(&Json::Num(2.5), false).ok(), Some(2.0));
        assert_eq!(as_int(&Json::Num(3.5), false).ok(), Some(4.0));
        assert_eq!(as_int(&Json::Num(-2.5), false).ok(), Some(-2.0));
        assert_eq!(as_int(&Json::Num(1.4), false).ok(), Some(1.0));
    }
}
