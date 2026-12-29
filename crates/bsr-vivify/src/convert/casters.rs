use super::builder::{push_unique, Builder};
use super::materials::render_state;
use super::programs::ShaderPrograms;
use crate::pack::{AddLight, AddShadow, PassEntry, Program, RenderStateDesc};
use crate::{shader, ObjRef};

pub const BUILTIN_CASTER_PASS: &str = "Legacy Shaders/VertexLit/SHADOWCASTER";

pub const BUILTIN_CASTER_NAME: &str = "Legacy Shaders/VertexLit (ShadowCaster)";

/// Unity's built-in shaders with a ShadowCaster pass: the legacy lit ones (all ending in
/// VertexLit's) and Standard, not the transparent and particle ones.
pub(super) fn builtin_fallback_casts(fallback: &str) -> bool {
    let f = fallback.trim().to_ascii_lowercase();
    let f = f.strip_prefix("legacy shaders/").unwrap_or(&f);
    if f.starts_with("transparent/") || f.starts_with("particles/") {
        return false;
    }
    matches!(
        f,
        "vertexlit"
            | "diffuse"
            | "specular"
            | "bumped diffuse"
            | "bumped specular"
            | "parallax diffuse"
            | "parallax specular"
            | "self-illumin/diffuse"
            | "self-illumin/vertexlit"
            | "standard"
            | "standard (specular setup)"
            | "mobile/diffuse"
            | "mobile/vertexlit"
            | "mobile/bumped diffuse"
    )
}

/// Unity's built-in VertexLit ShadowCaster as the camera depth texture draws it (no shadow bias);
/// the vertex module, then after `// fragment` the pixel module.
pub const BUILTIN_CASTER_WGSL: &str = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;
struct PerDraw { o2w: mat4x4<f32> }
@group(0) @binding(3) var<uniform> per_draw: PerDraw;
struct PerFrame { vp: mat4x4<f32> }
@group(0) @binding(4) var<uniform> per_frame: PerFrame;
@vertex
fn main(@location(0) pos: vec3<f32>) -> @builtin(position) vec4<f32> {
    var p = per_frame.vp * (per_draw.o2w * vec4<f32>(pos, 1.0));
    p.y = -p.y * vivify_frame.y;
    return p;
}
// fragment
@fragment
fn main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}
";

impl<'a> Builder<'a> {
    /// Converted only when the engine draws casters: a program samples the camera's depth texture,
    /// or a light casts shadows.
    pub fn resolve_casters(&mut self) {
        let pending = std::mem::take(&mut self.caster_pending);
        let depth = self.out.programs.iter().any(|p| {
            p.reflection
                .textures
                .iter()
                .any(|t| t.name == "_CameraDepthTexture" || t.name == "_LastCameraDepthTexture")
        });
        let shadows = self.engine_switches.iter().any(|k| k == "SHADOWS_SCREEN");
        let local = self.forward_adds.iter().any(|a| a.1 != AddShadow::None);
        if !depth && !shadows && !local {
            return;
        }
        let cube = self.cube_shadows();
        for (mi, sref, pi, keywords, floats, light_mode) in pending {
            let Some(win) = self.windows_shader(sref) else {
                continue;
            };
            let Some(p) = win
                .desc
                .subshaders
                .first()
                .and_then(|(_, ps)| ps.get(pi))
                .cloned()
            else {
                continue;
            };
            let saved = (&keywords[..], &floats[..], light_mode.as_str());
            let caster = self.caster_pass(sref, &win, &p, pi, saved, "SHADOWS_DEPTH");
            let cube_caster = cube
                .then(|| self.caster_pass(sref, &win, &p, pi, saved, "SHADOWS_CUBE"))
                .flatten();
            if let Some(m) = self.out.materials.get_mut(mi) {
                m.caster = caster;
                m.cube_caster = cube_caster;
            }
        }
    }

