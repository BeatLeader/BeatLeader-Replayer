use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shader {
    pub name: String,
    pub props: Vec<PropDesc>,
    #[serde(default)]
    pub load_order: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RenderStateDesc {
    /// (src, dst, src alpha, dst alpha, op, op alpha) as Unity's BlendMode / BlendOp
    pub blend: Option<[i64; 6]>,
    pub color_mask: i64,
    pub zwrite: bool,
    /// CompareFunction: 0 disabled, 1 never, 2 less, 3 equal, 4 lequal, 5 greater, 6 notequal, 7
    /// gequal, 8 always
    pub ztest: i64,
    /// CullMode: 0 off, 1 front, 2 back
    pub cull: i64,
    pub offset: (f32, f32),
    #[serde(default)]
    pub stencil: Option<StencilDesc>,
}

/// (comp, pass, fail, zFail) per face: CompareFunction (disabled = always) and StencilOp (0 keep, 1
/// zero, 2 replace, 3 incr-sat, 4 decr-sat, 5 invert, 6 incr-wrap, 7 decr-wrap).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StencilDesc {
    pub reference: i64,
    pub read_mask: i64,
    pub write_mask: i64,
    pub front: [i64; 4],
    pub back: [i64; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PropDesc {
    pub name: String,
    pub kind: i64,
    #[serde(with = "unbounded::vec4")]
    pub default: [f32; 4],
    pub default_texture: String,
    pub tex_dim: i64,
    /// SerializedPropertyFlags: 16 = [HDR] (serialized linear), 32 = [Gamma]
    pub flags: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PassEntry {
    pub program: usize,
    pub state: RenderStateDesc,
    pub light_mode: String,
    pub keywords: Vec<String>,
    /// per combination of the material's switches; `program` is the saved keywords' combination
    #[serde(default)]
    pub variants: Vec<PassVariant>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PassVariant {
    pub on: Vec<String>,
    pub program: usize,
}

/// Keywords Unity picks per draw: VERTEXLIGHT_ON (non-important point / spot lights as vertex
/// lights), SHADOWS_SCREEN (the main directional light's screen-space shadows on a receiving
/// renderer).
pub const ENGINE_KEYWORDS: [&str; 2] = ["VERTEXLIGHT_ON", "SHADOWS_SCREEN"];

/// Global keywords the game sets: MAIN_EFFECT_ENABLED (MainEffectController.OnPreRender),
/// ENABLE_BLOOM_FOG (BloomPrePass), SOFTPARTICLES_ON (Unity, QualitySettings.softParticles).
pub const GAME_KEYWORDS: [&str; 3] = [
    "MAIN_EFFECT_ENABLED",
    "ENABLE_BLOOM_FOG",
    SOFT_PARTICLES_KEYWORD,
];

pub const SOFT_PARTICLES_KEYWORD: &str = "SOFTPARTICLES_ON";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextureBinding {
    pub name: String,
    pub texture: Option<usize>,
    pub scale: [f32; 2],
    pub offset: [f32; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialEntry {
    pub name: String,
    pub shader: Option<usize>,
    pub queue: i64,
    pub passes: Vec<PassEntry>,
    pub textures: Vec<TextureBinding>,
    #[serde(with = "unbounded::floats")]
    pub floats: Vec<(String, f32)>,
    #[serde(with = "unbounded::colors")]
    pub colors: Vec<(String, [f32; 4])>,
    pub keywords: Vec<String>,
    pub problem: Option<String>,
    #[serde(default)]
    pub grabs: Vec<GrabPass>,
    /// the camera depth texture's caster (opaque queues): the ShadowCaster pass's SHADOWS_DEPTH
    /// variant or the built-in VertexLit caster
    #[serde(default)]
    pub caster: Option<PassEntry>,
    /// sorted: a variant's mask bit i = keyword i
    #[serde(default)]
    pub switches: Vec<String>,
    #[serde(default)]
    pub add: Vec<super::ForwardAdd>,
    /// the ShadowCaster pass's SHADOWS_CUBE variant, for point lights' shadow maps
    #[serde(default)]
    pub cube_caster: Option<PassEntry>,
    /// drawn only by cameras on the legacy VertexLit path ([`Camera::rendering_path`] 0)
    #[serde(default)]
    pub vertex_lit: Vec<PassEntry>,
    /// the [`GAME_KEYWORDS`] its shader declares with global scope: on while the game's is, or
    /// while the material's own is
    #[serde(default)]
    pub game_keywords: Vec<String>,
    /// the asset's place in Unity's instance-ID order, which draw-order ties go by
    #[serde(default)]
    pub load_order: u32,
}

/// A ShaderLab `GrabPass` before `passes[before]`: "" grabs `_GrabTexture` again for every object,
/// a named texture once per frame at the first object drawing with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrabPass {
    pub before: usize,
    pub name: String,
}

impl MaterialEntry {
    pub fn float(&self, name: &str) -> Option<f32> {
        self.floats.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }

    pub fn color(&self, name: &str) -> Option<[f32; 4]> {
        self.colors.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }

    /// Unity reads Color / Vector from m_Colors, Float / Range / Int from m_Floats; the other map is inert
    pub fn saved(&self, prop: &PropDesc) -> Option<[f32; 4]> {
        match prop.kind {
            0 | 1 => self.color(&prop.name),
            _ => self.float(&prop.name).map(|f| [f, 0.0, 0.0, 0.0]),
        }
    }
}

/// Unity keeps infinite and NaN material values (Standard Particles' `_CameraFadeParams` with
/// equal fade distances); JSON has no such numbers, so they are written as text.
mod unbounded {
    use serde::de::{self, Visitor};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    struct F(f32);

    impl Serialize for F {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            match self.0 {
                v if v.is_finite() => s.serialize_f32(v),
                v if v.is_nan() => s.serialize_str("NaN"),
                v if v > 0.0 => s.serialize_str("inf"),
                _ => s.serialize_str("-inf"),
            }
        }
    }

    impl<'de> Deserialize<'de> for F {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            struct V;
            impl Visitor<'_> for V {
                type Value = F;
                fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                    f.write_str("a number, \"inf\", \"-inf\" or \"NaN\"")
                }
                fn visit_f64<E: de::Error>(self, v: f64) -> Result<F, E> {
                    Ok(F(v as f32))
                }
                fn visit_i64<E: de::Error>(self, v: i64) -> Result<F, E> {
                    Ok(F(v as f32))
                }
                fn visit_u64<E: de::Error>(self, v: u64) -> Result<F, E> {
                    Ok(F(v as f32))
                }
                fn visit_str<E: de::Error>(self, v: &str) -> Result<F, E> {
                    match v {
                        "inf" => Ok(F(f32::INFINITY)),
                        "-inf" => Ok(F(f32::NEG_INFINITY)),
                        "NaN" => Ok(F(f32::NAN)),
                        _ => Err(E::invalid_value(de::Unexpected::Str(v), &self)),
                    }
                }
            }
            d.deserialize_any(V)
        }
    }

    pub mod vec4 {
        use super::*;

        pub fn serialize<S: Serializer>(v: &[f32; 4], s: S) -> Result<S::Ok, S::Error> {
            v.map(F).serialize(s)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f32; 4], D::Error> {
            Ok(<[F; 4]>::deserialize(d)?.map(|f| f.0))
        }
    }

    pub mod floats {
        use super::*;

        pub fn serialize<S: Serializer>(v: &[(String, f32)], s: S) -> Result<S::Ok, S::Error> {
            s.collect_seq(v.iter().map(|(n, x)| (n, F(*x))))
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(
            d: D,
        ) -> Result<Vec<(String, f32)>, D::Error> {
            let v = Vec::<(String, F)>::deserialize(d)?;
            Ok(v.into_iter().map(|(n, f)| (n, f.0)).collect())
        }
    }

    pub mod colors {
        use super::*;

        pub fn serialize<S: Serializer>(v: &[(String, [f32; 4])], s: S) -> Result<S::Ok, S::Error> {
            s.collect_seq(v.iter().map(|(n, c)| (n, c.map(F))))
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(
            d: D,
        ) -> Result<Vec<(String, [f32; 4])>, D::Error> {
            let v = Vec::<(String, [F; 4])>::deserialize(d)?;
            Ok(v.into_iter().map(|(n, c)| (n, c.map(|f| f.0))).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unbounded_values_round_trip() {
        let mut entry: MaterialEntry = serde_json::from_str(
            r#"{"name":"m","shader":null,"queue":2000,"passes":[],"textures":[],"floats":[],
            "colors":[],"keywords":[],"problem":null}"#,
        )
        .unwrap();
        entry.floats = vec![("_A".into(), f32::NEG_INFINITY), ("_B".into(), 0.5)];
        entry.colors = vec![(
            "_CameraFadeParams".into(),
            [0.0, f32::INFINITY, f32::NAN, 1.0],
        )];
        let json = serde_json::to_string(&entry).unwrap();
        assert!(json.contains(r#"[0.0,"inf","NaN",1.0]"#), "{json}");
        let back: MaterialEntry = serde_json::from_str(&json).unwrap();
        assert_eq!(back.floats[0].1, f32::NEG_INFINITY);
        assert_eq!(back.floats[1].1, 0.5);
        let c = back.colors[0].1;
        assert!(c[0] == 0.0 && c[1] == f32::INFINITY && c[2].is_nan() && c[3] == 1.0);
    }

    #[test]
    fn saved_value_by_property_type() {
        let mut entry: MaterialEntry = serde_json::from_str(
            r#"{"name":"m","shader":null,"queue":2000,"passes":[],"textures":[],"floats":[],
            "colors":[],"keywords":[],"problem":null}"#,
        )
        .unwrap();
        entry.floats = vec![("_TileSpeed".into(), 1.0), ("_Speed".into(), 2.0)];
        entry.colors = vec![
            ("_TileSpeed".into(), [0.0, 0.0, 0.5, 0.0]),
            ("_Speed".into(), [3.0, 3.0, 3.0, 3.0]),
        ];
        let prop = |name: &str, kind| PropDesc {
            name: name.into(),
            kind,
            default: [0.0; 4],
            default_texture: String::new(),
            tex_dim: 0,
            flags: 0,
        };
        assert_eq!(
            entry.saved(&prop("_TileSpeed", 1)),
            Some([0.0, 0.0, 0.5, 0.0])
        );
        assert_eq!(entry.saved(&prop("_Speed", 3)), Some([2.0, 0.0, 0.0, 0.0]));
        entry.floats.clear();
        assert_eq!(entry.saved(&prop("_Speed", 2)), None);
    }
}
