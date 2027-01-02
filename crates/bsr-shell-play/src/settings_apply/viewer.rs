use bsr_shell_core::json::{obj_get, obj_set, Json, Object};
use bsr_shell_core::number::js_parse_int;
use bsr_shell_core::settings::trails::{
    hand_trails, TrailStyle, CUSTOM_SABERS, CUSTOM_TRAIL_CLAMP, CUSTOM_TRAIL_COLOR,
    CUSTOM_TRAIL_FLIP, GAME_TRAIL_LENGTH, HAND_KEYS, SABER_LENGTH, SABER_ROTATION, TRAIL_TYPE,
    TRAIL_WIDTH,
};
use bsr_shell_core::settings::Settings;

use super::{Applier, Call};
use crate::js::{if_nan, js_or, lookup_setting, not_false, text_or_empty};

pub(super) const SWITCH_KEYS: [&str; 23] = [
    "reducedDebris",
    "cutSparks",
    "saberWidth",
    SABER_LENGTH,
    SABER_ROTATION,
    CUSTOM_TRAIL_COLOR,
    CUSTOM_TRAIL_FLIP,
    CUSTOM_TRAIL_CLAMP,
    CUSTOM_SABERS,
    HAND_KEYS[0],
    HAND_KEYS[1],
    TRAIL_TYPE,
    "trailLength",
    GAME_TRAIL_LENGTH,
    TRAIL_WIDTH,
    "tipTrail",
    "goodTdColor",
    "badTdColor",
    "showHitboxes",
    "showSaberAxes",
    "headsetOpacity",
    "showEyeTracking",
    "eyeTrackingSmoothing",
];
pub(super) const GAME_KEYS: [&str; 9] = [
    "hideNoteSpawnEffect",
    "arcVisibility",
    "saberTrailIntensity",
    "smokeGraphics",
    "screenDisplacementEffects",
    "maxShockwaveParticles",
    "mirrorQuality",
    "mainEffect",
    "preciseParticles",
];
pub(super) const CHROMA_KEYS: [&str; 3] = [
    "chromaEventsDisabled",
    "chromaEnvironmentDisabled",
    "chromaNoteColorsDisabled",
];
pub(super) const SONG_VIEW_KEYS: [&str; 4] = [
    "songViewGrid",
    "songViewSpectrogram",
    "songViewChannels",
    "songViewSpectrogramStyle",
];
pub(super) const SIDE_VIEW_PREFIX: &str = "orthographic";
pub const SIDE_VIEWS: [&str; 3] = ["Back", "Right", "Top"];

const ARC_INTENSITIES: [(&str, f64); 4] = [
    ("none", 0.0),
    ("low", 0.5),
    ("standard", 1.0),
    ("high", 1.5),
];
const MIRROR_QUALITIES: [(&str, f64); 3] = [("off", 0.0), ("medium", 1.0), ("high", 2.0)];
const EFFECTS_FILTERS: [(&str, f64); 4] = [
    ("all", 0.0),
    ("strobeFilter", 1.0),
    ("none", 2.0),
    ("off", 3.0),
];
const PLATFORM_PART: &str = "obj:platform";

const DEFAULT_TRAIL_LENGTH: f64 = 20.0;
const DEFAULT_GAME_TRAIL_LENGTH: f64 = 24.0;
const DEFAULT_ANTI_ALIASING: f64 = 4.0;
const NO_FULLSCREEN_VIEW: f64 = -1.0;

fn rgb_loose(value: Option<&Json>) -> [f64; 3] {
    let text = text_or_empty(value).replacen('#', "", 1);
    let chars: Vec<char> = text.chars().collect();
    [0, 2, 4].map(|i| {
        let pair: String = chars.iter().skip(i).take(2).collect();
        js_or(js_parse_int(&pair, 16) / 255.0, 0.0)
    })
}

fn side_view_key(view: &str, field: &str) -> String {
    format!("{SIDE_VIEW_PREFIX}{view}{field}")
}

fn trail_code(style: TrailStyle) -> f64 {
    match style {
        TrailStyle::Bright => 0.0,
        TrailStyle::Dim => 1.0,
        TrailStyle::TimeDependence => 2.0,
        TrailStyle::Slim => 3.0,
        TrailStyle::None => 4.0,
    }
}

