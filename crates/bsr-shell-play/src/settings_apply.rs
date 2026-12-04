//! The page's settings listeners (camera.js, gameplay.js, colors.js, viewer.js, notes.js, volume.js and the shell's
//! own in main.js / hitsounds.js / ui.js): each setting change yields the [`Call`]s the page makes, with the same
//! arguments, in the page's listener order. A jump setting change applies after the others (the page's 120 ms timer).

use bsr_shell_core::json::{js_parse_int, Json};
use bsr_shell_core::json::js_round;
use bsr_shell_core::settings::{Settings, DEFAULT_COLORS, DEFAULT_SCHEME, HIGHLIGHT_CATEGORIES, HIGHLIGHT_EFFECTS, RAINBOW};

#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    // Player methods.
    SetFpv { z_offset: f64, x_rotation: f64, position_smoothing: f64, rotation_smoothing: f64, force_upright: bool, fov: f64, upright_tilt: f64 },
    SetCameraMode(f64),
    SetFreeCamera { x: f64, y: f64, z: f64, yaw: f64, pitch: f64, fov: f64 },
    SnapCamera,
    SetView { no_jumps: bool, modifier_visuals: bool, smoothing_ms: f64, saber_offset: f64, tricks: bool, highlight_errors: bool, highlight_perfect: bool },
    SetStartJump { kind: f64, value: f64 },
    SetJump { kind: f64, value: f64 },
    SetColors(String),
    SetSwitches { debris: bool, saber_width: f64, game_trail: bool },
    SetGameTrail { length: f64, cover: f64 },
    SetTrailStyle { kind: f64, length: f64, good: [f64; 3], bad: [f64; 3], cover: f64, tip: bool },
    /// Fetch the headset model once, then Player.set_headset_model.
    LoadHeadsetModel,
    SetDebugViews { hitboxes: bool, axes: bool, headset: f64, gaze: bool, gaze_smoothing_ms: f64 },
    SetGameOptions { hide_spawn_effect: bool, arc_intensity: f64, trail_intensity: f64, smoke: bool, screen_displacement: bool, shockwaves: bool, mirror: f64, bloom: bool },
    SetAntiAliasing(f64),
    SetEffectsFilter(f64),
    /// envParts as JSON.
    SetEnvParts(String),
    SetSideView { index: f64, enabled: bool, frustum: f64, far: f64, pan_x: f64, pan_y: f64 },
    SetSideViewFullscreen(f64),
    SetChroma { events_disabled: bool, environment_disabled: bool, note_colors_disabled: bool },
    SetNoteStyle { scale: f64, outline_width: f64, gradient_speed: f64, outline_glow: bool, paints: Vec<f32> },
    /// The hidden object kinds' bits (query.rs OBJECT_KINDS).
    SetHiddenObjects(f64),
    // Shell actions.
    /// songclock.rs sanitizes the threshold.
    PitchCompensation { enabled: bool, threshold: f64 },
    /// The replay playing moves to the chosen environment pack.
    Environment,
    /// The map's settings request applied or not.
    ApplyMap(bool),
    /// The hit sounds' level ([`volume_levels`]); their gain = it x GAIN.
    HitSoundVolume(f64),
    /// Plan the hit sounds again (realHitsounds).
    HitSoundTimes,
    /// Load the hit sound again.
    HitSoundBuffer,
    /// [`volume_levels`]' song.
    SongVolume(f64),
    /// Start or stop a local map's watcher.
    MapHotReload,
    /// Resolve the hit scores' look again.
    HitScoreLook,
    /// Restart a Zen preview's session with the new walls.
    ZenWalls,
}

/// JSON.stringify writes non-finite numbers as null.
fn num(v: f64) -> Json {
    if v.is_finite() { Json::Num(v) } else { Json::Null }
}

fn nums(v: &[f64]) -> Json {
    Json::Arr(v.iter().map(|&x| num(x)).collect())
}

impl Call {
    /// A player method, not a shell action.
    pub fn is_player(&self) -> bool {
        !matches!(self, Call::PitchCompensation { .. } | Call::Environment | Call::ApplyMap(_) | Call::HitSoundVolume(_) | Call::HitSoundTimes | Call::HitSoundBuffer | Call::SongVolume(_) | Call::MapHotReload | Call::HitScoreLook | Call::ZenWalls)
    }

