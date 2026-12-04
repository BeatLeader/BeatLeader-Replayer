//! web/settings.js: the same keys and defaults in the same order (a stored or exported file is the page's text),
//! migrations and the layers: `user` (the stored file), over it an applied map settings request, over both the page's
//! own values (never saved). Every module reads the effective values; a write lands in its key's layer (`absorb`).
//! Values are JavaScript's: a range input stores its string, a checkbox a boolean.

use crate::json::{self, obj_get, obj_remove, obj_set, Json};

pub type Obj = Vec<(String, Json)>;

/// The JS player's own colors (a value at its default is no override).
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

/// The Notes tab's highlight styles: per effect and category a mode, a color and a gradient.
pub const RAINBOW: &str = "#ff0000,#ffff00,#00ff00,#00ffff,#0000ff,#ff00ff";
pub const HIGHLIGHT_EFFECTS: [&str; 3] = ["Outline", "Decal", "Tint"];
pub const HIGHLIGHT_CATEGORIES: [&str; 3] = ["Miss", "BadCut", "115"];

/// settings.js HIGHLIGHT_DEFAULTS, in its order.
pub fn highlight_defaults() -> Obj {
    let mut out = Obj::new();
    for e in HIGHLIGHT_EFFECTS {
        for c in HIGHLIGHT_CATEGORIES {
            let mode = match (e, c) {
                ("Outline", "115") => "gradient",
                ("Outline", _) => "color",
                _ => "off",
            };
            let color = match (e, c) {
                ("Decal", "Miss") => "#808080",
                (_, "BadCut") => "#ffff00",
                _ => "#ffffff",
            };
            out.push((format!("hl{e}{c}"), Json::str(mode)));
            out.push((format!("hl{e}{c}Color"), Json::str(color)));
            out.push((format!("hl{e}{c}Gradient"), Json::str(RAINBOW)));
        }
    }
    out
}

/// TheFirstEnvironmentInfo's DefaultColorScheme (gamma), where the override editor starts.
pub const DEFAULT_SCHEME: [(&str, &str); 7] = [
    ("saberAColor", "#c81414"),
    ("saberBColor", "#288ed2"),
    ("wallColor", "#ff3030"),
    ("redEventColor", "#d91616"),
    ("blueEventColor", "#30acff"),
    ("environment0BoostColor", "#d91616"),
    ("environment1BoostColor", "#30acff"),
];

fn b(v: bool) -> Json {
    Json::Bool(v)
}

fn n(v: f64) -> Json {
    Json::Num(v)
}

fn s(v: &str) -> Json {
    Json::str(v)
}