impl Applier {
    pub(super) fn switches(&mut self, settings: &Settings) -> Vec<Call> {
        let percent = |key: &str, default: f64| {
            let value = settings.num(key);
            if value.is_nan() {
                default
            } else {
                value / 100.0
            }
        };
        let mut calls = vec![Call::SetSwitches {
            debris: !settings.truthy("reducedDebris"),
            saber_width: percent("saberWidth", 1.0),
            saber_length: percent(SABER_LENGTH, 1.0),
            saber_rotation: if_nan(settings.num(SABER_ROTATION), 0.0),
            cut_sparks: settings.truthy("cutSparks"),
            custom_trail_saber_colors: settings.get(CUSTOM_TRAIL_COLOR).and_then(Json::as_str)
                == Some("saber"),
            custom_trail_flip: settings.truthy(CUSTOM_TRAIL_FLIP),
            custom_trail_clamp: settings.truthy(CUSTOM_TRAIL_CLAMP),
        }];
        let styles = hand_trails(&|key| settings.get(key).cloned());
        let length = settings.num("trailLength");
        let game_length = settings.num(GAME_TRAIL_LENGTH);
        let trail_width = settings.num(TRAIL_WIDTH);
        let cover = if trail_width.is_nan() {
            1.0
        } else {
            trail_width.min(100.0).max(1.0) / 100.0
        };
        let tip = settings.truthy("tipTrail");
        calls.push(Call::SetGameTrail {
            length: if_nan(game_length, DEFAULT_GAME_TRAIL_LENGTH),
            cover,
        });
        let styled = styles
            .iter()
            .any(|style| !matches!(style, TrailStyle::Bright | TrailStyle::None));
        calls.push(Call::SetTrailStyle {
            kinds: styles.map(trail_code),
            lengths: styles.map(|style| {
                if style == TrailStyle::Bright {
                    if_nan(game_length, DEFAULT_GAME_TRAIL_LENGTH)
                } else {
                    if_nan(length, DEFAULT_TRAIL_LENGTH)
                }
            }),
            good: if styled {
                rgb_loose(settings.get("goodTdColor"))
            } else {
                [0.0; 3]
            },
            bad: if styled {
                rgb_loose(settings.get("badTdColor"))
            } else {
                [0.0; 3]
            },
            cover,
            tip,
        });
        let headset = js_or(settings.num("headsetOpacity"), 0.0) / 100.0;
        if headset > 0.0 && !self.headset_requested {
            self.headset_requested = true;
            calls.push(Call::LoadHeadsetModel);
        }
        calls.push(Call::SetDebugViews {
            hitboxes: settings.truthy("showHitboxes"),
            axes: settings.truthy("showSaberAxes"),
            headset,
            gaze: settings.truthy("showEyeTracking"),
            gaze_smoothing_ms: js_or(settings.num("eyeTrackingSmoothing"), 0.0),
        });
        calls
    }

    pub(super) fn side_views(&mut self, settings: &Settings) -> Vec<Call> {
        let mut calls: Vec<Call> = SIDE_VIEWS
            .iter()
            .enumerate()
            .map(|(index, view)| Call::SetSideView {
                index: index as f64,
                enabled: settings.truthy(&side_view_key(view, "Enabled")),
                frustum: settings.num(&side_view_key(view, "Frustum")),
                far: settings.num(&side_view_key(view, "Far")),
                pan_x: js_or(settings.num(&side_view_key(view, "PanX")), 0.0),
                pan_y: js_or(settings.num(&side_view_key(view, "PanY")), 0.0),
            })
            .collect();
        calls.push(self.fullscreen_call(settings));
        calls
    }

    pub fn toggle_fullscreen(&mut self, settings: &Settings, view: Option<usize>) -> Call {
        self.fullscreen = if self.fullscreen == view { None } else { view };
        self.fullscreen_call(settings)
    }

    fn fullscreen_call(&mut self, settings: &Settings) -> Call {
        if let Some(index) = self.fullscreen {
            if !settings.truthy(&side_view_key(SIDE_VIEWS[index], "Enabled")) {
                self.fullscreen = None;
            }
        }
        Call::SetSideViewFullscreen(
            self.fullscreen
                .map_or(NO_FULLSCREEN_VIEW, |index| index as f64),
        )
    }
}

