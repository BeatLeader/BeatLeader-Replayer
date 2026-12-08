use super::super::{NodeRef, Trs, GEOMETRY_INSTANCE};
use super::plan::Plan;
use super::{EnvObject, GAME_CORE};
use serde_json::Value;

/// A GeometryFactory object: the engine builds the primitive with its material.
#[derive(Clone, Debug)]
pub struct Geometry {
    pub shape: String,
    pub material: Value,
    pub material_index: usize,
    pub collision: bool,
    /// Its TransformData (absolute, v2 positions already × 0.6).
    pub transform: Trs,
    pub tracks: Vec<String>,
    pub active: bool,
    pub light_type: Option<i32>,
    pub light_id: Option<i32>,
    pub tube_alpha_mul: Option<f32>,
    pub tube_fog_mul: Option<f32>,
}

/// Chroma ShaderType in declaration order.
pub(crate) const SHADER_TYPES: [&str; 11] = [
    "Standard",
    "OpaqueLight",
    "TransparentLight",
    "BaseWater",
    "BillieWater",
    "BTSPillar",
    "InterscopeConcrete",
    "InterscopeCar",
    "Obstacle",
    "WaterfallMirror",
    "Glowing",
];

/// Chroma GeometryType in declaration order.
pub const GEOMETRY_TYPES: [&str; 7] = [
    "Sphere", "Capsule", "Cylinder", "Cube", "Plane", "Quad", "Triangle",
];

/// CustomData.GetStringToEnum: Enum.Parse (case-sensitive) of the trimmed string
pub(crate) fn parse_enum(names: &[&str], v: &Value) -> Option<usize> {
    let s = v.as_str()?.trim();
    if let Some(i) = names.iter().position(|n| *n == s) {
        return Some(i);
    }
    let n: i64 = s.parse().ok()?;
    (0..names.len() as i64).contains(&n).then_some(n as usize)
}

pub fn is_light_shader(shader: &str) -> bool {
    matches!(shader, "OpaqueLight" | "TransparentLight" | "BillieWater")
}

/// A Chroma material (MaterialsManager.CreateMaterialInfo)
#[derive(Clone, Debug, PartialEq)]
pub struct GeometryMaterial {
    /// The ShaderType preset name.
    pub shader: String,
    /// Material.color (C# gamma rgba); None keeps the preset material's.
    pub color: Option<[f32; 4]>,
    pub keywords: Option<Vec<String>>,
    /// MaterialColorAnimator's tracks.
    pub tracks: Vec<String>,
    pub glowing: bool,
    pub name: Option<String>,
}

impl GeometryMaterial {
    /// CreateMaterialInfo; Err where it throws
    pub fn parse(d: &Value, v2: bool, name: Option<String>) -> Result<GeometryMaterial, String> {
        if !d.is_object() {
            return Err(format!("material {name:?} is not an object"));
        }
        let k = |a: &'static str, b: &'static str| &d[if v2 { a } else { b }];
        let shader = parse_enum(&SHADER_TYPES, k("_shader", "shader"))
            .ok_or_else(|| format!("material {name:?}: shader {}", k("_shader", "shader")))?;
        let shader = SHADER_TYPES[shader];
        if shader == "Obstacle" {
            return Err(format!(
                "material {name:?}: Obstacle has no environment material"
            ));
        }
        let kw = k("_shaderKeywords", "shaderKeywords");
        let keywords = match kw {
            Value::Null => None,
            Value::Array(a) => Some(
                a.iter()
                    .map(|x| {
                        x.as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| format!("material {name:?}: keyword {x}"))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            _ => return Err(format!("material {name:?}: shaderKeywords {kw}")),
        };
        let mut color = crate::heck::color_of(k("_color", "color")).map(|c| c.to_array());
        let glowing = matches!(shader, "Standard" | "BTSPillar")
            && keywords.as_ref().is_some_and(|k| k.is_empty());
        if glowing {
            color = color.map(|c| [c[0], c[1], c[2], 0.0]);
        }
        Ok(GeometryMaterial {
            shader: shader.to_owned(),
            color,
            keywords,
            tracks: crate::heck::track_names(k("_track", "track")),
            glowing,
            name,
        })
    }
}

/// A geometry object joins Chroma's GameObject list as the GameCore root `name`.
pub(super) fn add_geometry(
    out: &mut Plan,
    objs: &mut Vec<EnvObject>,
    core_roots: &mut u32,
    g: Geometry,
    name: &str,
) {
    objs.push(EnvObject {
        id: format!("{GAME_CORE}.[{}]{name}", *core_roots),
        node: NodeRef {
            instance: GEOMETRY_INSTANCE,
            node: out.geometry.len() as u32,
        },
    });
    *core_roots += 1;
    out.geometry.push(g);
}