fn entries(list: Vec<(&str, Json)>) -> Obj {
    list.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

/// settings.js GAME_SETTINGS: the game's view where the defaults differ from it, the page layer for comparisons and
/// benchmarks (?bench, ?t=, ?gameSettings=1).
pub fn game_settings() -> Obj {
    entries(vec![
        ("headsetOpacity", n(0.0)),
        ("reducedDebris", b(false)),
        ("showTreecks", b(false)),
        ("showEyeTracking", b(false)),
        ("noteJumpType", s("replay")),
        ("hideNoteSpawnEffect", b(false)),
        ("arcVisibility", s("standard")),
        ("saberTrailIntensity", n(0.5)),
        ("environmentEffects", s("all")),
        ("mirrorQuality", s("high")),
        ("smokeGraphics", b(true)),
        ("screenDisplacementEffects", b(true)),
        ("maxShockwaveParticles", s("1")),
        ("mainEffect", b(true)),
        ("antiAliasing", s("4")),
        ("envParts", Json::Obj(vec![])),
        ("gameTrailLength", n(24.0)),
        ("trailWidth", n(100.0)),
        ("tipTrail", b(false)),
        ("orthographicBackEnabled", b(false)),
        ("orthographicRightEnabled", b(false)),
        ("orthographicTopEnabled", b(false)),
        ("environment", s("map")),
        ("cinemaVideos", b(false)),
        ("cinemaQuality", s("720")),
        ("cinemaOverrideEnvironment", b(true)),
        ("cinemaEnvironmentOverrides", b(true)),
        ("cinemaCurvedScreen", b(true)),
        ("cinemaTransparency", b(true)),
        ("cinemaCornerRoundness", n(0.0)),
        ("cinemaOffsets", Json::Obj(vec![])),
        ("chromaEventsDisabled", b(false)),
        ("chromaEnvironmentDisabled", b(false)),
        ("chromaNoteColorsDisabled", b(false)),
        // The game's Zen Mode keeps no walls.
        ("zenWalls", s("none")),
        ("colorOverride", b(false)),
        ("applyPlayerSettings", b(false)),
        ("hitScores", b(false)),
        ("interpolateFrames", b(true)),
        ("noteScale", n(100.0)),
        ("highlightErrors", b(false)),
        ("highlight115s", b(false)),
    ])
}

/// settings.js defaults(), in its order. `wide`: wider than 600 CSS px (the Back side view starts on).
pub fn defaults(wide: bool) -> Obj {
    let mut d = entries(vec![
        ("noteJumpType", s("replay")),
        ("noteJumpStartBeatOffset", s("0")),
        ("noteJumpFixedDuration", n(0.5)),
        ("hideNoteSpawnEffect", b(false)),
        ("arcVisibility", s("standard")),
        ("saberTrailIntensity", n(0.5)),
        ("environmentEffects", s("all")),
        ("mirrorQuality", s("high")),
        ("smokeGraphics", b(true)),
        ("screenDisplacementEffects", b(true)),
        ("maxShockwaveParticles", s("1")),
        ("mainEffect", b(true)),
        ("antiAliasing", s("4")),
        ("firefoxCanvas", s("auto")),
        ("environment", s("map")),
        ("cinemaVideos", b(true)),
        ("cinemaQuality", s("720")),
        ("cinemaOverrideEnvironment", b(true)),
        ("cinemaEnvironmentOverrides", b(true)),
        ("cinemaCurvedScreen", b(true)),
        ("cinemaTransparency", b(true)),
        ("cinemaCornerRoundness", n(0.0)),
        ("cinemaOffsets", Json::Obj(vec![])),
        ("chromaEventsDisabled", b(false)),
        ("chromaEnvironmentDisabled", b(false)),
        ("chromaNoteColorsDisabled", b(false)),
        // The walls the map preview's Zen Mode keeps: 'none' (the game's), 'decor', 'all'.
        ("zenWalls", s("none")),
        ("colorOverride", b(false)),
        ("colorOverrideType", s("all")),
        ("colorPreset", s("thefirst")),
        ("settingsTab", s("player")),
        ("applyPlayerSettings", b(true)),
        ("hitScores", b(true)),
        ("hitScoreConfig", s("master")),
        ("hitScoreConfigs", Json::Arr(vec![])),
        ("hitScoreItalics", b(true)),
        ("headsetOpacity", n(100.0)),
        ("reducedDebris", b(true)),
        ("showHitboxes", b(false)),
        ("interpolateFrames", b(true)),
        ("mapSettingsOverrides", s("apply")),
        ("pixelRatio", n(1.0)),
        ("saberWidth", n(100.0)),
        ("showHud", b(true)),
        ("showFps", b(false)),
        ("showNoteModifierVisuals", b(true)),
        ("savedCameraDefault", b(false)),
        ("highlightErrors", b(false)),
        ("highlight115s", b(false)),
        ("noteScale", n(100.0)),
    ]);
    d.extend(highlight_defaults());
    d.extend(entries(vec![
        ("hlOutlineWidth", n(3.0)),
        ("hlOutlineGlow", b(false)),
        ("hlGradientSpeed", n(0.5)),
        ("realHitsounds", b(false)),
        ("disableJumps", b(false)),
        // The bar's time in beats: 'mapView' (the map view only) / 'always' / 'off'.
        ("beatTime", s("mapView")),
        ("barCenterTime", b(false)),
    ]));
    for (k, v) in DEFAULT_COLORS.iter().chain(DEFAULT_SCHEME.iter()) {
        obj_set(&mut d, k, s(v));
    }
    d.extend(entries(vec![
        ("cameraZPosition", n(1.0)),
        ("fov", n(60.0)),
        ("forceForwardLookDirection", b(false)),
        ("cameraXRotation", n(0.0)),
        ("cameraPositionSmoothing", n(10.0)),
        ("cameraRotationSmoothing", n(4.0)),
        ("cameraUprightTilt", n(0.0)),
        ("orthographicBackEnabled", b(wide)),
        ("orthographicBackFrustum", n(1.4)),
        ("orthographicBackFar", n(25.0)),
        ("orthographicRightEnabled", b(false)),
        ("orthographicRightFrustum", n(2.0)),
        ("orthographicRightFar", n(10.0)),
        ("orthographicTopEnabled", b(false)),
        ("orthographicTopFrustum", n(2.4)),
        ("orthographicTopFar", n(10.0)),
        ("orthographicBackPanX", n(0.0)),
        ("orthographicBackPanY", n(0.0)),
        ("orthographicRightPanX", n(0.0)),
        ("orthographicRightPanY", n(0.0)),
        ("orthographicTopPanX", n(0.0)),
        ("orthographicTopPanY", n(0.0)),
        ("fpvCameraIsOn", b(false)),
        ("saveFpvToggle", b(true)),
        // The hidden environment parts: {"<pack>": [part keys]}.
        ("envParts", Json::Obj(vec![])),
        // The master volume, then the music's / hit sounds' parts of it.
        ("volume", n(0.3)),
        ("musicMix", n(1.0)),
        ("hitSoundMix", n(0.5)),
        ("volumeMixed", b(false)),
        ("soundDelay", n(0.0)),
        ("uiAnimations", s("system")),
        ("pauseMarkers", b(true)),
        ("missMarkers", b(true)),
        ("badCutMarkers", b(true)),
        ("bombMarkers", b(true)),
        ("wallMarkers", b(true)),
        ("failMarkers", b(true)),
        ("maxStreakMarkers", b(true)),
        ("hitSoundChoice", s("click")),
        ("badCutSound", s("none")),
        ("hitsoundName", s("")),
        ("hitSound", s("")),
        ("trailType", s("bright")),
        ("trailLength", n(20.0)),
        ("gameTrailLength", n(24.0)),
        ("trailWidth", n(100.0)),
        ("tipTrail", b(false)),
        ("goodTdColor", s("#00FF00")),
        ("badTdColor", s("#FF0000")),
        ("pauseOnUnfocus", b(false)),
        ("autoplayOnLoad", b(false)),
        ("loopReplays", b(false)),
        ("pitchCompensation", b(true)),
        ("pitchCompensationTreshold", n(0.1)),
        ("downloadFilesFirst", b(false)),
        ("customLevelsFolderName", s("")),
        ("customLevelsFolderPath", s("")),
        ("autoplayRandomScore", b(true)),
        ("randomScoreSource", s("all")),
        ("playlistAutoplay", b(true)),
        ("playlistCollapsed", b(false)),
        ("playlistPick", s("nomods")),
        // 'top' | 'playlist' | 'all'
        ("playlistDifficulties", s("top")),
        ("showSaberAxes", b(false)),
        ("saberOffset", n(0.0)),
        ("movementSmoothing", n(0.0)),
        ("autoSkipIntro", b(false)),
        ("autoSkipOutro", b(false)),
        ("skipSeconds", n(5.0)),
        ("skipSecondsShift", n(0.5)),
        ("wheelSeek", b(true)),
        ("mapBookmarks", b(true)),
        ("mapHotReload", b(true)),
        ("showHeartrate", b(true)),
        ("showTreecks", b(true)),
        ("showEyeTracking", b(true)),
        ("eyeTrackingSmoothing", n(40.0)),
        ("autoSpeedControls", b(false)),
        ("speedSlow", n(0.2)),
        ("offsetSlowBeginning", n(-0.4)),
        ("offsetSlowEnding", n(0.0)),
        ("slowOnMiss", b(true)),
        ("slowOnBadCut", b(true)),
        ("slowOnBomb", b(true)),
    ]));
    d
}

/// The panel's reset values: [`defaults`] and the object switches (page values with rows, never stored).
pub fn panel_defaults(wide: bool) -> Obj {
    let mut d = defaults(wide);
    d.extend(crate::query::OBJECT_KINDS.iter().map(|(_, key, _)| ((*key).to_owned(), Json::Bool(true))));
    d
}

/// A range's label suffix.
pub const UNITS: [(&str, &str); 25] = [
    ("headsetOpacity", "%"),
    ("cinemaCornerRoundness", "%"),
    ("saberWidth", "%"),
    ("noteScale", "%"),
    ("hlOutlineWidth", ""),
    ("hlGradientSpeed", " /s"),
    ("cameraZPosition", "m"),
    ("fov", "°"),
    ("cameraXRotation", "°"),
    ("cameraUprightTilt", "°"),
    ("gameTrailLength", " f"),
    ("trailWidth", "%"),
    ("orthographicBackPanX", " m"),
    ("orthographicBackPanY", " m"),
    ("orthographicRightPanX", " m"),
    ("orthographicRightPanY", " m"),
    ("orthographicTopPanX", " m"),
    ("orthographicTopPanY", " m"),
    ("movementSmoothing", " ms"),
    ("eyeTrackingSmoothing", " ms"),
    ("noteJumpFixedDuration", " s"),
    ("saberOffset", " m"),
    ("trailLength", " f"),
    ("skipSeconds", " s"),
    ("skipSecondsShift", " s"),
];

pub fn unit(key: &str) -> &'static str {
    UNITS.iter().find(|(k, _)| *k == key).map_or("", |(_, u)| u)
}

