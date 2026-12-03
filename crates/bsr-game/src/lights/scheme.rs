//! The ColorScheme the light show uses, and C# Color helpers. Colors are C# `Color`s in gamma space, alpha = brightness.
//!
//! Resolution:
//! 1. the environment's default scheme;
//! 2. the beatmap's scheme where GetColorSchemeForLightshowOverride picks it: the info scheme at the difficulty's
//!    `_beatmapColorSchemeIdx` (v2 entries only with `useOverride`), when it overrides lights and the loaded environment
//!    is the map's own. Slots 0/1 and their boosts come from it with boost support; W / WBoost stay the environment's;
//! 3. SongCore's per-difficulty colors (a useOverride v2 info scheme by the index, else the difficulty customData
//!    `_colorLeft` .. `_envColorWhiteBoost`). When any is present: environmentColor0 = envLeft ?? colorLeft ?? current
//!    (1 likewise), W = envWhite ?? current, boosts = env*Boost ?? current, boost support = both boost colors !=
//!    default(Color).

use bsr_format::info::{DifficultyInfo, Info, InfoColorScheme, InfoFormat, SchemeColor};
use serde_json::Value;

pub type Color = [f32; 4];

pub const CLEAR: Color = [0.0, 0.0, 0.0, 0.0];

/// UnityEngine.Color * Color (component-wise, alpha included).
#[inline]
pub fn mul(a: Color, b: Color) -> Color {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
}

/// Color.ColorWithAlpha.
#[inline]
pub fn with_alpha(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], a]
}

/// Color.LerpUnclamped.
#[inline]
pub fn lerp_unclamped(a: Color, b: Color, t: f32) -> Color {
    let l = |x: f32, y: f32| ((x as f64) + ((y as f64) - (x as f64)) * t as f64) as f32;
    [l(a[0], b[0]), l(a[1], b[1]), l(a[2], b[2]), l(a[3], b[3])]
}

/// Color.grayscale (0.299 r + 0.587 g + 0.114 b).
#[inline]
pub fn grayscale(c: Color) -> f32 {
    ((0.299f32 as f64) * c[0] as f64 + (0.587f32 as f64) * c[1] as f64 + (0.114f32 as f64) * c[2] as f64) as f32
}

/// Mathf.GammaToLinearSpace: the exact piecewise sRGB curve below 1, a 2.2 power from 1 up (game-measured).
pub fn gamma_to_linear(x: f32) -> f32 {
    let x = x as f64;
    let v = if x <= 0.04045 {
        x / 12.92
    } else if x < 1.0 {
        ((x + 0.055) / 1.055).powf(2.4)
    } else {
        x.powf(2.2)
    };
    v as f32
}

/// Mathf.LinearToGammaSpace; 0 and below give 0.
pub fn linear_to_gamma(x: f32) -> f32 {
    let x = x as f64;
    let v = if x <= 0.0 {
        0.0
    } else if x <= 0.0031308 {
        x * 12.92
    } else if x < 1.0 {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    } else {
        x.powf(1.0 / 2.2)
    };
    v as f32
}

/// Color.linear: rgb GammaToLinearSpace, alpha as is.
#[inline]
pub fn linear(c: Color) -> Color {
    [gamma_to_linear(c[0]), gamma_to_linear(c[1]), gamma_to_linear(c[2]), c[3]]
}

/// Color == default(Color): Vector4 equality, sqrMagnitude of the difference < 9.9999994e-11.
pub fn is_default(c: Color) -> bool {
    c[0] * c[0] + c[1] * c[1] + c[2] * c[2] + c[3] * c[3] < 9.999_999_4e-11
}

/// `[r, g, b, a]`; a 3-array is opaque.
pub fn color_of(v: &Value) -> Option<Color> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    let f = |i: usize, def: f32| a.get(i).and_then(Value::as_f64).map_or(def, |x| x as f32);
    Some([f(0, 0.0), f(1, 0.0), f(2, 0.0), f(3, 1.0)])
}

/// The scheme slots the light show reads (ColorManager.ColorForType for the environment types).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorScheme {
    pub color0: Color,
    pub color1: Color,
    pub color_w: Color,
    pub color0_boost: Color,
    pub color1_boost: Color,
    pub color_w_boost: Color,
    pub supports_boost: bool,
}

