use std::fmt;

use super::trails::{
    CUSTOM_TRAIL_CLAMP, CUSTOM_TRAIL_COLOR, CUSTOM_TRAIL_FLIP, GAME_TRAIL_LENGTH, SABER_LENGTH,
    SABER_ROTATION, TRAIL_WIDTH,
};
use crate::json::{obj_set, Json, Object};

macro_rules! object {
    ($($key:tt: $value:expr),* $(,)?) => {
        vec![$(($key.to_owned(), Json::from($value))),*]
    };
}

pub const DEFAULT_COLORS: [(&str, &str); 8] = [
    ("blueBrightEventColor", "#87c2ff"),
    ("redBrightEventColor", "#ff70b5"),
    ("blueBGColor", "#2851b8"),
    ("blueBrightBGColor", "#58bbed"),
    ("redBGColor", "#ff1f81"),
    ("redBrightBGColor", "#ff6bb0"),
    ("bombColor", "#000000"),
    ("backgroundColor", "#000000"),
];

/// TheFirstEnvironmentInfo's DefaultColorScheme (gamma).
pub const DEFAULT_SCHEME: [(&str, &str); 7] = [
    ("saberAColor", "#c81414"),
    ("saberBColor", "#288ed2"),
    ("wallColor", "#ff3030"),
    ("redEventColor", "#d91616"),
    ("blueEventColor", "#30acff"),
    ("environment0BoostColor", "#d91616"),
    ("environment1BoostColor", "#30acff"),
];

pub const RAINBOW: &str = "#ff0000,#ffff00,#00ff00,#00ffff,#0000ff,#ff00ff";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightEffect {
    Outline,
    Decal,
    Tint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightCategory {
    Miss,
    BadCut,
    Perfect,
}

pub const HIGHLIGHT_EFFECTS: [HighlightEffect; 3] = [
    HighlightEffect::Outline,
    HighlightEffect::Decal,
    HighlightEffect::Tint,
];
pub const HIGHLIGHT_CATEGORIES: [HighlightCategory; 3] = [
    HighlightCategory::Miss,
    HighlightCategory::BadCut,
    HighlightCategory::Perfect,
];

impl HighlightEffect {
    pub fn as_str(self) -> &'static str {
        match self {
            HighlightEffect::Outline => "Outline",
            HighlightEffect::Decal => "Decal",
            HighlightEffect::Tint => "Tint",
        }
    }
}

impl HighlightCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            HighlightCategory::Miss => "Miss",
            HighlightCategory::BadCut => "BadCut",
            HighlightCategory::Perfect => "115",
        }
    }
}