    /// As the fixtures record the page's calls: [method, [arguments]].
    pub fn to_json(&self) -> Json {
        use Json::{Bool, Str};
        let (name, args): (&str, Vec<Json>) = match self {
            Call::SetFpv { z_offset, x_rotation, position_smoothing, rotation_smoothing, force_upright, fov, upright_tilt } => ("set_fpv", vec![num(*z_offset), num(*x_rotation), num(*position_smoothing), num(*rotation_smoothing), Bool(*force_upright), num(*fov), num(*upright_tilt)]),
            Call::SetCameraMode(m) => ("set_camera_mode", vec![num(*m)]),
            Call::SetFreeCamera { x, y, z, yaw, pitch, fov } => ("set_free_camera", vec![num(*x), num(*y), num(*z), num(*yaw), num(*pitch), num(*fov)]),
            Call::SnapCamera => ("snap_camera", vec![]),
            Call::SetView { no_jumps, modifier_visuals, smoothing_ms, saber_offset, tricks, highlight_errors, highlight_perfect } => ("set_view", vec![Bool(*no_jumps), Bool(*modifier_visuals), num(*smoothing_ms), num(*saber_offset), Bool(*tricks), Bool(*highlight_errors), Bool(*highlight_perfect)]),
            Call::SetStartJump { kind, value } => ("set_start_jump", vec![num(*kind), num(*value)]),
            Call::SetJump { kind, value } => ("set_jump", vec![num(*kind), num(*value)]),
            Call::SetColors(json) => ("set_colors", vec![Str(json.clone())]),
            Call::SetSwitches { debris, saber_width, game_trail } => ("set_switches", vec![Bool(*debris), num(*saber_width), Bool(*game_trail)]),
            Call::SetGameTrail { length, cover } => ("set_game_trail", vec![num(*length), num(*cover)]),
            Call::SetTrailStyle { kind, length, good, bad, cover, tip } => ("set_trail_style", vec![num(*kind), num(*length), nums(good), nums(bad), num(*cover), Bool(*tip)]),
            Call::LoadHeadsetModel => ("fetch", vec![Json::str("assets/models/quest.obj")]),
            Call::SetDebugViews { hitboxes, axes, headset, gaze, gaze_smoothing_ms } => ("set_debug_views", vec![Bool(*hitboxes), Bool(*axes), num(*headset), Bool(*gaze), num(*gaze_smoothing_ms)]),
            Call::SetGameOptions { hide_spawn_effect, arc_intensity, trail_intensity, smoke, screen_displacement, shockwaves, mirror, bloom } => ("set_game_options", vec![Bool(*hide_spawn_effect), num(*arc_intensity), num(*trail_intensity), Bool(*smoke), Bool(*screen_displacement), Bool(*shockwaves), num(*mirror), Bool(*bloom)]),
            Call::SetAntiAliasing(l) => ("set_anti_aliasing", vec![num(*l)]),
            Call::SetEffectsFilter(p) => ("set_effects_filter", vec![num(*p)]),
            Call::SetEnvParts(json) => ("set_env_parts", vec![Str(json.clone())]),
            Call::SetSideView { index, enabled, frustum, far, pan_x, pan_y } => ("set_side_view", vec![num(*index), Bool(*enabled), num(*frustum), num(*far), num(*pan_x), num(*pan_y)]),
            Call::SetSideViewFullscreen(i) => ("set_side_view_fullscreen", vec![num(*i)]),
            Call::SetChroma { events_disabled, environment_disabled, note_colors_disabled } => ("set_chroma", vec![Bool(*events_disabled), Bool(*environment_disabled), Bool(*note_colors_disabled)]),
            Call::SetNoteStyle { scale, outline_width, gradient_speed, outline_glow, paints } => ("set_note_style", vec![num(*scale), num(*outline_width), num(*gradient_speed), Bool(*outline_glow), Json::Arr(paints.iter().map(|&p| num(p as f64)).collect())]),
            Call::SetHiddenObjects(m) => ("set_hidden_objects", vec![num(*m)]),
            Call::PitchCompensation { enabled, threshold } => ("pitch", vec![Bool(*enabled), num(*threshold)]),
            Call::Environment => ("environment", vec![]),
            Call::ApplyMap(on) => ("apply_map", vec![Bool(*on)]),
            Call::HitSoundVolume(v) => ("hit_sound_volume", vec![num(*v)]),
            Call::HitSoundTimes => ("hit_sound_times", vec![]),
            Call::HitSoundBuffer => ("hit_sound_buffer", vec![]),
            Call::SongVolume(v) => ("song_volume", vec![num(*v)]),
            Call::MapHotReload => ("map_hot_reload", vec![]),
            Call::HitScoreLook => ("hit_score_look", vec![]),
            Call::ZenWalls => ("zen_walls", vec![]),
        };
        Json::Arr(vec![Json::str(name), Json::Arr(args)])
    }
}

/// 0..1; not a number counts as 0.
pub fn clamp01(v: f64) -> f64 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }
}

/// The master `volume` and the music's / hit sounds' parts of it (`musicMix`, `hitSoundMix`), each clamped; the song
/// plays at master x music, the hit sounds at master x hits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VolumeLevels {
    pub master: f64,
    pub music: f64,
    pub hits: f64,
    pub song: f64,
    pub hit: f64,
}

pub fn volume_levels(s: &Settings) -> VolumeLevels {
    let (master, music, hits) = (clamp01(s.num("volume")), clamp01(s.num("musicMix")), clamp01(s.num("hitSoundMix")));
    VolumeLevels { master, music, hits, song: master * music, hit: master * hits }
}

/// ↑ / ↓ and the wheel step 0.05, `fine` (Shift) 0.025, kept on the 0.001 grid.
pub fn step_volume(v: f64, up: bool, fine: bool) -> f64 {
    (clamp01(clamp01(v) + if up { 1.0 } else { -1.0 } * if fine { 0.025 } else { 0.05 }) * 1000.0).round() / 1000.0
}

/// `v || d` on a number.
fn or_falsy(v: f64, d: f64) -> f64 {
    if v.is_nan() || v == 0.0 { d } else { v }
}

fn or0(v: f64) -> f64 {
    or_falsy(v, 0.0)
}

/// NaN -> `d`.
fn or(v: f64, d: f64) -> f64 {
    if v.is_nan() { d } else { v }
}

/// `settings.get(key) !== false`.
fn not_false(s: &Settings, key: &str) -> bool {
    s.get(key) != Some(&Json::Bool(false))
}

