//! The gameplay colors the objects draw with (ColorManager.ColorForType and the scheme's obstacles color), in gamma
//! space; the renderer linearizes them at MaterialPropertyBlock.SetColor like Unity. The environment's scheme, then
//! the beatmap's own scheme and SongCore's colors ([`ObjectColors::with_overrides`]). The player's own override scheme
//! is not in the replay.

use bsr_game::lights::scheme::{color_of, Color};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectColors {
    /// Left saber / ColorType.ColorA.
    pub saber_a: Color,
    pub saber_b: Color,
    pub obstacle: Color,
}

impl Default for ObjectColors {
    /// The game's default scheme (DefaultEnvironment's TheFirst colors).
    fn default() -> ObjectColors {
        ObjectColors { saber_a: [0.784_313_7, 0.078_431_38, 0.078_431_38, 1.0], saber_b: [0.156_862_7, 0.556_862_7, 0.823_529_4, 1.0], obstacle: [1.0, 0.188_235_3, 0.188_235_3, 1.0] }
    }
}

impl ObjectColors {
    /// From an environment pack's `lighting.colorScheme`.
    pub fn from_environment(color_scheme: &Value) -> ObjectColors {
        let d = ObjectColors::default();
        ObjectColors {
            saber_a: color_of(&color_scheme["saberA"]).unwrap_or(d.saber_a),
            saber_b: color_of(&color_scheme["saberB"]).unwrap_or(d.saber_b),
            obstacle: color_of(&color_scheme["obstacle"]).unwrap_or(d.obstacle),
        }
    }

    /// The map's overrides on top: `beatmap` = the info scheme's (saberA, saberB, obstacles) when it overrides notes on
    /// the map's own environment, then SongCore's colors, each when present.
    pub fn with_overrides(mut self, beatmap: Option<[Color; 3]>, songcore: [Option<Color>; 3]) -> ObjectColors {
        if let Some([a, b, o]) = beatmap {
            self.saber_a = a;
            self.saber_b = b;
            self.obstacle = o;
        }
        self.saber_a = songcore[0].unwrap_or(self.saber_a);
        self.saber_b = songcore[1].unwrap_or(self.saber_b);
        self.obstacle = songcore[2].unwrap_or(self.obstacle);
        self
    }

    /// ColorManager.ColorForType.
    pub fn for_type(&self, color_type: i32) -> Color {
        if color_type == 1 {
            self.saber_b
        } else {
            self.saber_a
        }
    }

    /// Heck's ColorBaseProvider values (ColorSchemeGetter): Note0 / Note1 (swapped for a left-handed play), obstacles,
    /// sabers A / B, the light show's environment colors 0 / 1 / W and their boosts (the normal colors without boost
    /// support, as EnvironmentColorManager fills them).
    pub fn provider_colors(&self, scheme: &bsr_game::lights::LightColorScheme, left_handed: bool) -> [[f32; 4]; 11] {
        let (note0, note1) = if left_handed { (self.saber_b, self.saber_a) } else { (self.saber_a, self.saber_b) };
        let boost = |b: Color, n: Color| if scheme.supports_boost { b } else { n };
        [
            note0,
            note1,
            self.obstacle,
            self.saber_a,
            self.saber_b,
            scheme.color0,
            scheme.color1,
            scheme.color_w,
            boost(scheme.color0_boost, scheme.color0),
            boost(scheme.color1_boost, scheme.color1),
            boost(scheme.color_w_boost, scheme.color_w),
        ]
    }
}
