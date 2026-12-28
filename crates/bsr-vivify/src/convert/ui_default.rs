use super::builder::Builder;
use crate::assets::ugui::Stencil;
use crate::pack::{
    Block, MaterialEntry, Member, PassEntry, Program, PropDesc, Reflection, RenderStateDesc,
    Shader, StencilDesc, TextureBinding, TextureDimension, TextureSlot, VertexInput,
};
use crate::shader::glsl::{FIRST_TEXTURE_BINDING, FIRST_UNITY_BLOCK_BINDING};

pub const UI_DEFAULT_SHADER: &str = "UI/Default";

const UI_DEFAULT_MATERIAL: &str = "Default UI Material";

const ALPHA_CLIP: &str = "UNITY_UI_ALPHACLIP";

/// The game's (Unity 2022.3.33f1) UI/Default without UNITY_UI_CLIP_RECT, ported from its D3D11
/// programs; `_UIVertexColorAlwaysGammaSpace` linearises the vertex colour on the GPU.
const VERTEX_WGSL: &str = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;
struct VertexGlobals { r: array<vec4<f32>, 7> }
@group(0) @binding(3) var<uniform> globals: VertexGlobals;
struct PerDraw { object_to_world: mat4x4<f32> }
@group(0) @binding(4) var<uniform> per_draw: PerDraw;
struct PerFrame { view_proj: mat4x4<f32> }
@group(0) @binding(5) var<uniform> per_frame: PerFrame;
struct VertexOut {
    @builtin(position) pos: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec4<f32>,
}
fn gamma_to_linear(c: vec3<f32>) -> vec3<f32> {
    let high = c * (c * (c * 0.265885 + 0.736584) - 0.00980184) + 0.00319697;
    let low = c * 0.084971 - 0.000163029;
    return select(high, low, c < vec3<f32>(0.072549));
}
@vertex
fn main(@location(0) pos: vec3<f32>, @location(3) color: vec4<f32>, @location(4) uv: vec4<f32>) -> VertexOut {
    var out: VertexOut;
    var p = per_frame.view_proj * (per_draw.object_to_world * vec4<f32>(pos, 1.0));
    p.y = -p.y * vivify_frame.y;
    out.pos = p;
    var rgb = color.rgb;
    if bitcast<u32>(globals.r[6].z) != 0u {
        rgb = gamma_to_linear(rgb);
    }
    out.color = vec4<f32>(rgb, color.a) * globals.r[2];
    out.uv = vec4<f32>(uv.xy * globals.r[5].xy + globals.r[5].zw, 0.0, 0.0);
    return out;
}
";

const FRAGMENT_HEAD: &str = "struct FragmentGlobals { r: array<vec4<f32>, 4> }
@group(0) @binding(6) var<uniform> globals: FragmentGlobals;
@group(0) @binding(16) var main_tex: texture_2d<f32>;
@group(0) @binding(17) var main_sampler: sampler;
@fragment
fn main(@location(1) color: vec4<f32>, @location(2) uv: vec4<f32>) -> @location(0) vec4<f32> {
    let alpha = round(color.a * 255.0) * 0.003921569;
    let tex = textureSample(main_tex, main_sampler, uv.xy) + globals.r[3];
";

const FRAGMENT_CLIP: &str = "    if alpha * tex.a - 0.001 < 0.0 {
        discard;
    }
";

const FRAGMENT_TAIL: &str = "    let c = vec4<f32>(color.rgb, alpha) * tex;
    return vec4<f32>(c.rgb * c.a, c.a);
}
";

fn member(name: &str, offset: u32, kind: char, components: u32) -> Member {
    Member {
        name: name.into(),
        offset,
        kind,
        components,
        count: 1,
        stride: 0,
    }
}

fn block(name: &str, binding: u32, size: u32, members: Vec<Member>, vertex: bool) -> Block {
    Block {
        name: name.into(),
        binding,
        size,
        members,
        vertex,
        fragment: !vertex,
    }
}

fn reflection() -> Reflection {
    let first = FIRST_UNITY_BLOCK_BINDING;
    Reflection {
        blocks: vec![
            block(
                "$Globals",
                first,
                112,
                vec![
                    member("_Color", 32, 'f', 4),
                    member("_MainTex_ST", 80, 'f', 4),
                    member("_UIVertexColorAlwaysGammaSpace", 104, 'i', 1),
                ],
                true,
            ),
            block(
                "UnityPerDraw",
                first + 1,
                64,
                vec![member("unity_ObjectToWorld", 0, 'f', 16)],
                true,
            ),
            block(
                "UnityPerFrame",
                first + 2,
                64,
                vec![member("unity_MatrixVP", 0, 'f', 16)],
                true,
            ),
            block(
                "$Globals",
                first + 3,
                64,
                vec![member("_TextureSampleAdd", 48, 'f', 4)],
                false,
            ),
        ],
        textures: vec![TextureSlot {
            name: "_MainTex".into(),
            dim: TextureDimension::D2,
            shadow: false,
            texture_binding: FIRST_TEXTURE_BINDING,
            sampler_binding: FIRST_TEXTURE_BINDING + 1,
            kind: 'f',
            layers: Vec::new(),
        }],
        inputs: [
            ("in_POSITION0", 0, 3),
            ("in_COLOR0", 3, 4),
            ("in_TEXCOORD0", 4, 4),
        ]
        .into_iter()
        .map(|(name, location, components)| VertexInput {
            name: name.into(),
            location,
            components,
            kind: 'f',
        })
        .collect(),
        outputs: vec![(0, 4)],
        d3d: true,
        ..Default::default()
    }
}