/// Dropped from stored and imported settings ("Color scores" migrated first); replaced keys carry no values over.
pub const REMOVED: [&str; 14] = [
    "colorScores",
    "environmentEffectsExpertPlus",
    "firefoxSafeCanvas",
    "firefoxFastCanvas",
    "playlistAllDifficulties",
    "showLasers",
    "showTwister",
    "showAudioColumns",
    "showPlatform",
    "showFloor",
    "showLight",
    "showDust",
    "timeInBeats",
    "hitSoundVolume",
];

/// Settings without a feature behind them yet, and what each needs (rows disabled, the reason in the tooltip).
pub const UNSUPPORTED: [(&str, &str); 1] = [("showHeartrate", "replay custom data: HeartBeatQuest heart rate")];

/// Keys every settings file has (the JS player's too).
pub const REQUIRED: [&str; 2] = ["headsetOpacity", "reducedDebris"];

pub const IMPORT_CORRUPTED: &str = "Error: settings file appears to be corrupted.";
pub const IMPORT_DONE: &str = "Settings imported successfully!";

/// REMOVED dropped, "Color scores" off -> the game's hit score look, a JS player file's custom sound -> 'custom',
/// antiAliasing 2x / 8x -> '4', mirrorQuality 'low' -> 'medium'. `raw`: the stored or imported object.
pub fn migrate(settings: &mut Obj, raw: &Obj) {
    if obj_get(raw, "hitSoundChoice").is_none() && obj_get(raw, "hitSound").is_some_and(Json::truthy) {
        obj_set(settings, "hitSoundChoice", s("custom"));
    }
    if obj_get(settings, "colorScores") == Some(&Json::Bool(false)) && obj_get(settings, "hitScoreConfig") == Some(&s("master")) {
        obj_set(settings, "hitScoreConfig", s("game"));
    }
    for key in REMOVED {
        obj_remove(settings, key);
    }
    if obj_get(settings, "antiAliasing").is_some_and(|v| v.to_js_string() != "0") {
        obj_set(settings, "antiAliasing", s("4"));
    }
    if obj_get(settings, "mirrorQuality") == Some(&s("low")) {
        obj_set(settings, "mirrorQuality", s("medium"));
    }
}