pub(super) fn game_options(settings: &Settings) -> Call {
    Call::SetGameOptions {
        hide_spawn_effect: settings.truthy("hideNoteSpawnEffect"),
        arc_intensity: lookup_setting(settings, "arcVisibility", &ARC_INTENSITIES).unwrap_or(1.0),
        trail_intensity: if_nan(settings.num("saberTrailIntensity"), 0.5),
        smoke: not_false(settings, "smokeGraphics"),
        screen_displacement: not_false(settings, "screenDisplacementEffects"),
        shockwaves: settings.num("maxShockwaveParticles") > 0.0,
        mirror: lookup_setting(settings, "mirrorQuality", &MIRROR_QUALITIES).unwrap_or(2.0),
        bloom: not_false(settings, "mainEffect"),
        precise_particles: settings.truthy("preciseParticles"),
    }
}

pub(super) fn song_view(settings: &Settings) -> Call {
    Call::SetSongView {
        grid: settings.truthy("songViewGrid"),
        spectrogram: settings.truthy("songViewSpectrogram"),
        channels: settings.truthy("songViewChannels"),
        relief: settings
            .get("songViewSpectrogramStyle")
            .is_some_and(|s| s.to_js_string() == "3d"),
    }
}

pub(super) fn anti_aliasing(settings: &Settings) -> Call {
    let level = settings
        .get("antiAliasing")
        .map_or(f64::NAN, |value| js_parse_int(&value.to_js_string(), 10));
    Call::SetAntiAliasing(if_nan(level, DEFAULT_ANTI_ALIASING))
}

/// `player`: the replay's own preset (`recorded`), all effects when it has none.
pub(super) fn effects_filter(settings: &Settings, recorded: Option<f64>) -> Call {
    if settings.is("environmentEffects", "player") {
        return Call::SetEffectsFilter(recorded.unwrap_or(0.0));
    }
    Call::SetEffectsFilter(
        lookup_setting(settings, "environmentEffects", &EFFECTS_FILTERS).unwrap_or(0.0),
    )
}

/// The stored parts, and with hidePlatform the platform of the loaded environment (`pack`).
pub(super) fn env_parts(settings: &Settings, pack: Option<&str>) -> Call {
    let mut map = match settings.get("envParts") {
        Some(Json::Obj(map)) => map.clone(),
        _ => Object::new(),
    };
    if let Some(pack) = pack.filter(|_| settings.truthy("hidePlatform")) {
        // `[...(map[pack] || []), part]`: a string spreads into its characters
        let stored: Vec<Json> = match obj_get(&map, pack) {
            Some(Json::Arr(stored)) => stored.clone(),
            Some(Json::Str(text)) => text.chars().map(|c| Json::Str(c.into())).collect(),
            _ => Vec::new(),
        };
        let mut parts: Vec<Json> = Vec::new();
        for part in stored.into_iter().chain([Json::str(PLATFORM_PART)]) {
            if !parts.contains(&part) {
                parts.push(part);
            }
        }
        obj_set(&mut map, pack, Json::Arr(parts));
    }
    Call::SetEnvParts(Json::Obj(map).stringify())
}

pub(super) fn chroma(settings: &Settings) -> Call {
    let [events_disabled, environment_disabled, note_colors_disabled] =
        CHROMA_KEYS.map(|key| settings.truthy(key));
    Call::SetChroma {
        events_disabled,
        environment_disabled,
        note_colors_disabled,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn switch_keys() {
        let mut keys = super::SWITCH_KEYS.to_vec();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "badTdColor",
                "customSaberEnabled",
                "customSaberTrailColor",
                "customTrailClamp",
                "customTrailFlip",
                "customTrailLeft",
                "customTrailRight",
                "cutSparks",
                "eyeTrackingSmoothing",
                "gameTrailLength",
                "goodTdColor",
                "headsetOpacity",
                "reducedDebris",
                "saberLength",
                "saberRotation",
                "saberWidth",
                "showEyeTracking",
                "showHitboxes",
                "showSaberAxes",
                "tipTrail",
                "trailLength",
                "trailType",
                "trailWidth",
            ]
        );
    }
}
