//! Unity's built-in forward renderer: passes without a LightMode or with Always / ForwardBase /
//! SRPDefaultUnlit draw, with the material's keywords plus DIRECTIONAL and LIGHTPROBE_SH; a
//! GrabPass grabs before the next drawn pass.
use super::builder::{push_unique, Builder, PendingPass};
use super::casters::{builtin_fallback_casts, BUILTIN_CASTER_PASS};
use crate::assets::MaterialData;
use crate::pack::{MaterialEntry, PassEntry, RenderStateDesc, Shader, TextureBinding};
use crate::{pack, ObjRef, Value};

/// ShaderLab state values may name a material float (`ZWrite [_ZWrite]`).
fn state_value(state: &Value, field: &str, floats: &[(String, f32)]) -> f64 {
    let Some(v) = state.get(field) else {
        return 0.0;
    };
    let name = v.string("name");
    if !name.is_empty() && name != "<noninit>" {
        if let Some((_, f)) = floats.iter().find(|(n, _)| n == name) {
            return *f as f64;
        }
    }
    v.get("val").map(|x| x.as_f64()).unwrap_or(0.0)
}

pub(super) fn render_state(state: &Value, floats: &[(String, f32)]) -> RenderStateDesc {
    let rt = state.get("rtBlend0").cloned().unwrap_or(Value::Obj(vec![]));
    let b = |f: &str| state_value(&rt, f, floats) as i64;
    let (src, dst, srca, dsta, op, opa) = (
        b("srcBlend"),
        b("destBlend"),
        b("srcBlendAlpha"),
        b("destBlendAlpha"),
        b("blendOp"),
        b("blendOpAlpha"),
    );
    let blend = if src == 1 && dst == 0 && srca == 1 && dsta == 0 && op == 0 && opa == 0 {
        None
    } else {
        Some([src, dst, srca, dsta, op, opa])
    };
    RenderStateDesc {
        blend,
        color_mask: b("colMask"),
        zwrite: state_value(state, "zWrite", floats) != 0.0,
        ztest: state_value(state, "zTest", floats) as i64,
        cull: state_value(state, "culling", floats) as i64,
        offset: (
            state_value(state, "offsetFactor", floats) as f32,
            state_value(state, "offsetUnits", floats) as f32,
        ),
        stencil: stencil_state(state, floats),
    }
}

/// Unity serializes an unwritten face's op as Always / Keep: that face takes `stencilOp`.
pub(super) fn stencil_state(
    state: &Value,
    floats: &[(String, f32)],
) -> Option<crate::pack::StencilDesc> {
    const UNSET: [i64; 4] = [8, 0, 0, 0];
    let op = |name: &str| -> [i64; 4] {
        let Some(o) = state.get(name) else {
            return UNSET;
        };
        let mut v = [
            state_value(o, "comp", floats) as i64,
            state_value(o, "pass", floats) as i64,
            state_value(o, "fail", floats) as i64,
            state_value(o, "zFail", floats) as i64,
        ];
        // CompareFunction.Disabled: no test
        if v[0] == 0 {
            v[0] = 8;
        }
        v
    };
    let generic = op("stencilOp");
    let face = |f: [i64; 4]| if f == UNSET { generic } else { f };
    let (front, back) = (face(op("stencilOpFront")), face(op("stencilOpBack")));
    if front == UNSET && back == UNSET {
        return None;
    }
    Some(crate::pack::StencilDesc {
        reference: state_value(state, "stencilRef", floats) as i64,
        read_mask: state.get("stencilReadMask").map_or(255, |_| {
            state_value(state, "stencilReadMask", floats) as i64
        }),
        write_mask: state.get("stencilWriteMask").map_or(255, |_| {
            state_value(state, "stencilWriteMask", floats) as i64
        }),
        front,
        back,
    })
}

const SKIPPED_LIGHT_MODES: &[&str] = &[
    "ShadowCaster",
    "ForwardAdd",
    "Meta",
    "Deferred",
    "PrePassBase",
    "PrePassFinal",
    "Vertex",
    "VertexLM",
    "VertexLMRGBM",
    "MotionVectors",
    "DepthOnly",
    "DepthNormals",
    "ShadowCollector",
];

/// What a mod writes into a material before it draws: floats its shader has (Material.HasFloat),
/// the queue.
pub struct MaterialPatch {
    pub label: &'static str,
    pub floats: &'static [(&'static str, f32)],
    pub queue: i64,
}

impl<'a> Builder<'a> {
    pub fn material(&mut self, r: ObjRef) -> Option<usize> {
        self.material_patched(r, None)
    }