/// Blend One OneMinusSrcAlpha, ColorMask [_ColorMask], ZWrite Off, ZTest [unity_GUIZTestMode]
/// (LEqual for a world-space canvas, inferred), Cull Off, Stencil Ref [_Stencil] Comp
/// [_StencilComp] Pass [_StencilOp].
fn render_state(stencil: Option<&Stencil>) -> RenderStateDesc {
    RenderStateDesc {
        blend: Some([1, 10, 1, 10, 0, 0]),
        color_mask: stencil.map_or(15, |s| s.color_mask),
        zwrite: false,
        ztest: 4,
        cull: 0,
        offset: (0.0, 0.0),
        stencil: stencil.map(|s| StencilDesc {
            reference: s.id,
            read_mask: s.read_mask,
            write_mask: s.write_mask,
            front: [s.comp, s.op, 0, 0],
            back: [s.comp, s.op, 0, 0],
        }),
    }
}

fn props() -> Vec<PropDesc> {
    vec![
        PropDesc {
            name: "_MainTex".into(),
            kind: 4,
            default: [0.0; 4],
            default_texture: "white".into(),
            tex_dim: 2,
            flags: 0,
        },
        PropDesc {
            name: "_Color".into(),
            kind: 0,
            default: [1.0; 4],
            default_texture: String::new(),
            tex_dim: 0,
            flags: 0,
        },
    ]
}

impl Builder<'_> {
    fn ui_default_program(&mut self, alpha_clip: bool) -> usize {
        if let Some(p) = self.ui_default_programs[alpha_clip as usize] {
            return p;
        }
        let fragment = [
            FRAGMENT_HEAD,
            if alpha_clip { FRAGMENT_CLIP } else { "" },
            FRAGMENT_TAIL,
        ]
        .concat();
        let program = Program {
            shader: UI_DEFAULT_SHADER.into(),
            vertex: self.writer.blob(VERTEX_WGSL.as_bytes()),
            fragment: self.writer.blob(fragment.as_bytes()),
            compute: None,
            reflection: reflection(),
        };
        self.out.programs.push(program);
        let p = self.out.programs.len() - 1;
        self.ui_default_programs[alpha_clip as usize] = Some(p);
        p
    }

    fn ui_default_shader(&mut self) -> usize {
        if let Some(i) = self
            .out
            .shaders
            .iter()
            .position(|s| s.name == UI_DEFAULT_SHADER)
        {
            return i;
        }
        self.out.shaders.push(Shader {
            name: UI_DEFAULT_SHADER.into(),
            props: props(),
            load_order: 0,
        });
        self.out.shaders.len() - 1
    }

    /// Canvas.GetDefaultCanvasMaterial drawing `texture` (the Graphic's mainTexture) through
    /// StencilMaterial.Add's `stencil`.
    pub(super) fn ui_default_material(
        &mut self,
        texture: Option<usize>,
        stencil: Option<Stencil>,
    ) -> usize {
        let stencil = stencil.filter(|s| !s.keeps_material());
        if let Some(&m) = self.ui_default_materials.get(&(texture, stencil)) {
            return m;
        }
        let alpha_clip = stencil.is_some_and(|s| s.alpha_clip());
        let program = self.ui_default_program(alpha_clip);
        let shader = self.ui_default_shader();
        let keywords: Vec<String> = alpha_clip
            .then(|| ALPHA_CLIP.to_string())
            .into_iter()
            .collect();
        let mut floats: Vec<(String, f32)> = stencil
            .iter()
            .flat_map(|s| s.floats())
            .map(|(n, v)| (n.to_string(), v))
            .collect();
        floats.push(("_UIVertexColorAlwaysGammaSpace".into(), 0.0));
        self.out.materials.push(MaterialEntry {
            name: UI_DEFAULT_MATERIAL.into(),
            shader: Some(shader),
            queue: 3000,
            passes: vec![PassEntry {
                program,
                state: render_state(stencil.as_ref()),
                light_mode: String::new(),
                keywords: keywords.clone(),
                variants: Vec::new(),
            }],
            textures: vec![TextureBinding {
                name: "_MainTex".into(),
                texture,
                scale: [1.0; 2],
                offset: [0.0; 2],
            }],
            floats,
            colors: vec![
                ("_Color".into(), [1.0; 4]),
                ("_TextureSampleAdd".into(), [0.0; 4]),
            ],
            keywords,
            problem: None,
            grabs: Vec::new(),
            caster: None,
            switches: Vec::new(),
            add: Vec::new(),
            cube_caster: None,
            vertex_lit: Vec::new(),
            game_keywords: Vec::new(),
            load_order: 0,
        });
        let m = self.out.materials.len() - 1;
        self.ui_default_materials.insert((texture, stencil), m);
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_port_validates() {
        for clip in [false, true] {
            let fragment = [
                FRAGMENT_HEAD,
                if clip { FRAGMENT_CLIP } else { "" },
                FRAGMENT_TAIL,
            ]
            .concat();
            for source in [VERTEX_WGSL, fragment.as_str()] {
                crate::shader::dxbc::validate(source).unwrap();
            }
        }
    }

    #[test]
    fn a_mask_write_passes_always_and_writes_no_colour() {
        let (mask, _) = Stencil::mask(0, false).unwrap();
        let s = render_state(Some(&mask));
        assert_eq!(s.color_mask, 0);
        let st = s.stencil.unwrap();
        assert_eq!(
            (st.reference, st.front, st.write_mask),
            (1, [8, 2, 0, 0], 255)
        );
        assert_eq!(render_state(None).stencil, None);
    }
}