impl ColorScheme {
    /// lighting.json `colorScheme`.
    pub fn from_lighting(cs: &Value) -> Option<ColorScheme> {
        Some(ColorScheme {
            color0: color_of(&cs["color0"])?,
            color1: color_of(&cs["color1"])?,
            color_w: color_of(&cs["colorW"])?,
            color0_boost: color_of(&cs["color0Boost"]).unwrap_or(CLEAR),
            color1_boost: color_of(&cs["color1Boost"]).unwrap_or(CLEAR),
            color_w_boost: color_of(&cs["colorWBoost"]).unwrap_or(CLEAR),
            supports_boost: cs["supportsBoost"].as_bool().unwrap_or(false),
        })
    }

    /// ColorManager.ColorForType for EnvironmentColorType 0 / 1 / 2 (W): the boost slots only when the scheme supports
    /// boost.
    pub fn for_type(&self, ty: i32, boost: bool) -> Color {
        let b = boost && self.supports_boost;
        match (ty, b) {
            (1, false) => self.color1,
            (1, true) => self.color1_boost,
            (2, false) => self.color_w,
            (2, true) => self.color_w_boost,
            (_, false) => self.color0,
            (_, true) => self.color0_boost,
        }
    }

    /// The scheme slot an EnvironmentColorManager asset receives. The game's references are crossed: the asset
    /// "EnvironmentColor0" receives environmentColor1 and vice versa. Boost assets take the normal colors when the
    /// scheme has no boost.
    pub fn slot(&self, name: &str) -> Option<Color> {
        Some(match name {
            "color0" => self.color0,
            "color1" => self.color1,
            "color0Boost" if self.supports_boost => self.color0_boost,
            "color0Boost" => self.color0,
            "color1Boost" if self.supports_boost => self.color1_boost,
            "color1Boost" => self.color1,
            _ => return None,
        })
    }
}

/// The viewer's color scheme override: each slot set replaces the resolved scheme's; Chroma's per-event colors still
/// win. `back` is for the type-0 switches (BackLasers), `lights` for every other switch, the v3 groups, the sky
/// gradient, the event particles and Heck's environment providers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SchemeOverride {
    /// [Color0, Color1] of the light switches other than type 0's.
    pub lights: [Option<Color>; 2],
    /// [Color0, Color1] of the type-0 switches.
    pub back: [Option<Color>; 2],
    /// The boost colors of `lights` / `back` (the game's edited scheme has its own, with boost support); None = a
    /// replaced slot boosts to its own color.
    pub lights_boost: [Option<Color>; 2],
    pub back_boost: [Option<Color>; 2],
    /// environmentColorW and its boost, for every switch; a white without a boost boosts to itself.
    pub white: Option<Color>,
    pub white_boost: Option<Color>,
}

impl SchemeOverride {
    /// The scheme with `slots` replaced, each with its boost color (`boost`, else the color itself).
    fn with(&self, scheme: &ColorScheme, slots: [Option<Color>; 2], boost: [Option<Color>; 2]) -> ColorScheme {
        let mut s = *scheme;
        if let Some(c) = self.white {
            s.color_w = c;
            s.color_w_boost = self.white_boost.unwrap_or(c);
            if self.white_boost.is_some() && !s.supports_boost {
                // a scheme without boost support holds placeholder boosts: the other slots boost to their colors
                s.color0_boost = s.color0;
                s.color1_boost = s.color1;
                s.supports_boost = true;
            }
        }
        if let Some(c) = slots[0] {
            s.color0 = c;
            s.color0_boost = boost[0].unwrap_or(c);
        }
        if let Some(c) = slots[1] {
            s.color1 = c;
            s.color1_boost = boost[1].unwrap_or(c);
        }
        if slots.iter().zip(&boost).any(|(c, b)| c.is_some() && b.is_some()) {
            // a scheme without boost support holds placeholder boosts the game replaces with the normal colors: W keeps
            // its color under a boost
            if !s.supports_boost {
                s.color_w_boost = s.color_w;
            }
            s.supports_boost = true;
        }
        s
    }

    /// The scheme every light reads but type 0's switches.
    pub fn lights(&self, scheme: &ColorScheme) -> ColorScheme {
        self.with(scheme, self.lights, self.lights_boost)
    }

    /// The scheme the type-0 switches read.
    pub fn back(&self, scheme: &ColorScheme) -> ColorScheme {
        self.with(scheme, self.back, self.back_boost)
    }

    pub fn is_empty(&self) -> bool {
        self.lights.iter().chain(&self.back).all(Option::is_none) && self.white.is_none()
    }
}

/// SongCore's per-difficulty colors, each present or not.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SongCoreColors {
    pub color_left: Option<Color>,
    pub color_right: Option<Color>,
    pub env_left: Option<Color>,
    pub env_right: Option<Color>,
    pub env_white: Option<Color>,
    pub env_left_boost: Option<Color>,
    pub env_right_boost: Option<Color>,
    pub env_white_boost: Option<Color>,
    pub obstacle: Option<Color>,
}