/// A map's settings request (Heck's SettingsSetter).
#[derive(Clone, Debug, PartialEq)]
pub struct MapLayer {
    pub values: Obj,
    /// The text naming each value's source.
    pub sources: Obj,
    pub applied: bool,
}

/// Whose value a key shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    Page,
    Map,
}

#[derive(Clone, Debug)]
pub struct Settings {
    /// The stored config.
    pub user: Obj,
    /// Over every other layer, never saved.
    pub page: Obj,
    pub map: Option<MapLayer>,
    effective: Obj,
    dirty: bool,
}

impl Settings {
    /// The defaults, `stored` (the settings file's text; unreadable text is ignored, as the page's try / catch does)
    /// over them, migrated, the page's values over all.
    pub fn new(stored: Option<&str>, page: Obj, wide: bool) -> Settings {
        let mut user = defaults(wide);
        if let Some(Ok(stored)) = stored.map(json::parse) {
            if stored.truthy() {
                // Object.keys: an object's keys, an array's or a string's indices.
                let raw = match &stored {
                    Json::Obj(o) => o.clone(),
                    Json::Arr(a) => a.iter().enumerate().map(|(i, v)| (i.to_string(), v.clone())).collect(),
                    Json::Str(s) => s.encode_utf16().enumerate().map(|(i, u)| (i.to_string(), Json::Str(String::from_utf16_lossy(&[u])))).collect(),
                    _ => Obj::new(),
                };
                for (k, v) in &raw {
                    obj_set(&mut user, k, v.clone());
                }
                // The legacy boolean randomScoreFromFriends.
                if !obj_get(&user, "randomScoreSource").is_some_and(Json::truthy) {
                    if let Some(v) = obj_get(&raw, "randomScoreFromFriends") {
                        obj_set(&mut user, "randomScoreSource", s(if v.truthy() { "friends" } else { "all" }));
                    }
                }
                migrate(&mut user, &raw);
            }
        }
        let mut settings = Settings { user, page, map: None, effective: Obj::new(), dirty: false };
        settings.compose();
        settings
    }