/// Object.prototype's properties: a JS lookup object resolves these names too (NaN as a number).
const PROTOTYPE: [&str; 12] = ["constructor", "hasOwnProperty", "isPrototypeOf", "propertyIsEnumerable", "toLocaleString", "toString", "valueOf", "__proto__", "__defineGetter__", "__defineSetter__", "__lookupGetter__", "__lookupSetter__"];

/// JS `TABLE[value]`.
fn lookup_value(v: Option<&Json>, table: &[(&str, f64)]) -> Option<f64> {
    let v = v?.to_js_string();
    table.iter().find(|(k, _)| *k == v).map(|(_, x)| *x).or_else(|| PROTOTYPE.contains(&v.as_str()).then_some(f64::NAN))
}

fn lookup(s: &Settings, key: &str, table: &[(&str, f64)]) -> Option<f64> {
    lookup_value(s.get(key), table)
}

pub fn fpv_call(s: &Settings) -> Call {
    Call::SetFpv {
        z_offset: s.num("cameraZPosition"),
        x_rotation: s.num("cameraXRotation"),
        position_smoothing: s.num("cameraPositionSmoothing"),
        rotation_smoothing: s.num("cameraRotationSmoothing"),
        force_upright: s.truthy("forceForwardLookDirection"),
        fov: s.num("fov"),
        upright_tilt: or0(s.num("cameraUprightTilt")),
    }
}

/// /^(camera|fov$|force)/
pub fn is_fpv_key(key: &str) -> bool {
    key.starts_with("camera") || key == "fov" || key.starts_with("force")
}

const VIEW_KEYS: [&str; 7] = ["disableJumps", "showNoteModifierVisuals", "movementSmoothing", "saberOffset", "showTreecks", "highlightErrors", "highlight115s"];
const JUMP_KEYS: [&str; 3] = ["noteJumpType", "noteJumpStartBeatOffset", "noteJumpFixedDuration"];
/// Player.set_jump kinds.
pub const JUMP_REPLAY: f64 = 0.0;
pub const JUMP_DYNAMIC: f64 = 1.0;
pub const JUMP_STATIC: f64 = 2.0;
pub const JUMP_DISTANCE: f64 = 3.0;

/// ?jd= between 5 and 50.
pub fn query_jd(value: Option<&str>) -> Option<f64> {
    let v = bsr_shell_core::json::js_parse_float(value?);
    (5.0..=50.0).contains(&v).then_some(v)
}

/// The profile scheme's keys in colors.js's order.
pub const PROFILE_KEYS: [&str; 9] = ["leftSaberColor", "rightSaberColor", "environmentColor0", "environmentColor1", "environmentColorW", "environmentColor0Boost", "environmentColor1Boost", "environmentColorWBoost", "obstaclesColor"];

/// '#rrggbb' or the server's '#rrggbbaa' as '#rrggbb' lower case; anything else: not set.
pub fn profile_color(v: &Json) -> Option<String> {
    let t = v.as_str()?.trim();
    let hex = t.strip_prefix('#')?;
    let ok = (hex.len() == 6 || hex.len() == 8) && hex.bytes().all(|c| c.is_ascii_hexdigit());
    ok.then(|| format!("#{}", hex[..6].to_ascii_lowercase()))
}

/// The server's role gate for profile colors.
pub fn has_profile_role(role: &str) -> bool {
    const ROLES: [&str; 8] = ["tipper", "supporter", "sponsor", "creator", "rankedteam", "qualityteam", "juniorrankedteam", "admin"];
    let roles: Vec<String> = role.split(',').map(|r| r.trim().to_lowercase()).collect();
    ROLES.iter().any(|r| roles.iter().any(|x| x == r))
}

/// DEFAULT_SCHEME's keys: what a colour preset sets.
pub const SCHEME_KEYS: [&str; 7] = ["saberAColor", "saberBColor", "wallColor", "redEventColor", "blueEventColor", "environment0BoostColor", "environment1BoostColor"];

/// The colour profile key `i` shows while not set: the JS player's sabers, the default scheme's for the rest.
pub fn profile_unset_shows(i: usize) -> &'static str {
    let scheme = |k: &str| DEFAULT_SCHEME.iter().find(|(d, _)| *d == k).map_or("#ffffff", |(_, v)| v);
    match PROFILE_KEYS.get(i).copied() {
        Some("leftSaberColor") => "#bf2121",
        Some("rightSaberColor") => "#335aff",
        Some("environmentColor0") => scheme("redEventColor"),
        Some("environmentColor1") => scheme("blueEventColor"),
        Some("environmentColor0Boost") => scheme("environment0BoostColor"),
        Some("environmentColor1Boost") => scheme("environment1BoostColor"),
        Some("obstaclesColor") => scheme("wallColor"),
        _ => "#ffffff",
    }
}

/// "Reset colors" shows while a colour differs from its default (case-insensitively) or a profile key is set.
pub fn colors_changed(s: &Settings, profile: &[Option<String>; 9]) -> bool {
    let differs = |(k, d): &(&str, &str)| !same(s.get(k), d);
    DEFAULT_COLORS.iter().any(differs) || DEFAULT_SCHEME.iter().any(differs) || profile.iter().any(Option::is_some)
}

/// What "Reset colors" writes, in order; the caller unsets the profile scheme and applies every key.
pub fn colors_reset_values() -> Vec<(&'static str, &'static str)> {
    DEFAULT_COLORS.iter().chain(DEFAULT_SCHEME.iter()).copied().chain([("colorPreset", "thefirst")]).collect()
}