    pub fn material_patched(&mut self, r: ObjRef, patch: Option<&MaterialPatch>) -> Option<usize> {
        let cached = match patch {
            None => self.material_index.get(&r),
            Some(p) => self.patched_index.get(&(r, p.label)),
        };
        if let Some(i) = cached {
            return Some(*i);
        }
        let mut data = match MaterialData::load(self.win, r) {
            Ok(d) => d,
            Err(e) => {
                self.out.log.push(format!("material {r:?}: {e}"));
                return None;
            }
        };
        self.out.stats.materials += 1;
        let win_shader = data.shader.and_then(|s| self.windows_shader(s));
        if let Some(p) = patch {
            for &(name, value) in p.floats {
                if !win_shader.as_ref().is_some_and(|s| {
                    s.desc
                        .props
                        .iter()
                        .any(|q| q.name == name && matches!(q.kind, 2 | 3))
                }) {
                    continue;
                }
                match data.floats.iter_mut().find(|(n, _)| n == name) {
                    Some(e) => e.1 = value,
                    None => data.floats.push((name.to_owned(), value)),
                }
            }
            data.render_queue = p.queue;
        }
        let shader = data.shader.zip(win_shader.as_ref()).map(|(sref, s)| {
            match self.shader_index.get(&sref) {
                Some(i) => *i,
                None => {
                    self.out.shaders.push(Shader {
                        name: s.desc.name.clone(),
                        props: s.desc.props.clone(),
                    });
                    let i = self.out.shaders.len() - 1;
                    self.shader_index.insert(sref, i);
                    i
                }
            }
        });
        let mut entry = MaterialEntry {
            name: data.name.clone(),
            shader,
            queue: win_shader
                .as_ref()
                .map(|s| data.queue(&s.desc))
                .unwrap_or(2000),
            passes: Vec::new(),
            textures: Vec::new(),
            floats: data.floats.clone(),
            colors: data.colors.clone(),
            keywords: data.keywords.clone(),
            problem: None,
            grabs: Vec::new(),
            caster: None,
            switches: Vec::new(),
            add: None,
            vertex_lit: Vec::new(),
        };
        // the camera depth texture draws the opaque queues' ShadowCaster passes
        let opaque = entry.queue <= 2500;
        for (name, env) in data.textures.clone() {
            let t = env.texture.and_then(|t| self.texture(t));
            entry.textures.push(TextureBinding {
                name,
                texture: t,
                scale: env.scale,
                offset: env.offset,
            });
        }
        match data.shader.zip(win_shader) {
            None => entry.problem = Some("no shader".into()),
            Some((sref, win)) => {
                let mut enabled: Vec<String> = data.keywords.clone();
                enabled.push("DIRECTIONAL".into());
                enabled.push("LIGHTPROBE_SH".into());
                let glsl_only = self.shaders.as_deref() == Some("glsl");
                let dxbc_only = self.shaders.as_deref() == Some("dxbc");
                let casts = !data
                    .disabled_passes
                    .iter()
                    .any(|d| d.eq_ignore_ascii_case("ShadowCaster"));
                let mut switchable: Vec<String> =
                    self.switch_keywords.get(&r).cloned().unwrap_or_default();
                switchable.extend(self.engine_switches.iter().cloned());
                switchable.sort();
                switchable.dedup();
                let mut caster_found = false;
                if let Some((_, passes)) = win.desc.subshaders.first() {
                    for (pi, p) in passes.iter().enumerate() {
                        // Unity serializes tag keys upper-case
                        let light_mode = p
                            .tags
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case("LightMode"))
                            .map(|(_, v)| v.clone())
                            .unwrap_or_default();
                        if p.kind == 2 {
                            entry.grabs.push(pack::GrabPass {
                                before: entry.passes.len(),
                                name: p.texture_name.clone(),
                            });
                            continue;
                        }
                        let disabled = data
                            .disabled_passes
                            .iter()
                            .any(|d| d.eq_ignore_ascii_case(&light_mode));
                        if p.kind == 0 && light_mode.eq_ignore_ascii_case("ShadowCaster") {
                            if opaque && !disabled && !caster_found {
                                caster_found = true;
                                self.caster_pending.push((
                                    self.out.materials.len(),
                                    sref,
                                    pi,
                                    data.keywords.clone(),
                                    data.floats.clone(),
                                    light_mode.clone(),
                                ));
                            }
                            continue;
                        }
                        if p.kind == 1 && p.use_name.eq_ignore_ascii_case(BUILTIN_CASTER_PASS) {
                            if opaque && !caster_found && casts {
                                caster_found = true;
                                entry.caster = Some(self.builtin_caster());
                            }
                            continue;
                        }
                        if p.kind == 0 && light_mode.eq_ignore_ascii_case("ForwardAdd") {
                            if self.pixel_lights && !disabled && entry.add.is_none() && !glsl_only {
                                let mut kw = data.keywords.clone();
                                kw.push("POINT".into());
                                match self.dxbc_pass(sref, &win, p, &kw) {
                                    Ok((program, keywords)) => entry.add = Some(PassEntry { program, state: render_state(&p.state, &data.floats), light_mode: light_mode.clone(), keywords, variants: Vec::new() }),
                                    Err(why) => push_unique(&mut self.out.log, format!("{} pass {pi} (ForwardAdd POINT): {why}; no per-pixel point lights on it", win.desc.name)),
                                }
                            }
                            continue;
                        }
                        // drawn only by cameras rendering with the legacy VertexLit path
                        if p.kind == 0
                            && light_mode.eq_ignore_ascii_case("Vertex")
                            && !glsl_only
                            && !disabled
                        {
                            match self.dxbc_pass(sref, &win, p, &data.keywords) {
                                Ok((program, keywords)) => entry.vertex_lit.push(PassEntry {
                                    program,
                                    state: render_state(&p.state, &data.floats),
                                    light_mode: light_mode.clone(),
                                    keywords,
                                    variants: Vec::new(),
                                }),
                                Err(why) => push_unique(
                                    &mut self.out.log,
                                    format!(
                                        "{} pass {pi} (Vertex, for VertexLit cameras): {why}",
                                        win.desc.name
                                    ),
                                ),
                            }
                            continue;
                        }
                        if disabled
                            || SKIPPED_LIGHT_MODES
                                .iter()
                                .any(|m| m.eq_ignore_ascii_case(&light_mode))
                        {
                            continue;
                        }
                        if p.kind == 1 {
                            let pass_name = p.use_name.rsplit('/').next().unwrap_or("");
                            if !SKIPPED_LIGHT_MODES
                                .iter()
                                .any(|m| m.eq_ignore_ascii_case(pass_name))
                            {
                                push_unique(
                                    &mut self.out.log,
                                    format!(
                                        "{}: UsePass {:?} not followed",
                                        win.desc.name, p.use_name
                                    ),
                                );
                            }
                            continue;
                        }
                        let dxbc = if glsl_only {
                            Err("GLSL path requested".to_string())
                        } else {
                            self.dxbc_pass(sref, &win, p, &enabled)
                        };
                        let program = match dxbc {
                            Ok(x) => Some(x),
                            Err(why) if dxbc_only || why.contains("(WebGPU has none)") => {
                                entry.problem = Some(format!("pass {pi}: {why}"));
                                self.note_failure(&win.desc.name, pi, &why);
                                None
                            }
                            Err(why) if self.defer_glsl => {
                                self.pending.push(PendingPass {
                                    material: self.out.materials.len(),
                                    at: entry.passes.len(),
                                    grabs_at: entry.grabs.len(),
                                    shader_ref: sref,
                                    shader: win.desc.name.clone(),
                                    pass: pi,
                                    enabled: enabled.clone(),
                                    state: render_state(&p.state, &data.floats),
                                    light_mode: light_mode.clone(),
                                    why,
                                });
                                None
                            }
                            Err(why) => match self.glsl_pass(sref, pi, &enabled) {
                                Ok(x) => {
                                    if !glsl_only {
                                        push_unique(
                                            &mut self.out.stats.glsl_fallbacks,
                                            format!("{} pass {pi}: {why}", win.desc.name),
                                        );
                                    }
                                    Some(x)
                                }
                                Err(glsl_why) => {
                                    let both = if glsl_only {
                                        glsl_why
                                    } else {
                                        format!("DXBC: {why}; GLSL: {glsl_why}")
                                    };
                                    self.note_failure(&win.desc.name, pi, &both);
                                    entry.problem = Some(format!("pass {pi}: {both}"));
                                    None
                                }
                            },
                        };
                        let Some((program, keywords)) = program else {
                            continue;
                        };
                        let variants = self.pass_variants(
                            sref,
                            &win,
                            p,
                            program,
                            &data.keywords,
                            &switchable,
                            &mut entry.switches,
                        );
                        entry.passes.push(PassEntry {
                            program,
                            state: render_state(&p.state, &data.floats),
                            light_mode,
                            keywords,
                            variants,
                        });
                    }
                    // no ShadowCaster pass of its own: Unity takes the Fallback shader's
                    let has_caster_pass = passes.iter().any(|p| {
                        (p.kind == 0
                            && p.tags.iter().any(|(k, v)| {
                                k.eq_ignore_ascii_case("LightMode")
                                    && v.eq_ignore_ascii_case("ShadowCaster")
                            }))
                            || (p.kind == 1 && p.use_name.eq_ignore_ascii_case(BUILTIN_CASTER_PASS))
                    });
                    if opaque
                        && !has_caster_pass
                        && builtin_fallback_casts(&win.desc.fallback)
                        && casts
                    {
                        entry.caster = Some(self.builtin_caster());
                    }
                }
            }
        }
        self.out.materials.push(entry);
        let i = self.out.materials.len() - 1;
        match patch {
            None => self.material_index.insert(r, i),
            Some(p) => self.patched_index.insert((r, p.label), i),
        };
        Some(i)
    }
}
