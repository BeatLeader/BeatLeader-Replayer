use super::*;

/// BeatLeader's profile setups, the mod's EquippedPresets: (key, category, hand).
pub const SETUP_LISTS: [(&str, u8, u8); 11] = {
    use ext::category::*;
    [
        ("leftSabers", SABERS, 0),
        ("rightSabers", SABERS, 1),
        ("leftNotes", NOTES, 0),
        ("rightNotes", NOTES, 1),
        ("bombs", BOMBS, 0),
        ("leftControllers", CONTROLLERS, 0),
        ("rightControllers", CONTROLLERS, 1),
        ("leftMenu", MENU, 0),
        ("rightMenu", MENU, 1),
        ("platform", PLATFORM, 0),
        ("headset", HEADSET, 0),
    ]
};

/// Clamped as BeatLeader stores them; a missing value is the mod's identity (visibility:
/// Everything).
pub fn group_settings(g: &serde_json::Value) -> ext::GroupSettings {
    let num = |v: &serde_json::Value, lo: f64, hi: f64, d: f32| {
        v.as_f64()
            .filter(|x| x.is_finite())
            .map_or(d, |x| x.clamp(lo, hi) as f32)
    };
    let c = &g["colorSettings"];
    let color = ext::ColorSettings {
        ty: enum4(&c["type"]),
        hue: num(&c["hue"], -1.0, 1.0, 0.0),
        saturation: num(&c["saturation"], 0.0, 10.0, 1.0),
        value: num(&c["value"], 0.0, 10.0, 1.0),
        hue_shift_per_second: num(&c["hueShiftPerSecond"], -10.0, 10.0, 0.0),
        fake_glow_multiplier: num(&c["fakeGlowMultiplier"], 0.0, 10.0, 1.0),
        color_source: enum4(&c["colorSource"]),
    };
    let t = &g["tweaks"];
    let tweak = |k: &str| num(&t[k], 0.0, 10.0, 1.0);
    let tweaks = ext::Tweaks {
        scale: tweak("scaleMultiplier"),
        thickness: tweak("thicknessMultiplier"),
        blur: tweak("blurMultiplier"),
        trail_length: tweak("trailLengthMultiplier"),
        trail_width: tweak("trailWidthMultiplier"),
        particles_count: tweak("particlesCountMultiplier"),
        distortion: tweak("distortionMultiplier"),
    };
    ext::GroupSettings {
        color,
        tweaks,
        ignore_smoothing: g["ignoreSmoothing"].as_bool() == Some(true),
        visibility: visibility(&g["visibility"]),
    }
}

fn enum4(v: &serde_json::Value) -> u8 {
    v.as_u64().filter(|&x| x <= 3).unwrap_or(0) as u8
}

/// VisibilitySettings' JSON; a missing value is Everything's.
fn visibility(v: &serde_json::Value) -> ext::Visibility {
    let e = ext::Visibility::EVERYTHING;
    if !v.is_object() {
        return e;
    }
    let flag = |v: &serde_json::Value, d: bool| v.as_bool().unwrap_or(d);
    ext::Visibility {
        mode: u8::from(v["mode"].as_u64() == Some(1)),
        hmd: flag(&v["hmd"], e.hmd),
        desktop: flag(&v["desktop"], e.desktop),
        reflections: flag(&v["reflections"], e.reflections),
        layer_override: v["layerOverride"]
            .as_u64()
            .filter(|&l| l <= 31)
            .map(|l| l as u8),
        in_game: flag(&v["inGame"], e.in_game),
        in_menu: flag(&v["inMenu"], e.in_menu),
        in_vr: flag(&v["inVR"], e.in_vr),
        in_fpfc: flag(&v["inFPFC"], e.in_fpfc),
    }
}

/// PreferencesConfig's names of the VanillaEffects, in [`ext::vanilla_effect`] order.
pub const VANILLA_EFFECT_NAMES: [&str; ext::vanilla_effect::COUNT] = [
    "CutSparks",
    "ArcSparks",
    "BombExplosion",
    "SaberClash",
    "WallSparks",
    "FloorSparks",
    "BurnMarks",
];

/// The player's preferences from a ReeSabers.json (PreferencesConfig): `Vanilla<effect>Mode` and
/// `Vanilla<effect>Visibility`. A missing key is the mod's default; a mode it doesn't know
/// resolves as Auto.
pub fn preferences(doc: &serde_json::Value) -> ext::Preferences {
    let mut p = ext::Preferences::default();
    for (s, name) in p.effects.iter_mut().zip(VANILLA_EFFECT_NAMES) {
        s.mode = enum4(&doc[format!("Vanilla{name}Mode")]);
        s.visibility = visibility(&doc[format!("Vanilla{name}Visibility")]);
    }
    p
}

/// The preferences BeatLeader keeps with a setup (`setup.preferences`): per effect under
/// `effects.<camelCase name>`, `mode` and Custom's `visibility`. Null, or a missing effect, is the
/// mod's default (Auto, Everything).
pub fn setup_preferences(preferences: &serde_json::Value) -> ext::Preferences {
    let mut p = ext::Preferences::default();
    let effects = &preferences["effects"];
    for (s, name) in p.effects.iter_mut().zip(VANILLA_EFFECT_NAMES) {
        let key = name[..1].to_ascii_lowercase() + &name[1..];
        let effect = &effects[key.as_str()];
        s.mode = enum4(&effect["mode"]);
        s.visibility = visibility(&effect["visibility"]);
    }
    p
}

/// `file`: a local preset (bsr-shot's setups).
#[derive(Clone, Debug, PartialEq)]
pub struct SetupGroup {
    pub slot: ext::Slot,
    pub preset_id: u64,
    pub file_id: u64,
    pub file: Option<String>,
    pub settings: ext::GroupSettings,
}

/// A group naming no file (neither a fileId nor a file) is left out, as BeatLeader does.
pub fn setup_groups(doc: &serde_json::Value) -> Vec<SetupGroup> {
    let mut out = Vec::new();
    for (key, category, hand) in SETUP_LISTS {
        let Some(list) = doc["equipped"][key].as_array() else {
            continue;
        };
        let groups = list
            .iter()
            .filter(|g| g["fileId"].as_u64().is_some_and(|f| f > 0) || g["file"].is_string());
        for (index, g) in groups.take(ext::MAX_GROUPS as usize).enumerate() {
            out.push(SetupGroup {
                slot: ext::Slot {
                    category,
                    hand,
                    index: index as u8,
                },
                preset_id: g["presetId"].as_u64().unwrap_or(0),
                file_id: g["fileId"].as_u64().unwrap_or(0),
                file: g["file"].as_str().map(str::to_owned),
                settings: group_settings(g),
            });
        }
    }
    out
}