/// The profile colors' note. `own`: the logged-in viewer's own replay.
pub fn profile_note(s: &Settings, game_view: bool, own: bool) -> String {
    let mut parts = Vec::new();
    if game_view {
        parts.push("The game's view: the player's colors are not applied.");
    } else if !s.truthy("applyPlayerSettings") {
        parts.push("Not applied: turn on Apply player's settings.");
    }
    parts.push(if own { "Your replay: a change is saved to your BeatLeader profile." } else { "Changes apply to this replay only." });
    parts.join(" ")
}

/// '#rrggbb' -> [h, s, l] in 0..1; a bad pair is NaN, as the page's parseInt.
pub fn hex_to_hsl(hex: &str) -> [f64; 3] {
    // parseInt(hex.slice(i, i + 2), 16)
    let pair = |i: usize| {
        let chars: Vec<char> = hex.chars().skip(i).take(2).collect();
        let text: String = chars.iter().collect();
        let t = text.trim_start();
        let (neg, t) = match t.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, t.strip_prefix('+').unwrap_or(t)),
        };
        let digits: String = t.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
        let v = if digits.is_empty() { f64::NAN } else { i64::from_str_radix(&digits, 16).map_or(f64::NAN, |v| v as f64) };
        (if neg { -v } else { v }) / 255.0
    };
    let (r, g, b) = (pair(1), pair(3), pair(5));
    // Math.max / Math.min: NaN if any is NaN.
    let (max, min) = if r.is_nan() || g.is_nan() || b.is_nan() { (f64::NAN, f64::NAN) } else { (r.max(g).max(b), r.min(g).min(b)) };
    let l = (max + min) / 2.0;
    if max == min {
        return [0.0, 0.0, l];
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, s, l]
}

pub fn hsl_to_hex(h: f64, s: f64, l: f64) -> String {
    let (r, g, b) = if s == 0.0 {
        (l, l, l)
    } else {
        let hue2rgb = |p: f64, q: f64, mut t: f64| {
            if t < 0.0 {
                t += 1.0;
            }
            if t > 1.0 {
                t -= 1.0;
            }
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 1.0 / 2.0 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
        let p = 2.0 * l - q;
        (hue2rgb(p, q, h + 1.0 / 3.0), hue2rgb(p, q, h), hue2rgb(p, q, h - 1.0 / 3.0))
    };
    // Math.round(x * 255).toString(16).padStart(2, '0')
    let part = |x: f64| {
        let v = x * 255.0;
        if v.is_nan() {
            return "NaN".to_owned();
        }
        let n = js_round(v);
        if n < 0.0 {
            format!("-{:x}", (-n) as i64)
        } else {
            format!("{:02x}", n as i64)
        }
    };
    format!("#{}{}{}", part(r), part(g), part(b))
}

/// The "bright" variant kept beside an event / background colour.
pub fn brighten(hex: &str) -> String {
    let [h, s, l] = hex_to_hsl(hex);
    // Math.max(0, h - 0.2) / Math.min(1, s + 0.1): NaN stays NaN.
    let h = if (h - 0.2).is_nan() { f64::NAN } else { (h - 0.2).max(0.0) };
    let s = if (s + 0.1).is_nan() { f64::NAN } else { (s + 0.1).min(1.0) };
    hsl_to_hex(h, s, l)
}

const COLOR_KEYS_EXTRA: [&str; 8] = ["redBGColor", "blueBGColor", "bombColor", "backgroundColor", "colorOverride", "colorOverrideType", "colorPreset", "applyPlayerSettings"];

fn default_color(key: &str) -> &'static str {
    DEFAULT_COLORS.iter().chain(DEFAULT_SCHEME.iter()).find(|(k, _)| *k == key).map_or("", |(_, v)| v)
}

/// String(a || '').toLowerCase() === String(b || '').toLowerCase()
fn same(a: Option<&Json>, b: &str) -> bool {
    let a = a.filter(|v| v.truthy()).map_or_else(String::new, Json::to_js_string);
    a.to_lowercase() == b.to_lowercase()
}

const SWITCH_KEYS: [&str; 14] = ["reducedDebris", "saberWidth", "trailType", "trailLength", "gameTrailLength", "trailWidth", "tipTrail", "goodTdColor", "badTdColor", "showHitboxes", "showSaberAxes", "headsetOpacity", "showEyeTracking", "eyeTrackingSmoothing"];
const GAME_KEYS: [&str; 8] = ["hideNoteSpawnEffect", "arcVisibility", "saberTrailIntensity", "smokeGraphics", "screenDisplacementEffects", "maxShockwaveParticles", "mirrorQuality", "mainEffect"];
pub const SIDE_VIEWS: [&str; 3] = ["Back", "Right", "Top"];
const TRAIL_STYLES: [(&str, f64); 3] = [("dim", 1.0), ("timeDependence", 2.0), ("slim", 3.0)];
const ARC_INTENSITY: [(&str, f64); 4] = [("none", 0.0), ("low", 0.5), ("standard", 1.0), ("high", 1.5)];
const MIRROR: [(&str, f64); 3] = [("off", 0.0), ("medium", 1.0), ("high", 2.0)];
const EFFECTS: [(&str, f64); 3] = [("all", 0.0), ("strobeFilter", 1.0), ("none", 2.0)];
const CHROMA_KEYS: [&str; 3] = ["chromaEventsDisabled", "chromaEnvironmentDisabled", "chromaNoteColorsDisabled"];