    /// None: undefined.
    pub fn get(&self, key: &str) -> Option<&Json> {
        obj_get(&self.effective, key)
    }

    pub fn effective(&self) -> &Obj {
        &self.effective
    }

    pub fn user_value(&self, key: &str) -> Option<&Json> {
        obj_get(&self.user, key)
    }

    /// parseFloat of the value (ranges store strings); NaN when undefined.
    pub fn num(&self, key: &str) -> f64 {
        self.get(key).map_or(f64::NAN, |v| json::js_parse_float(&v.to_js_string()))
    }

    pub fn truthy(&self, key: &str) -> bool {
        self.get(key).is_some_and(Json::truthy)
    }

    /// `settings.get(key) === value` for a string.
    pub fn is(&self, key: &str, value: &str) -> bool {
        self.get(key).and_then(Json::as_str) == Some(value)
    }

    /// Writes the effective value, then syncs; the caller applies the key.
    pub fn set(&mut self, key: &str, value: Json) {
        obj_set(&mut self.effective, key, value);
        self.sync();
    }

    /// Without a sync: the page's modules write several keys, then sync once.
    pub fn write(&mut self, key: &str, value: Json) {
        obj_set(&mut self.effective, key, value);
    }

    /// Every effective value into its layer; marks the config for saving.
    pub fn sync(&mut self) {
        self.absorb();
        self.dirty = true;
    }