    pub(super) fn cube_shadows(&self) -> bool {
        self.forward_adds
            .iter()
            .any(|&(l, s)| l == AddLight::Point && s != AddShadow::None)
    }

    fn caster_pass(
        &mut self,
        sref: ObjRef,
        win: &ShaderPrograms,
        p: &shader::PassDesc,
        pi: usize,
        (keywords, floats, light_mode): (&[String], &[(String, f32)], &str),
        shadow_keyword: &str,
    ) -> Option<PassEntry> {
        let mut enabled: Vec<String> = keywords.to_vec();
        enabled.push(shadow_keyword.into());
        let r = if self.shaders.as_deref() == Some("glsl") {
            self.glsl_pass(sref, pi, &enabled)
        } else {
            self.dxbc_pass(sref, win, p, &enabled)
        };
        match r {
            Ok((program, keywords)) => Some(PassEntry {
                program,
                state: render_state(&p.state, floats),
                light_mode: light_mode.to_string(),
                keywords,
                variants: Vec::new(),
            }),
            Err(why) => {
                push_unique(
                    &mut self.out.log,
                    format!(
                        "{} pass {pi} (ShadowCaster {shadow_keyword}): {why}; that variant casts nothing",
                        win.desc.name
                    ),
                );
                None
            }
        }
    }

    pub(super) fn builtin_caster(&mut self) -> PassEntry {
        let program = match self.builtin_caster {
            Some(p) => p,
            None => {
                let (vs, fs) = BUILTIN_CASTER_WGSL
                    .split_once("// fragment\n")
                    .expect("two modules");
                let vertex = self.writer.blob(vs.as_bytes());
                let fragment = self.writer.blob(fs.as_bytes());
                let mat = |name: &str| crate::pack::Member {
                    name: name.into(),
                    offset: 0,
                    kind: 'f',
                    components: 16,
                    count: 1,
                    stride: 0,
                };
                let reflection = crate::pack::Reflection {
                    blocks: vec![
                        crate::pack::Block {
                            name: "UnityPerDraw".into(),
                            binding: crate::shader::glsl::FIRST_UNITY_BLOCK_BINDING,
                            size: 64,
                            members: vec![mat("unity_ObjectToWorld")],
                            vertex: true,
                            fragment: false,
                        },
                        crate::pack::Block {
                            name: "UnityPerFrame".into(),
                            binding: crate::shader::glsl::FIRST_UNITY_BLOCK_BINDING + 1,
                            size: 64,
                            members: vec![mat("unity_MatrixVP")],
                            vertex: true,
                            fragment: false,
                        },
                    ],
                    inputs: vec![crate::pack::VertexInput {
                        name: "in_POSITION0".into(),
                        location: 0,
                        components: 3,
                        kind: 'f',
                    }],
                    outputs: vec![(0, 4)],
                    d3d: true,
                    ..Default::default()
                };
                self.out.programs.push(Program {
                    shader: BUILTIN_CASTER_NAME.into(),
                    vertex,
                    fragment,
                    compute: None,
                    reflection,
                });
                let p = self.out.programs.len() - 1;
                self.builtin_caster = Some(p);
                p
            }
        };
        let state = RenderStateDesc {
            blend: None,
            color_mask: 15,
            zwrite: true,
            ztest: 4,
            cull: 2,
            offset: (0.0, 0.0),
            stencil: None,
        };
        PassEntry {
            program,
            state,
            light_mode: "ShadowCaster".into(),
            keywords: vec!["SHADOWS_DEPTH".into()],
            variants: Vec::new(),
        }
    }

    /// Cubes in depth textures (inferred): a cube caster writes clip depth, the same program.
    pub(super) fn builtin_cube_caster(&mut self) -> Option<PassEntry> {
        if !self.cube_shadows() {
            return None;
        }
        let mut c = self.builtin_caster();
        c.keywords = vec!["SHADOWS_CUBE".into()];
        Some(c)
    }
}
