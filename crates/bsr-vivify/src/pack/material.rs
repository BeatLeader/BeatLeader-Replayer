use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shader {
    pub name: String,
    pub props: Vec<PropDesc>,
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
    pub floats: Vec<(String, f32)>,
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
    /// the ForwardAdd POINT variant: drawn additively once per per-pixel point light reaching the
    /// renderer
    #[serde(default)]
    pub add: Option<PassEntry>,
    /// drawn only by cameras on the legacy VertexLit path ([`Camera::rendering_path`] 0)
    #[serde(default)]
    pub vertex_lit: Vec<PassEntry>,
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
}