    /// Whether the user's values changed since the last call.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::replace(&mut self.dirty, false)
    }

    /// The stored config's text.
    pub fn stored_text(&self) -> String {
        Json::Obj(self.user.clone()).stringify()
    }

    /// The export file's text (web-replays-settings.json).
    pub fn export_text(&self) -> String {
        Json::Obj(self.user.clone()).stringify_pretty()
    }

    /// A file of the user's own values with the REQUIRED keys replaces them (over the defaults, migrated). The caller
    /// then applies every key.
    pub fn import_text(&mut self, text: &str, wide: bool) -> Result<&'static str, String> {
        let parsed = json::parse(text)?;
        let raw = match &parsed {
            Json::Obj(o) => o.clone(),
            Json::Null => return Err("TypeError: Cannot read properties of null (reading 'hasOwnProperty')".into()),
            _ => Obj::new(),
        };
        if REQUIRED.iter().any(|k| obj_get(&raw, k).is_none()) {
            return Err(IMPORT_CORRUPTED.into());
        }
        let mut user = defaults(wide);
        for (k, v) in &raw {
            obj_set(&mut user, k, v.clone());
        }
        migrate(&mut user, &raw);
        self.user = user;
        self.compose();
        self.sync();
        Ok(IMPORT_DONE)
    }

    /// The user's values, the applied map request's over them, the page's over both.
    pub fn compose(&mut self) {
        let (user, page) = (&self.user, &self.page);
        self.effective.retain(|(k, _)| obj_get(user, k).is_some() || obj_get(page, k).is_some());
        for (k, v) in &self.user {
            obj_set(&mut self.effective, k, v.clone());
        }
        if let Some(map) = self.map.as_ref().filter(|m| m.applied) {
            for (k, v) in &map.values {
                obj_set(&mut self.effective, k, v.clone());
            }
        }
        for (k, v) in &self.page {
            obj_set(&mut self.effective, k, v.clone());
        }
    }

    /// Writes land in their key's layer: a page key keeps the written value for the page's life; a key an applied map
    /// request holds keeps the map's value and the write becomes the user's own; any other key is the user's.
    pub fn absorb(&mut self) {
        let held: Obj = self.map.as_ref().filter(|m| m.applied).map(|m| m.values.clone()).unwrap_or_default();
        for i in 0..self.effective.len() {
            let (k, v) = self.effective[i].clone();
            if obj_get(&self.page, &k).is_some() {
                obj_set(&mut self.page, &k, v);
            } else if let Some(h) = obj_get(&held, &k) {
                if &v != h {
                    obj_set(&mut self.user, &k, v);
                    self.effective[i].1 = h.clone();
                }
            } else {
                obj_set(&mut self.user, &k, v);
            }
        }
    }

    /// Recomposes after a layer changed; returns the changed keys.
    pub fn relayer(&mut self) -> Vec<String> {
        let before = self.effective.clone();
        self.compose();
        self.effective.iter().filter(|(k, v)| obj_get(&before, k) != Some(v)).map(|(k, _)| k.clone()).collect()
    }

    /// `request`: (values, sources); none without values. Returns the changed keys.
    pub fn set_map(&mut self, request: Option<(Obj, Obj)>, applied: bool) -> Vec<String> {
        self.map = request.filter(|(values, _)| !values.is_empty()).map(|(values, sources)| MapLayer { values, sources, applied });
        self.relayer()
    }

    /// Returns the changed keys.
    pub fn apply_map(&mut self, on: bool) -> Vec<String> {
        match self.map.as_mut() {
            Some(m) if m.applied != on => {
                m.applied = on;
                self.relayer()
            }
            _ => Vec::new(),
        }
    }

    /// None: the user's.
    pub fn holder(&self, key: &str) -> Option<Holder> {
        if obj_get(&self.page, key).is_some() {
            return Some(Holder::Page);
        }
        if self.map.as_ref().is_some_and(|m| m.applied && obj_get(&m.values, key).is_some()) {
            return Some(Holder::Map);
        }
        None
    }

    /// A range's label: the value and its unit.
    pub fn label(&self, key: &str) -> String {
        let v = self.get(key).map_or_else(|| "undefined".to_owned(), Json::to_js_string);
        format!("{v}{}", unit(key))
    }
}