/// '#rrggbb' in 0..1, an unreadable channel 0.
fn rgb_loose(v: Option<&Json>) -> [f64; 3] {
    let text = v.filter(|v| v.truthy()).map_or_else(String::new, Json::to_js_string);
    let s = text.replacen('#', "", 1);
    let chars: Vec<char> = s.chars().collect();
    [0, 2, 4].map(|i| {
        let part: String = chars.iter().skip(i).take(2).collect();
        or0(js_parse_int(&part, 16) / 255.0)
    })
}

/// /^#[0-9a-f]{6}$/i
fn is_hex(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|c| c.is_ascii_hexdigit())
}

pub const MAX_STOPS: usize = 8;
pub const PAINT_FLOATS: usize = 1 + 3 * MAX_STOPS;
const MIN_STOPS: usize = 2;

/// A stored gradient's stops ('#rrggbb,...'): at least two, else the rainbow's.
pub fn parse_stops(text: Option<&Json>) -> Vec<String> {
    let text = text.filter(|v| v.truthy()).map_or_else(String::new, Json::to_js_string);
    let stops: Vec<String> = text.split(',').map(|s| s.trim().to_lowercase()).filter(|s| is_hex(s)).take(MAX_STOPS).collect();
    if stops.len() >= MIN_STOPS {
        stops
    } else {
        RAINBOW.split(',').map(str::to_owned).collect()
    }
}

/// (id, name, stops).
pub const GRADIENT_PRESETS: [(&str, &str, &str); 7] = [
    ("rainbow", "Rainbow", RAINBOW),
    ("fire", "Fire", "#ff2a00,#ff8c00,#ffd000"),
    ("ice", "Ice", "#ffffff,#8fe3ff,#2f7dff"),
    ("gold", "Gold", "#fff2a8,#ffc21a,#c27c00"),
    ("neon", "Neon", "#ff00e1,#00f0ff"),
    ("toxic", "Toxic", "#c8ff00,#00ff6a"),
    ("sunset", "Sunset", "#ff3d7f,#ff9f43,#ffe66d"),
];
pub const MIN_GRADIENT_STOPS: usize = MIN_STOPS;

/// The preset whose stops these are, else 'custom'.
pub fn preset_of(stops: &[String]) -> &'static str {
    let text = stops.join(",");
    GRADIENT_PRESETS.iter().find(|p| p.2 == text).map_or("custom", |p| p.0)
}

/// A stored gradient's preset name, else 'Custom'.
pub fn gradient_name(text: Option<&Json>) -> &'static str {
    let id = preset_of(&parse_stops(text));
    GRADIENT_PRESETS.iter().find(|p| p.0 == id).map_or("Custom", |p| p.1)
}

/// (hex, percent) with the first stop again at 100: cyclic, as drawn.
pub fn gradient_css_stops(stops: &[String]) -> Vec<(String, String)> {
    let n = stops.len().max(1);
    stops.iter().chain(stops.first()).enumerate().map(|(i, s)| (s.clone(), bsr_shell_core::json::js_to_fixed(i as f64 / n as f64 * 100.0, 1))).collect()
}

/// A valid '#rrggbb' in 0..1.
fn rgb_hex(hex: &str) -> [f64; 3] {
    [1, 3, 5].map(|i| js_parse_int(&hex[i..i + 2], 16) / 255.0)
}

/// The page modules' state their calls depend on.
#[derive(Clone, Debug, Default)]
pub struct Applier {
    /// The game's view: neither the profile colors nor the map's settings request apply.
    pub game_view: bool,
    /// None until a load says; a map preview highlights nothing.
    pub preview: Option<bool>,
    /// The session is set up: the jump setting applies to it.
    pub session: bool,
    /// The 'distance' jump setting's slider value.
    pub slider_jd: f64,
    /// ?jd= for the first load.
    pub query_jd: Option<f64>,
    pub headset_requested: bool,
    /// The side view filling the canvas (None: Main).
    pub fullscreen: Option<usize>,
    /// The replay player's profile scheme by PROFILE_KEYS.
    pub profile: [Option<String>; 9],
    /// The player's mask (it starts with every kind drawn).
    pub hidden_objects: u32,
}

impl Applier {
    pub fn new(game_view: bool) -> Applier {
        Applier { game_view, ..Applier::default() }
    }

    /// The modules' first application after the camera's, in main.js's order.
    pub fn init(&mut self, s: &Settings) -> Vec<Call> {
        let mut out = vec![self.view(s), self.colors(s)];
        out.extend(self.switches(s));
        out.extend(self.game(s));
        out.push(anti_aliasing(s));
        out.push(effects(s));
        out.push(parts(s));
        out.extend(self.side_views(s));
        out.push(chroma(s));
        out.extend(self.objects(s));
        out.push(note_style(s));
        out
    }

    /// The hidden kinds' mask when it changed.
    pub fn objects(&mut self, s: &Settings) -> Option<Call> {
        let mask = bsr_shell_core::query::hidden_mask(&|k| s.get(k).cloned());
        if mask == self.hidden_objects {
            return None;
        }
        self.hidden_objects = mask;
        Some(Call::SetHiddenObjects(mask as f64))
    }