impl SongCoreColors {
    fn any(&self) -> bool {
        self.color_left.is_some()
            || self.color_right.is_some()
            || self.env_left.is_some()
            || self.env_right.is_some()
            || self.env_white.is_some()
            || self.obstacle.is_some()
            || self.env_left_boost.is_some()
            || self.env_right_boost.is_some()
            || self.env_white_boost.is_some()
    }
}

/// SongCore's GetMapColorFromJObject: an object with at least 3 members -> Color(r ?? 0, g ?? 0, b ?? 0, a ?? 1).
fn songcore_color(v: &Value) -> Option<Color> {
    let o = v.as_object()?;
    if o.len() < 3 {
        return None;
    }
    let f = |k: &str, def: f32| o.get(k).and_then(|x| x.as_f64().or_else(|| x.as_str().and_then(|s| s.parse().ok()))).map_or(def, |x| x as f32);
    Some([f("r", 0.0), f("g", 0.0), f("b", 0.0), f("a", 1.0)])
}

/// An info scheme color as SongCore reads it: alpha 1 when absent.
fn songcore_scheme_color(c: &SchemeColor) -> Color {
    [c.r, c.g, c.b, c.a.unwrap_or(1.0)]
}

/// An info scheme color as the base game reads it: an absent component is 0.
fn game_scheme_color(c: &SchemeColor) -> Color {
    [c.r, c.g, c.b, c.a.unwrap_or(0.0)]
}

/// SongCore's colors: a useOverride v2 info scheme at the difficulty's index (v4 schemes never qualify), else the
/// difficulty customData colors.
pub fn songcore_colors(info: &Info, diff: &DifficultyInfo) -> SongCoreColors {
    if info.format == InfoFormat::V2 {
        if let Some(entry) = diff.beatmap_color_scheme_idx.and_then(|i| usize::try_from(i).ok()).and_then(|i| info.color_schemes.get(i)) {
            if entry.use_override {
                let c = |x: &SchemeColor| Some(songcore_scheme_color(x));
                return SongCoreColors {
                    color_left: c(&entry.saber_a),
                    color_right: c(&entry.saber_b),
                    env_left: c(&entry.environment0),
                    env_right: c(&entry.environment1),
                    env_white: entry.environment_w.as_ref().map(songcore_scheme_color),
                    env_left_boost: c(&entry.environment0_boost),
                    env_right_boost: c(&entry.environment1_boost),
                    env_white_boost: entry.environment_w_boost.as_ref().map(songcore_scheme_color),
                    obstacle: c(&entry.obstacles),
                };
            }
        }
    }
    let cd: Value = diff.custom_data.as_ref().and_then(|r| serde_json::from_str(r.get()).ok()).unwrap_or(Value::Null);
    let c = |k: &str| songcore_color(&cd[k]);
    SongCoreColors {
        color_left: c("_colorLeft"),
        color_right: c("_colorRight"),
        env_left: c("_envColorLeft"),
        env_right: c("_envColorRight"),
        env_white: c("_envColorWhite"),
        env_left_boost: c("_envColorLeftBoost"),
        env_right_boost: c("_envColorRightBoost"),
        env_white_boost: c("_envColorWhiteBoost"),
        obstacle: c("_obstacleColor"),
    }
}

/// BeatmapBasicData.beatmapColorScheme: the difficulty's info scheme, v2 entries only with useOverride.
pub fn beatmap_scheme<'a>(info: &'a Info, diff: &DifficultyInfo) -> Option<&'a InfoColorScheme> {
    let entry = info.color_schemes.get(usize::try_from(diff.beatmap_color_scheme_idx?).ok()?)?;
    if info.format == InfoFormat::V2 && !entry.use_override {
        return None;
    }
    Some(entry)
}