impl fmt::Display for HighlightEffect {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Display for HighlightCategory {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

pub fn highlight_defaults() -> Object {
    let mut out = Object::new();
    for effect in HIGHLIGHT_EFFECTS {
        for category in HIGHLIGHT_CATEGORIES {
            let mode = match (effect, category) {
                (HighlightEffect::Outline, HighlightCategory::Perfect) => "gradient",
                (HighlightEffect::Outline, _) => "color",
                _ => "off",
            };
            let color = match (effect, category) {
                (HighlightEffect::Decal, HighlightCategory::Miss) => "#808080",
                (_, HighlightCategory::BadCut) => "#ffff00",
                _ => "#ffffff",
            };
            out.extend([
                (format!("hl{effect}{category}"), Json::str(mode)),
                (format!("hl{effect}{category}Color"), Json::str(color)),
                (format!("hl{effect}{category}Gradient"), Json::str(RAINBOW)),
            ]);
        }
    }
    out
}

/// What the defaults depend on: the screen the settings are first made on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Device {
    /// Wider than 600 CSS px: the Back side view.
    pub wide: bool,
    /// A phone: touch, shorter side under 600 CSS px. No screen displacement: a tile GPU stores and reloads the
    /// multisampled targets around its grab.
    pub phone: bool,
}

impl Device {
    pub const DESKTOP: Device = Device {
        wide: true,
        phone: false,
    };
}

pub fn game_settings() -> Object {
    object! {
        "headsetOpacity": 0.0,
        "reducedDebris": false,
        "cutSparks": true,
        "showTreecks": false,
        "showEyeTracking": false,
        "noteJumpType": "replay",
        "hideNoteSpawnEffect": false,
        "arcVisibility": "standard",
        "saberTrailIntensity": 0.5,
        "environmentEffects": "all",
        "mirrorQuality": "high",
        "smokeGraphics": true,
        "screenDisplacementEffects": true,
        "maxShockwaveParticles": "1",
        "mainEffect": true,
        "antiAliasing": "4",
        "envParts": Json::Obj(Object::new()),
        GAME_TRAIL_LENGTH: 24.0,
        TRAIL_WIDTH: 100.0,
        "tipTrail": false,
        "orthographicBackEnabled": false,
        "orthographicRightEnabled": false,
        "orthographicTopEnabled": false,
        "environment": "map",
        "cinemaVideos": false,
        "cinemaQuality": "720",
        "cinemaOverrideEnvironment": true,
        "cinemaEnvironmentOverrides": true,
        "cinemaCurvedScreen": true,
        "cinemaTransparency": true,
        "cinemaCornerRoundness": 0.0,
        "cinemaOffsets": Json::Obj(Object::new()),
        "chromaEventsDisabled": false,
        "chromaEnvironmentDisabled": false,
        "chromaNoteColorsDisabled": false,
        "zenWalls": "none",
        "timelineNotePreview": "auto",
        "timelinePreviewLane": "static",
        "timelinePreviewAccurate": true,
        "timelinePreviewSpeed": 4.0,
        "timelinePreviewUnit": "beat",
        "timelinePreviewResolution": 1.0,
        "arrowSeekMode": "seconds",
        "songViewGrid": false,
        "songViewSpectrogram": false,
        "songViewChannels": false,
        "songViewHearTrack": false,
        "colorOverride": false,
        "applyPlayerSettings": false,
        "hitScores": false,
        "interpolateFrames": true,
        "noteScale": 100.0,
        "highlightErrors": false,
        "highlight115s": false,
    }
}

// In the saved order: a saved file is its JSON text.
pub fn defaults(device: Device) -> Object {
    let mut defaults = object! {
        "noteJumpType": "replay",
        "noteJumpStartBeatOffset": "0",
        "noteJumpFixedDuration": 0.5,
        "hideNoteSpawnEffect": false,
        "arcVisibility": "standard",
        "saberTrailIntensity": 0.5,
        "customSaberEnabled": false,
        "customSaberLeft": "",
        "customSaberRight": "",
        "customTrailLeft": "",
        "customTrailRight": "",
        CUSTOM_TRAIL_COLOR: "model",
        "customNoteEnabled": false,
        "customNote": "",
        "customBomb": "",
        "customDebris": "",
        "customWallEnabled": false,
        "customWall": "",
        "customProfiles": Json::Obj(Object::new()),
        "customProfile": "",
        "environmentEffects": "all",
        "mirrorQuality": if device.phone { "medium" } else { "high" },
        "smokeGraphics": true,
        "screenDisplacementEffects": !device.phone,
        "maxShockwaveParticles": "1",
        "mainEffect": true,
        "antiAliasing": "4",
        "preciseParticles": false,
        "firefoxCanvas": "auto",
        "environment": "map",
        "hidePlatform": false,
        "cinemaVideos": true,
        "cinemaQuality": "720",
        "cinemaOverrideEnvironment": true,
        "cinemaEnvironmentOverrides": true,
        "cinemaCurvedScreen": true,
        "cinemaTransparency": true,
        "cinemaCornerRoundness": 0.0,
        "cinemaOffsets": Json::Obj(Object::new()),
        "chromaEventsDisabled": false,
        "chromaEnvironmentDisabled": false,
        "chromaNoteColorsDisabled": false,
        "zenWalls": "none",
        "timelineNotePreview": if device.phone { "off" } else { "auto" },
        "timelinePreviewLane": "static",
        "timelinePreviewAccurate": true,
        "timelinePreviewSpeed": 4.0,
        "timelinePreviewUnit": "beat",
        "timelinePreviewResolution": 1.0,
        "arrowSeekMode": "seconds",
        "lightshowMode": "full",
        "colorOverride": false,
        "colorOverrideType": "all",
        "colorPreset": "thefirst",
        "settingsTab": "player",
        "applyPlayerSettings": true,
        "hitScores": true,
        "hitScoreConfig": "master",
        "hitScoreConfigs": Json::Arr(Vec::new()),
        "hitScoreItalics": true,
        "hitScoreBloom": false,
        "headsetOpacity": 100.0,
        "reducedDebris": true,
        "cutSparks": false,
        "showHitboxes": false,
        "interpolateFrames": true,
        "mapSettingsOverrides": "apply",
        "pixelRatio": 1.0,
        "fpsLimit": 0.0,
        "uiFpsLimit": 0.0,
        "saberWidth": 100.0,
        SABER_LENGTH: 100.0,
        SABER_ROTATION: 0.0,
        "showHud": true,
        "showFps": false,
        "showNoteModifierVisuals": true,
        "savedCameraDefault": false,
        "highlightErrors": false,
        "highlight115s": false,
        "noteScale": 100.0,
    };
    defaults.extend(highlight_defaults());
    defaults.extend(object! {
        "hlOutlineWidth": 3.0,
        "hlOutlineGlow": false,
        "hlGradientSpeed": 0.5,
        "realHitsounds": false,
        "disableJumps": false,
        "beatTime": "mapView",
        "barCenterTime": false,
    });
    for (key, color) in DEFAULT_COLORS.iter().chain(&DEFAULT_SCHEME) {
        obj_set(&mut defaults, key, Json::str(color));
    }
    defaults.extend(object! {
        "cameraXPosition": 0.0,
        "cameraYPosition": 0.0,
        "cameraZPosition": 1.0,
        "fov": 60.0,
        "forceForwardLookDirection": false,
        "cameraXRotation": 0.0,
        "cameraYRotation": 0.0,
        "cameraZRotation": 0.0,
        "cameraPositionSmoothing": 10.0,
        "cameraRotationSmoothing": 4.0,
        "cameraUprightTilt": 0.0,
        "playerFov": 75.0,
        "playerZPosition": 1.0,
        "playerXRotation": 0.0,
        "playerHeight": 1.8,
        "freeCameraFov": 80.0,
        "orthographicBackEnabled": device.wide,
        "orthographicBackFrustum": 1.4,
        "orthographicBackFar": 25.0,
        "orthographicRightEnabled": false,
        "orthographicRightFrustum": 2.0,
        "orthographicRightFar": 10.0,
        "orthographicTopEnabled": false,
        "orthographicTopFrustum": 2.4,
        "orthographicTopFar": 10.0,
        "orthographicBackPanX": 0.0,
        "orthographicBackPanY": 0.0,
        "orthographicRightPanX": 0.0,
        "orthographicRightPanY": 0.0,
        "orthographicTopPanX": 0.0,
        "orthographicTopPanY": 0.0,
        "fpvCameraIsOn": false,
        "saveFpvToggle": true,
        "envParts": Json::Obj(Object::new()),
        "volume": 0.3,
        "musicMix": 1.0,
        "hitSoundMix": 0.5,
        "volumeMixed": false,
        "soundDelay": 0.0,
        "songViewGrid": false,
        "songViewSpectrogram": false,
        "songViewChannels": false,
        "songViewSpectrogramStyle": "2d",
        "songViewTrack": "mix",
        "songViewHearTrack": false,
        "songViewSounds": "kick,snare,hihat,bass,vocals",
        "uiAnimations": "system",
        "uiGlass": !device.phone,
        "pauseMarkers": true,
        "missMarkers": true,
        "badCutMarkers": true,
        "bombMarkers": true,
        "wallMarkers": true,
        "failMarkers": true,
        "maxStreakMarkers": true,
        "hitSoundChoice": "click",
        "badCutSound": "none",
        "hitsoundName": "",
        "hitSound": "",
        "trailType": "bright",
        "trailLength": 20.0,
        GAME_TRAIL_LENGTH: 24.0,
        TRAIL_WIDTH: 100.0,
        "tipTrail": false,
        "goodTdColor": "#00FF00",
        "badTdColor": "#FF0000",
        "pauseOnUnfocus": false,
        "autoplayOnLoad": false,
        "loopReplays": false,
        "pitchCompensation": true,
        "pitchCompensationTreshold": 0.1,
        "downloadFilesFirst": false,
        "customLevelsFolderName": "",
        "customLevelsFolderPath": "",
        "autoplayRandomScore": true,
        "randomScoreSource": "all",
        "playlistAutoplay": true,
        "playlistCollapsed": false,
        "playlistPick": "nomods",
        "playlistDifficulties": "top",
        "showSaberAxes": false,
        "saberOffset": 0.0,
        "movementSmoothing": 0.0,
        "autoSkipIntro": false,
        "autoSkipOutro": false,
        "skipSeconds": 5.0,
        "skipSecondsShift": 0.5,
        "wheelSeek": true,
        "mapBookmarks": true,
        "mapHotReload": true,
        "showHeartrate": true,
        "showTreecks": true,
        "showEyeTracking": true,
        "eyeTrackingSmoothing": 40.0,
        "autoSpeedControls": false,
        "speedSlow": 0.2,
        "offsetSlowBeginning": -0.4,
        "offsetSlowEnding": 0.0,
        "slowOnMiss": true,
        "slowOnBadCut": true,
        "slowOnBomb": true,
        CUSTOM_TRAIL_FLIP: false,
        CUSTOM_TRAIL_CLAMP: false,
    });
    defaults
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::{obj_get, Json};

    #[test]
    fn phone_defaults() {
        let phone = defaults(Device {
            wide: false,
            phone: true,
        });
        assert_eq!(obj_get(&phone, "uiGlass"), Some(&Json::Bool(false)));
        assert_eq!(obj_get(&phone, "mirrorQuality"), Some(&Json::str("medium")));
        assert_eq!(
            obj_get(&phone, "screenDisplacementEffects"),
            Some(&Json::Bool(false))
        );
        let desktop = defaults(Device::DESKTOP);
        assert_eq!(obj_get(&desktop, "uiGlass"), Some(&Json::Bool(true)));
        assert_eq!(obj_get(&desktop, "mirrorQuality"), Some(&Json::str("high")));
        assert_eq!(
            obj_get(&desktop, "screenDisplacementEffects"),
            Some(&Json::Bool(true))
        );
    }

    /// Every control the panel shows must have its default here: with the duplicated values removed from
    /// shared/settings-panel.json, this.rs is the only place they are written.
    #[test]
    fn panel_rows_have_defaults() {
        // shared/settings-panel.json sits four directories above this file: crates/bsr-shell-core/src/settings.
        let panel = crate::json::parse(include_str!("../../../../shared/settings-panel.json"))
            .expect("shared/settings-panel.json");
        let defaults = super::super::panel::panel_defaults(Device::DESKTOP);

        // Groups whose controls are no settings, as site/src/islands/panel/model.ts's NOT_SETTINGS.
        const NOT_SETTINGS: [&str; 2] = ["profileColors", "hsvEditor"];
        fn collect(items: &[Json], keys: &mut Vec<String>) {
            for item in items {
                let Some(object) = item.as_object() else { continue };
                if let Some((_, group)) = object.iter().find(|(key, _)| key == "group") {
                    if let Json::Obj(fields) = group {
                        let id = fields
                            .iter()
                            .find(|(key, _)| key == "id")
                            .and_then(|(_, value)| value.as_str());
                        if id.is_some_and(|id| NOT_SETTINGS.contains(&id)) {
                            continue;
                        }
                    }
                    if let Some(Json::Arr(children)) =
                        object.iter().find(|(key, _)| key == "items").map(|(_, value)| value)
                    {
                        collect(children, keys);
                    }
                    continue;
                }
                for kind in ["switch", "range", "select", "color", "highlight"] {
                    let Some(key) = object.iter().find(|(k, _)| k == kind).and_then(|(_, v)| v.as_str()) else { continue };
                    keys.push(key.to_owned());
                    if kind == "highlight" {
                        keys.push(format!("{key}Color"));
                        keys.push(format!("{key}Gradient"));
                    }
                }
            }
        }

        let mut keys = Vec::new();
        for tab in panel.get("tabs").and_then(Json::as_array).unwrap_or_default() {
            collect(tab.get("items").and_then(Json::as_array).unwrap_or_default(), &mut keys);
        }
        assert!(!keys.is_empty());
        // Forward-only: every row key has a default. The reverse would need an exclusion list that rots.
        for key in keys {
            assert!(
                obj_get(&defaults, &key).is_some(),
                "shared/settings-panel.json's {key} has no default"
            );
        }
    }
}