    /// Every listener's calls for a changed `key` (None: every key, after an import or a reset), in the page's order;
    /// a jump setting comes last (its timer).
    pub fn changed(&mut self, s: &Settings, key: Option<&str>) -> Vec<Call> {
        let k = key.unwrap_or("");
        let all = key.is_none();
        let mut out = Vec::new();
        let mut later = Vec::new();
        // Cameras
        if all || is_fpv_key(k) {
            out.push(fpv_call(s));
        }
        // main.js
        if all || k.starts_with("pitchCompensation") {
            out.push(Call::PitchCompensation { enabled: s.truthy("pitchCompensation"), threshold: s.num("pitchCompensationTreshold") });
        }
        if all || k == "environment" {
            out.push(Call::Environment);
        }
        // GameView
        if all || VIEW_KEYS.contains(&k) {
            out.push(self.view(s));
        }
        if !all && JUMP_KEYS.contains(&k) && self.session {
            let (kind, value) = self.jump_setting(s);
            later.push(Call::SetJump { kind, value });
        }
        // Colors
        if all || SCHEME_KEYS.contains(&k) || COLOR_KEYS_EXTRA.contains(&k) {
            out.push(self.colors(s));
        }
        // ViewerSwitches
        if all || SWITCH_KEYS.contains(&k) {
            out.extend(self.switches(s));
        }
        if all || GAME_KEYS.contains(&k) {
            out.extend(self.game(s));
        }
        if all || k == "antiAliasing" {
            out.push(anti_aliasing(s));
        }
        if all || k == "environmentEffects" {
            out.push(effects(s));
        }
        if all || k == "envParts" {
            out.push(parts(s));
        }
        if all || k.starts_with("orthographic") {
            out.extend(self.side_views(s));
        }
        if all || CHROMA_KEYS.contains(&k) {
            out.push(chroma(s));
        }
        if all || bsr_shell_core::query::OBJECT_KINDS.iter().any(|(_, key, _)| *key == k) {
            out.extend(self.objects(s));
        }
        // NoteStyle
        if all || is_note_key(k) {
            out.push(note_style(s));
        }
        // MapSettings (a key change only), HitSounds, the hot reload watcher, ui.js's song volume
        if k == "mapSettingsOverrides" {
            out.push(Call::ApplyMap(!self.game_view && !s.is("mapSettingsOverrides", "ignore")));
        }
        if all || k == "volume" || k == "hitSoundMix" {
            out.push(Call::HitSoundVolume(volume_levels(s).hit));
        }
        if all || k == "realHitsounds" {
            out.push(Call::HitSoundTimes);
        }
        if all || k == "hitSoundChoice" || k == "hitSound" || k == "badCutSound" {
            out.push(Call::HitSoundBuffer);
        }
        if all || k == "mapHotReload" {
            out.push(Call::MapHotReload);
        }
        if all || matches!(k, "hitScoreConfig" | "hitScoreConfigs" | "applyPlayerSettings" | "hitScores" | "hitScoreItalics") {
            out.push(Call::HitScoreLook);
        }
        if all || k == "volume" || k == "musicMix" {
            out.push(Call::SongVolume(volume_levels(s).song));
        }
        // main.js's zenWalls listener (a key change only)
        if k == "zenWalls" {
            out.push(Call::ZenWalls);
        }
        out.extend(later);
        out
    }

    pub fn view(&self, s: &Settings) -> Call {
        let highlight = self.preview != Some(true);
        Call::SetView {
            no_jumps: s.truthy("disableJumps"),
            modifier_visuals: not_false(s, "showNoteModifierVisuals"),
            smoothing_ms: or0(s.num("movementSmoothing")),
            saber_offset: or0(s.num("saberOffset")),
            tricks: s.truthy("showTreecks"),
            highlight_errors: highlight && s.truthy("highlightErrors"),
            highlight_perfect: highlight && s.truthy("highlight115s"),
        }
    }

    /// A map preview loads (true) or a replay.
    pub fn set_preview(&mut self, s: &Settings, on: bool) -> Vec<Call> {
        if self.preview == Some(on) {
            return Vec::new();
        }
        self.preview = Some(on);
        vec![self.view(s)]
    }

    /// (kind, value).
    pub fn jump_setting(&self, s: &Settings) -> (f64, f64) {
        match s.get("noteJumpType").and_then(Json::as_str) {
            Some("dynamic") => (JUMP_DYNAMIC, or0(s.num("noteJumpStartBeatOffset"))),
            Some("static") => (JUMP_STATIC, or_falsy(s.num("noteJumpFixedDuration"), 0.5)),
            Some("distance") => (JUMP_DISTANCE, or0(self.slider_jd)),
            _ => (JUMP_REPLAY, 0.0),
        }
    }

    /// A new load: the URL's JD for the first one, the settings' jump setting after; a slider distance does not carry
    /// over.
    pub fn new_load(&mut self, s: &Settings, first: bool) -> Vec<Call> {
        let call = match self.query_jd.filter(|_| first) {
            Some(jd) => Call::SetStartJump { kind: JUMP_DISTANCE, value: jd },
            None => {
                if !first {
                    self.query_jd = None;
                }
                let (kind, value) = self.jump_setting(s);
                Call::SetStartJump { kind: if kind == JUMP_DISTANCE { JUMP_REPLAY } else { kind }, value }
            }
        };
        self.session = false;
        vec![call]
    }

    pub fn profile_applies(&self, s: &Settings) -> bool {
        !self.game_view && s.truthy("applyPlayerSettings")
    }

