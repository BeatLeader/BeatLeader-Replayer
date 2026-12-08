use crate::shader::ShaderDesc;
use crate::{AssetBundle, Error, ObjRef, Value};

#[derive(Debug, Clone)]
pub struct TextureBinding {
    pub texture: Option<ObjRef>,
    pub scale: [f32; 2],
    pub offset: [f32; 2],
}

#[derive(Debug, Clone)]
pub struct MaterialData {
    pub name: String,
    pub shader: Option<ObjRef>,
    pub keywords: Vec<String>,
    pub render_queue: i64,
    pub textures: Vec<(String, TextureBinding)>,
    pub floats: Vec<(String, f32)>,
    pub colors: Vec<(String, [f32; 4])>,
    pub disabled_passes: Vec<String>,
}

fn map_pairs(v: Option<&Value>) -> Vec<(String, &Value)> {
    match v {
        Some(Value::Map(m)) => m
            .iter()
            .map(|(k, v)| (k.as_str().unwrap_or("").to_string(), v))
            .collect(),
        // older serializations: vector<pair>
        Some(Value::Array(a)) => a
            .iter()
            .map(|p| (p.string("first").to_string(), p.get("second").unwrap_or(p)))
            .collect(),
        _ => Vec::new(),
    }
}

impl MaterialData {
    pub fn load(ab: &AssetBundle, r: ObjRef) -> Result<MaterialData, Error> {
        let m = ab.read(r)?;
        let mut keywords: Vec<String> = m
            .string("m_ShaderKeywords")
            .split_whitespace()
            .map(str::to_string)
            .collect();
        keywords.extend(
            m.array("m_ValidKeywords")
                .iter()
                .filter_map(|k| k.as_str().map(str::to_string)),
        );
        let sp = m.get("m_SavedProperties");
        let textures = map_pairs(sp.and_then(|s| s.get("m_TexEnvs")))
            .into_iter()
            .map(|(k, t)| {
                (
                    k,
                    TextureBinding {
                        texture: t.get("m_Texture").and_then(|p| ab.resolve(r.0, p)),
                        scale: t
                            .get("m_Scale")
                            .map(|v| [v.float("x"), v.float("y")])
                            .unwrap_or([1.0, 1.0]),
                        offset: t
                            .get("m_Offset")
                            .map(|v| [v.float("x"), v.float("y")])
                            .unwrap_or([0.0, 0.0]),
                    },
                )
            })
            .collect();
        let mut floats: Vec<(String, f32)> = map_pairs(sp.and_then(|s| s.get("m_Floats")))
            .into_iter()
            .map(|(k, v)| (k, v.as_f64() as f32))
            .collect();
        floats.extend(
            map_pairs(sp.and_then(|s| s.get("m_Ints")))
                .into_iter()
                .map(|(k, v)| (k, v.as_f64() as f32)),
        );
        let colors = map_pairs(sp.and_then(|s| s.get("m_Colors")))
            .into_iter()
            .map(|(k, v)| (k, v.color()))
            .collect();
        Ok(MaterialData {
            name: m.string("m_Name").to_string(),
            shader: m.get("m_Shader").and_then(|p| ab.resolve(r.0, p)),
            keywords,
            render_queue: m.int("m_CustomRenderQueue"),
            textures,
            floats,
            colors,
            disabled_passes: m
                .array("disabledShaderPasses")
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect(),
        })
    }

    pub fn float(&self, name: &str) -> Option<f32> {
        self.floats.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }

    pub fn color(&self, name: &str) -> Option<[f32; 4]> {
        self.colors.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }

    pub fn queue(&self, shader: &ShaderDesc) -> i64 {
        if self.render_queue >= 0 {
            return self.render_queue;
        }
        // Unity serializes tag keys upper-case
        let tag = shader.subshaders.first().and_then(|(tags, _)| {
            tags.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("Queue"))
                .map(|(_, v)| v.clone())
        });
        parse_queue(tag.as_deref().unwrap_or("Geometry"))
    }
}

pub fn parse_queue(s: &str) -> i64 {
    let (name, delta) = match s.find(['+', '-']) {
        Some(i) => (
            &s[..i],
            s[i..].trim_start_matches('+').parse::<i64>().unwrap_or(0),
        ),
        None => (s, 0),
    };
    let base = match name.trim().to_ascii_lowercase().as_str() {
        "background" => 1000,
        "geometry" => 2000,
        "alphatest" => 2450,
        "geometrylast" => 2500,
        "transparent" => 3000,
        "overlay" => 4000,
        n => n.parse().unwrap_or(2000),
    };
    base + delta
}
