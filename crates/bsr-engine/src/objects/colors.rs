//! ColorManager.ColorForType and the scheme's obstacles color, in gamma space. The player's own
//! override scheme is not in the replay.

use bsr_game::lights::scheme::{color_of, Color};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectColors {
    /// ColorType.ColorA
    pub saber_a: Color,
    pub saber_b: Color,
    pub obstacle: Color,
}

/// This frame's colors for AssetComponents' colorers, gamma.
#[derive(Clone, Copy, Debug)]
pub struct SchemeColors {
    /// saber A's and B's
    pub sabers: [Color; 2],
    pub obstacle: Color,
    pub lights: Option<bsr_game::lights::LightColorScheme>,
    pub boost: bool,
}

impl SchemeColors {
    /// GetColorByType, and with `boost` GetBoostColorByType: a boost toggles between an environment
    /// color and its boost color.
    pub fn of(&self, color: bsr_vivify::pack::SchemeColor, boost: bool) -> Color {
        use bsr_vivify::pack::SchemeColor as C;
        let (slot, own_boost) = match color {
            C::LeftSaber => return self.sabers[0],
            C::RightSaber => return self.sabers[1],
            C::Obstacles => return self.obstacle,
            C::Environment0 => (0, false),
            C::Environment1 => (1, false),
            C::EnvironmentW => (2, false),
            C::Environment0Boost => (0, true),
            C::Environment1Boost => (1, true),
            C::EnvironmentWBoost => (2, true),
        };
        let Some(l) = &self.lights else {
            return self.sabers[slot & 1];
        };
        if own_boost != (boost && self.boost) {
            [l.color0_boost, l.color1_boost, l.color_w_boost][slot]
        } else {
            [l.color0, l.color1, l.color_w][slot]
        }
    }

    /// A tint's property value, linear.
    pub fn tint(&self, tint: &bsr_vivify::pack::SchemeTint) -> Color {
        let c = self.of(tint.color, tint.boost);
        super::linear(std::array::from_fn(|k| c[k] * tint.multiplier[k]))
    }
}

impl Default for ObjectColors {
    /// DefaultEnvironment's TheFirst colors.
    fn default() -> ObjectColors {
        ObjectColors {
            saber_a: [0.784_313_7, 0.078_431_38, 0.078_431_38, 1.0],
            saber_b: [0.156_862_7, 0.556_862_7, 0.823_529_4, 1.0],
            obstacle: [1.0, 0.188_235_3, 0.188_235_3, 1.0],
        }
    }
}

impl ObjectColors {
    pub fn from_environment(color_scheme: &Value) -> ObjectColors {
        let d = ObjectColors::default();
        ObjectColors {
            saber_a: color_of(&color_scheme["saberA"]).unwrap_or(d.saber_a),
            saber_b: color_of(&color_scheme["saberB"]).unwrap_or(d.saber_b),
            obstacle: color_of(&color_scheme["obstacle"]).unwrap_or(d.obstacle),
        }
    }

    /// `beatmap` = the info scheme's (saberA, saberB, obstacles) when it overrides notes on the
    /// map's own environment, then SongCore's colors.
    pub fn with_overrides(
        mut self,
        beatmap: Option<[Color; 3]>,
        songcore: [Option<Color>; 3],
    ) -> ObjectColors {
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

    /// Heck's ColorBaseProvider values (ColorSchemeGetter): Note0 / Note1 (swapped for a
    /// left-handed play), obstacles, sabers A / B, the environment colors 0 / 1 / W and their
    /// boosts (the normal colors without boost support, as EnvironmentColorManager fills them).
    pub fn provider_colors(
        &self,
        scheme: &bsr_game::lights::LightColorScheme,
        left_handed: bool,
    ) -> [[f32; 4]; 11] {
        let (note0, note1) = if left_handed {
            (self.saber_b, self.saber_a)
        } else {
            (self.saber_a, self.saber_b)
        };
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

#[cfg(test)]
mod scheme_tests {
    use super::*;
    use bsr_vivify::pack::{SchemeColor as C, SchemeTint};

    fn colors(boost: bool) -> SchemeColors {
        let grey = |v: f32| [v, v, v, 1.0];
        SchemeColors {
            sabers: [grey(0.1), grey(0.2)],
            obstacle: grey(0.3),
            lights: Some(bsr_game::lights::LightColorScheme {
                color0: grey(0.4),
                color1: grey(0.5),
                color_w: grey(0.6),
                color0_boost: grey(0.7),
                color1_boost: grey(0.8),
                color_w_boost: grey(0.9),
                supports_boost: true,
            }),
            boost,
        }
    }

    #[test]
    fn a_boost_swaps_environment_colors_both_ways() {
        let of = |boost, color, follows| colors(boost).of(color, follows)[0];
        for boost in [false, true] {
            assert_eq!(of(boost, C::LeftSaber, true), 0.1);
            assert_eq!(of(boost, C::RightSaber, true), 0.2);
            assert_eq!(of(boost, C::Obstacles, true), 0.3);
            assert_eq!(of(boost, C::Environment0, false), 0.4);
            assert_eq!(of(boost, C::EnvironmentWBoost, false), 0.9);
        }
        assert_eq!(of(true, C::Environment0, true), 0.7);
        assert_eq!(of(true, C::Environment1Boost, true), 0.5);
        assert_eq!(of(false, C::Environment1Boost, true), 0.8);
    }

    #[test]
    fn a_tint_multiplies_in_gamma() {
        let tint = SchemeTint {
            property: "_Color".into(),
            color: C::Environment1,
            boost: false,
            multiplier: [2.0, 1.0, 0.0, 0.5],
        };
        let out = colors(false).tint(&tint);
        assert!((out[0] - 1.0).abs() < 1e-6);
        assert!((out[1] - 0.214_041).abs() < 1e-4);
        assert_eq!((out[2], out[3]), (0.0, 0.5));
    }
}