    /// The replay player's profileSettings; None between replays.
    pub fn replay_player(&mut self, s: &Settings, profile_settings: Option<&Json>) -> Vec<Call> {
        match profile_settings {
            None => self.profile = Default::default(),
            Some(p) => {
                for (i, key) in PROFILE_KEYS.iter().enumerate() {
                    self.profile[i] = p.get(key).and_then(profile_color);
                }
            }
        }
        vec![self.colors(s)]
    }

    /// Player.set_colors' JSON.
    pub fn colors(&self, s: &Settings) -> Call {
        // None: undefined, left out of the JSON.
        let on = s.truthy("colorOverride");
        let lights = on && !s.is("colorOverrideType", "notes");
        let when = |c: bool, key: &str| if c { s.get(key).cloned() } else { Some(Json::Null) };
        // The value when set and not the JS default, else null.
        let pick = |key: &str| -> Json {
            match s.get(key) {
                Some(v) if v.truthy() && !same(Some(v), default_color(key)) => v.clone(),
                _ => Json::Null,
            }
        };
        let bg0 = pick("redBGColor");
        let bg1 = pick("blueBGColor");
        let or_else = |v: &Json, f: Option<Json>| if v.truthy() { Some(v.clone()) } else { f };
        let mut o: Vec<(&str, Option<Json>)> = vec![
            ("saberA", when(on, "saberAColor")),
            ("saberB", when(on, "saberBColor")),
            ("walls", when(on, "wallColor")),
            ("light0", when(lights, "redEventColor")),
            ("light1", when(lights, "blueEventColor")),
            ("light0Boost", when(lights, "environment0BoostColor")),
            ("light1Boost", when(lights, "environment1BoostColor")),
            ("back0", or_else(&bg0, when(lights, "redEventColor"))),
            ("back1", or_else(&bg1, when(lights, "blueEventColor"))),
            ("back0Boost", if bg0.truthy() { Some(Json::Null) } else { when(lights, "environment0BoostColor") }),
            ("back1Boost", if bg1.truthy() { Some(Json::Null) } else { when(lights, "environment1BoostColor") }),
            ("lightW", Some(Json::Null)),
            ("lightWBoost", Some(Json::Null)),
            ("bombs", Some(pick("bombColor"))),
        ];
        if self.profile_applies(s) {
            let p = |i: usize| self.profile[i].clone().filter(|v| !v.is_empty());
            let mut put = |key: &str, v: Option<String>| {
                let v = v.map_or(Json::Null, Json::Str);
                o.iter_mut().find(|(k, _)| *k == key).unwrap().1 = Some(v);
            };
            for (i, key) in [(0, "saberA"), (1, "saberB"), (8, "walls")] {
                if p(i).is_some() {
                    put(key, p(i));
                }
            }
            // The profile's scheme colors every light, the backgrounds too.
            for (base, boost, light, back) in [(2, 5, "light0", "back0"), (3, 6, "light1", "back1")] {
                if p(base).is_some() {
                    put(light, p(base));
                    put(back, p(base));
                }
                if p(base).is_some() || p(boost).is_some() {
                    put(&format!("{light}Boost"), p(boost));
                    put(&format!("{back}Boost"), p(boost));
                }
            }
            for (i, key) in [(4, "lightW"), (7, "lightWBoost")] {
                if p(i).is_some() {
                    put(key, p(i));
                }
            }
        }
        let obj = o.into_iter().filter_map(|(k, v)| v.map(|v| (k.to_owned(), v))).collect();
        Call::SetColors(Json::Obj(obj).stringify())
    }

    /// The switches, the trails, the debug views (and the headset model's one fetch).
    pub fn switches(&mut self, s: &Settings) -> Vec<Call> {
        let trail = s.get("trailType");
        let bright = trail.and_then(Json::as_str) == Some("bright");
        let width = s.num("saberWidth");
        let mut out = vec![Call::SetSwitches { debris: !s.truthy("reducedDebris"), saber_width: if width.is_nan() { 1.0 } else { width / 100.0 }, game_trail: bright }];
        let style = lookup_value(trail, &TRAIL_STYLES);
        let length = s.num("trailLength");
        let game_length = s.num("gameTrailLength");
        let trail_width = s.num("trailWidth");
        let cover = if trail_width.is_nan() { 1.0 } else { trail_width.min(100.0).max(1.0) / 100.0 };
        let tip = s.truthy("tipTrail");
        out.push(Call::SetGameTrail { length: or(game_length, 24.0), cover });
        let tip_length = if bright { or(game_length, 24.0) } else { or(length, 20.0) };
        out.push(match style {
            Some(kind) => Call::SetTrailStyle { kind, length: or(length, 20.0), good: rgb_loose(s.get("goodTdColor")), bad: rgb_loose(s.get("badTdColor")), cover, tip },
            None => Call::SetTrailStyle { kind: 0.0, length: tip_length, good: [0.0; 3], bad: [0.0; 3], cover, tip },
        });
        let headset = or0(s.num("headsetOpacity")) / 100.0;
        if headset > 0.0 && !self.headset_requested {
            self.headset_requested = true;
            out.push(Call::LoadHeadsetModel);
        }
        out.push(Call::SetDebugViews { hitboxes: s.truthy("showHitboxes"), axes: s.truthy("showSaberAxes"), headset, gaze: s.truthy("showEyeTracking"), gaze_smoothing_ms: or0(s.num("eyeTrackingSmoothing")) });
        out
    }