/// The resolved scheme (see the module docs). `map_environment`: the game's !usingOverrideEnvironment.
pub fn resolve(env: &ColorScheme, info: &Info, diff: &DifficultyInfo, map_environment: bool) -> ColorScheme {
    let mut s = *env;
    if let Some(bm) = beatmap_scheme(info, diff).filter(|b| b.override_lights && map_environment) {
        s.color0 = game_scheme_color(&bm.environment0);
        s.color1 = game_scheme_color(&bm.environment1);
        s.color0_boost = game_scheme_color(&bm.environment0_boost);
        s.color1_boost = game_scheme_color(&bm.environment1_boost);
        s.supports_boost = true;
    }
    let sc = songcore_colors(info, diff);
    if !sc.any() {
        return s;
    }
    s.color0 = sc.env_left.or(sc.color_left).unwrap_or(s.color0);
    s.color1 = sc.env_right.or(sc.color_right).unwrap_or(s.color1);
    s.color_w = sc.env_white.unwrap_or(s.color_w);
    s.color0_boost = sc.env_left_boost.unwrap_or(s.color0_boost);
    s.color1_boost = sc.env_right_boost.unwrap_or(s.color1_boost);
    s.color_w_boost = sc.env_white_boost.unwrap_or(s.color_w_boost);
    s.supports_boost = !is_default(s.color0_boost) && !is_default(s.color1_boost);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_space_curves() {
        // game-measured
        assert!((gamma_to_linear(1.5) - 2.44006).abs() < 1e-4);
        assert!((gamma_to_linear(2.0) - 4.594794).abs() < 1e-4);
        assert!((linear_to_gamma(1.5) - 1.20238).abs() < 1e-4);
        assert!((linear_to_gamma(gamma_to_linear(0.5)) - 0.5).abs() < 1e-6);
        assert_eq!(gamma_to_linear(0.0), 0.0);
    }

    #[test]
    fn crossed_environment_assets() {
        let s = ColorScheme {
            color0: [1.0, 0.0, 0.0, 1.0],
            color1: [0.0, 0.0, 1.0, 1.0],
            color_w: [1.0; 4],
            color0_boost: CLEAR,
            color1_boost: CLEAR,
            color_w_boost: CLEAR,
            supports_boost: false,
        };
        // no boost support: the boost assets take the normal colors, ColorForType ignores boost
        assert_eq!(s.slot("color1Boost"), Some(s.color1));
        assert_eq!(s.for_type(0, true), s.color0);
        assert_eq!(s.for_type(2, false), s.color_w);
    }

    #[test]
    fn override_boost_colors() {
        let s = ColorScheme { color0: [1.0, 0.0, 0.0, 1.0], color1: [0.0, 0.0, 1.0, 1.0], color_w: [0.7; 4], color0_boost: CLEAR, color1_boost: CLEAR, color_w_boost: CLEAR, supports_boost: false };
        let green = [0.0, 1.0, 0.0, 1.0];
        let cyan = [0.0, 1.0, 1.0, 1.0];
        // without boost colors: a replaced slot boosts to its own color, the scheme's boost support unchanged
        let js = SchemeOverride { lights: [Some(green), None], ..Default::default() }.lights(&s);
        assert_eq!((js.color0, js.color0_boost, js.color1, js.supports_boost), (green, green, s.color1, false));
        // the game's edited scheme: its own boost colors and boost support; W keeps its color under a boost
        let game = SchemeOverride { lights: [Some(green), Some(cyan)], lights_boost: [Some(cyan), Some(green)], ..Default::default() };
        let l = game.lights(&s);
        assert_eq!((l.color0_boost, l.color1_boost, l.supports_boost, l.color_w_boost), (cyan, green, true, s.color_w));
        assert_eq!(l.for_type(0, true), cyan);
        // the type-0 switches without their own boosts: the slot colors
        assert_eq!(game.back(&s), s);
        assert!(SchemeOverride::default().is_empty());
    }

    #[test]
    fn override_white() {
        let s = ColorScheme { color0: [1.0, 0.0, 0.0, 1.0], color1: [0.0, 0.0, 1.0, 1.0], color_w: [0.7; 4], color0_boost: CLEAR, color1_boost: CLEAR, color_w_boost: CLEAR, supports_boost: false };
        let pink = [1.0, 0.5, 0.5, 1.0];
        let gold = [1.0, 0.8, 0.0, 1.0];
        // a profile's white alone: every switch's W, boosting to itself, the boost support unchanged
        let w = SchemeOverride { white: Some(pink), ..Default::default() };
        assert!(!w.is_empty());
        let (l, b) = (w.lights(&s), w.back(&s));
        assert_eq!((l.color_w, l.color_w_boost, l.supports_boost, l.color0), (pink, pink, false, s.color0));
        assert_eq!(b.color_w, pink);
        // with its boost: the scheme supports boost
        let wb = SchemeOverride { white: Some(pink), white_boost: Some(gold), ..Default::default() }.lights(&s);
        assert_eq!((wb.color_w_boost, wb.supports_boost), (gold, true));
        assert_eq!((wb.for_type(2, true), wb.for_type(0, true), wb.for_type(1, true)), (gold, s.color0, s.color1));
    }
}