    pub fn game(&self, s: &Settings) -> Vec<Call> {
        vec![Call::SetGameOptions {
            hide_spawn_effect: s.truthy("hideNoteSpawnEffect"),
            arc_intensity: lookup(s, "arcVisibility", &ARC_INTENSITY).unwrap_or(1.0),
            trail_intensity: or(s.num("saberTrailIntensity"), 0.5),
            smoke: not_false(s, "smokeGraphics"),
            screen_displacement: not_false(s, "screenDisplacementEffects"),
            shockwaves: s.num("maxShockwaveParticles") > 0.0,
            mirror: lookup(s, "mirrorQuality", &MIRROR).unwrap_or(2.0),
            bloom: not_false(s, "mainEffect"),
        }]
    }

    /// A fullscreen view that turns off gives the canvas back.
    pub fn side_views(&mut self, s: &Settings) -> Vec<Call> {
        let mut out: Vec<Call> = SIDE_VIEWS
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let k = format!("orthographic{name}");
                Call::SetSideView { index: i as f64, enabled: s.truthy(&format!("{k}Enabled")), frustum: s.num(&format!("{k}Frustum")), far: s.num(&format!("{k}Far")), pan_x: or0(s.num(&format!("{k}PanX"))), pan_y: or0(s.num(&format!("{k}PanY"))) }
            })
            .collect();
        out.push(self.fullscreen_call(s));
        out
    }

    /// A side view's fullscreen button (None: Main's).
    pub fn toggle_fullscreen(&mut self, s: &Settings, view: Option<usize>) -> Call {
        self.fullscreen = if self.fullscreen == view { None } else { view };
        self.fullscreen_call(s)
    }

    fn fullscreen_call(&mut self, s: &Settings) -> Call {
        if let Some(i) = self.fullscreen {
            if !s.truthy(&format!("orthographic{}Enabled", SIDE_VIEWS[i])) {
                self.fullscreen = None;
            }
        }
        Call::SetSideViewFullscreen(self.fullscreen.map_or(-1.0, |i| i as f64))
    }
}

/// 0 (Off) or 4, else 4.
pub fn anti_aliasing(s: &Settings) -> Call {
    let level = s.get("antiAliasing").map_or(f64::NAN, |v| js_parse_int(&v.to_js_string(), 10));
    Call::SetAntiAliasing(or(level, 4.0))
}

pub fn effects(s: &Settings) -> Call {
    Call::SetEffectsFilter(lookup(s, "environmentEffects", &EFFECTS).unwrap_or(0.0))
}

/// envParts as JSON; not an object: {}.
pub fn parts(s: &Settings) -> Call {
    let map = match s.get("envParts") {
        Some(v @ Json::Obj(_)) => v.stringify(),
        _ => "{}".into(),
    };
    Call::SetEnvParts(map)
}

pub fn chroma(s: &Settings) -> Call {
    let [e, v, n] = CHROMA_KEYS.map(|k| s.truthy(k));
    Call::SetChroma { events_disabled: e, environment_disabled: v, note_colors_disabled: n }
}

/// NoteStyle's listener keys.
pub fn is_note_key(key: &str) -> bool {
    matches!(key, "noteScale" | "highlightErrors" | "highlight115s" | "hlOutlineWidth" | "hlOutlineGlow" | "hlGradientSpeed") || bsr_shell_core::settings::highlight_defaults().iter().any(|(k, _)| k == key)
}

/// Nine paints (per category, per effect): the stop count, then up to 8 rgb stops.
pub fn note_style(s: &Settings) -> Call {
    let mut paints = vec![0f32; HIGHLIGHT_CATEGORIES.len() * HIGHLIGHT_EFFECTS.len() * PAINT_FLOATS];
    for (ci, c) in HIGHLIGHT_CATEGORIES.iter().enumerate() {
        for (ei, e) in HIGHLIGHT_EFFECTS.iter().enumerate() {
            let key = format!("hl{e}{c}");
            let mode = s.get(&key).and_then(Json::as_str);
            let stops: Vec<String> = match mode {
                Some("color") => {
                    let color = s.get(&format!("{key}Color")).map(Json::to_js_string).filter(|c| is_hex(c));
                    let fallback = bsr_shell_core::settings::highlight_defaults().into_iter().find(|(k, _)| *k == format!("{key}Color")).and_then(|(_, v)| v.as_str().map(str::to_owned)).unwrap_or_default();
                    vec![color.unwrap_or(fallback)]
                }
                Some("gradient") => parse_stops(s.get(&format!("{key}Gradient"))),
                _ => Vec::new(),
            };
            let at = (ci * HIGHLIGHT_EFFECTS.len() + ei) * PAINT_FLOATS;
            paints[at] = stops.len() as f32;
            for (k, hex) in stops.iter().enumerate() {
                for (j, v) in rgb_hex(hex).iter().enumerate() {
                    paints[at + 1 + 3 * k + j] = *v as f32;
                }
            }
        }
    }
    let scale = s.num("noteScale");
    let width = s.num("hlOutlineWidth");
    let speed = s.num("hlGradientSpeed");
    Call::SetNoteStyle { scale: if scale.is_nan() { 1.0 } else { scale / 100.0 }, outline_width: or(width, 3.0), gradient_speed: or(speed, 0.5), outline_glow: s.truthy("hlOutlineGlow"), paints }
}
