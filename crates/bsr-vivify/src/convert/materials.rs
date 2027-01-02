//! Unity's built-in forward renderer: passes without a LightMode or with Always / ForwardBase
//! draw, with the material's keywords plus DIRECTIONAL and LIGHTPROBE_SH; a GrabPass grabs before
//! the next drawn pass.
use super::builder::{push_unique, Builder, PendingPass};
use super::casters::{builtin_fallback_casts, BUILTIN_CASTER_PASS};
use super::passes::forward_drawn;
use super::texture_folds::MaterialTextures;
use crate::assets::ugui::{Stencil, STENCIL_PROPERTIES};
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
        // outside a canvas the global tests depth too: 4c645's 3D TMP text hides behind nearer opaques (inferred)
        if name == "unity_GUIZTestMode" {
            return f64::from(WORLD_CANVAS_ZTEST);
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

/// What a mod writes into a material before it draws: floats its shader has (Material.HasFloat),
/// the queue.
pub struct MaterialPatch {
    pub label: &'static str,
    pub floats: &'static [(&'static str, f32)],
    pub queue: i64,
}

/// A SpriteRenderer's property block: _MainTex, _RendererColor white, _Flip (1, 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct SpriteBlock {
    pub texture: Option<ObjRef>,
}

impl SpriteBlock {
    fn set_texture(&self, data: &mut MaterialData) {
        if let Some(t) = self.texture {
            match data.textures.iter_mut().find(|(n, _)| n == "_MainTex") {
                Some((_, b)) => b.texture = Some(t),
                None => data.textures.push((
                    "_MainTex".into(),
                    crate::assets::TextureBinding {
                        texture: Some(t),
                        scale: [1.0; 2],
                        offset: [0.0; 2],
                    },
                )),
            }
        }
    }

    fn apply(&self, data: &mut MaterialData) {
        self.set_texture(data);
        for (name, value) in [
            ("_RendererColor", [1.0; 4]),
            ("_Flip", [1.0, 1.0, 0.0, 0.0]),
        ] {
            match data.colors.iter_mut().find(|(n, _)| n == name) {
                Some(e) => e.1 = value,
                None => data.colors.push((name.into(), value)),
            }
        }
    }
}

/// What a Canvas draws a Graphic's material with: its mainTexture as _MainTex, StencilMaterial.Add's
/// stencil (kept out when the shader lacks a stencil property), ZTest [unity_GUIZTestMode].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct CanvasBlock {
    pub texture: Option<ObjRef>,
    pub stencil: Option<Stencil>,
}

impl CanvasBlock {
    /// false: the shader lacks a stencil property and the stencil is left out
    fn apply(&self, data: &mut MaterialData, has_property: &dyn Fn(&str) -> bool) -> bool {
        if self.texture.is_some() {
            SpriteBlock {
                texture: self.texture,
            }
            .set_texture(data);
        }
        set_float(data, "unity_GUIZTestMode", WORLD_CANVAS_ZTEST);
        let Some(s) = self.stencil.filter(|s| !s.keeps_material()) else {
            return true;
        };
        if !STENCIL_PROPERTIES.iter().all(|p| has_property(p)) {
            return false;
        }
        for (name, value) in s.floats() {
            set_float(data, name, value);
        }
        data.keywords.retain(|k| k != "UNITY_UI_ALPHACLIP");
        if s.alpha_clip() {
            data.keywords.push("UNITY_UI_ALPHACLIP".into());
        }
        true
    }
}

/// CompareFunction.LessEqual: a world-space canvas's (inferred)
const WORLD_CANVAS_ZTEST: f32 = 4.0;

fn set_float(data: &mut MaterialData, name: &str, value: f32) {
    match data.floats.iter_mut().find(|(n, _)| n == name) {
        Some(e) => e.1 = value,
        None => data.floats.push((name.to_owned(), value)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum MaterialBlock {
    Sprite(SpriteBlock),
    Canvas(CanvasBlock),
    ParticleSheet(ObjRef),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum MaterialVariant {
    Patched(&'static str),
    Block(MaterialBlock),
}

impl<'a> Builder<'a> {
    pub fn material(&mut self, r: ObjRef) -> Option<usize> {
        self.material_variant(r, None, None)
    }

    pub fn material_patched(&mut self, r: ObjRef, patch: Option<&MaterialPatch>) -> Option<usize> {
        self.material_variant(r, patch, None)
    }

    pub(super) fn sprite_material(&mut self, r: ObjRef, block: SpriteBlock) -> Option<usize> {
        self.material_variant(r, None, Some(MaterialBlock::Sprite(block)))
    }

    pub(super) fn canvas_material(&mut self, r: ObjRef, block: CanvasBlock) -> Option<usize> {
        self.material_variant(r, None, Some(MaterialBlock::Canvas(block)))
    }

    /// UVModule sprite mode: the first sprite's texture as the renderer's _MainTex.
    pub(super) fn particle_sheet_material(&mut self, r: ObjRef, texture: ObjRef) -> Option<usize> {
        self.material_variant(r, None, Some(MaterialBlock::ParticleSheet(texture)))
    }

    fn material_variant(
        &mut self,
        r: ObjRef,
        patch: Option<&MaterialPatch>,
        block: Option<MaterialBlock>,
    ) -> Option<usize> {
        let variant = match (patch, block) {
            (Some(p), _) => Some(MaterialVariant::Patched(p.label)),
            (None, Some(b)) => Some(MaterialVariant::Block(b)),
            (None, None) => None,
        };
        let cached = match variant {
            None => self.material_index.get(&r),
            Some(v) => self.patched_index.get(&(r, v)),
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
        let follows = match block {
            Some(MaterialBlock::Sprite(s)) => {
                s.apply(&mut data);
                Some(SPRITE_BLOCK_PROPERTIES)
            }
            Some(MaterialBlock::Canvas(c)) => {
                let has_property = |name: &str| {
                    win_shader
                        .as_ref()
                        .is_some_and(|s| s.desc.props.iter().any(|q| q.name == name))
                };
                let masked = c.stencil.is_some_and(|s| !s.keeps_material());
                if c.apply(&mut data, &has_property) {
                    // StencilMaterial.Add draws a masked graphic with `new Material(baseMat)`
                    (!masked).then_some(CANVAS_BLOCK_PROPERTIES)
                } else {
                    push_unique(
                        &mut self.out.log,
                        format!(
                            "canvas material {:?}: its shader has no stencil properties: drawn unmasked",
                            data.name
                        ),
                    );
                    Some(CANVAS_BLOCK_PROPERTIES)
                }
            }
            Some(MaterialBlock::ParticleSheet(texture)) => {
                SpriteBlock {
                    texture: Some(texture),
                }
                .set_texture(&mut data);
                Some(PARTICLE_SHEET_BLOCK_PROPERTIES)
            }
            None => None,
        };
        let shader = data.shader.zip(win_shader.as_ref()).map(|(sref, s)| {
            match self.shader_index.get(&sref) {
                Some(i) => *i,
                None => {
                    self.out.shaders.push(Shader {
                        name: s.desc.name.clone(),
                        props: s.desc.props.clone(),
                        load_order: self.win.load_order(sref),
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
            add: Vec::new(),
            cube_caster: None,
            vertex_lit: Vec::new(),
            game_keywords: Vec::new(),
            load_order: self.win.load_order(r),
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
                entry.game_keywords = pack::GAME_KEYWORDS
                    .iter()
                    .filter(|k| !win.desc.local_keywords.iter().any(|l| l == *k))
                    .filter(|k| self.soft_particles || **k != pack::SOFT_PARTICLES_KEYWORD)
                    .map(|k| k.to_string())
                    .collect();
                switchable.extend(entry.game_keywords.iter().cloned());
                switchable.sort();
                switchable.dedup();
                let mut caster_found = false;
                let mut add_found = false;
                let folds = MaterialTextures {
                    folds: self.texture_folds(r, &win.desc, &data.textures),
                    shapes: self.texture_shapes(r, &win.desc, &entry.textures),
                };
                let slots = self.pass_slots(sref, &win);
                for slot in &slots {
                    let (sref, win, pi, p) =
                        (slot.shader_ref, &slot.shader, slot.index, slot.pass());
                    let light_mode = slot.light_mode();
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
                            entry.cube_caster = self.builtin_cube_caster();
                        }
                        continue;
                    }
                    if p.kind == 0 && light_mode.eq_ignore_ascii_case("ForwardAdd") {
                        if !disabled && !add_found && !glsl_only {
                            add_found = true;
                            let mut add_switchable: Vec<String> =
                                self.switch_keywords.get(&r).cloned().unwrap_or_default();
                            add_switchable.extend(entry.game_keywords.iter().cloned());
                            add_switchable.sort();
                            add_switchable.dedup();
                            for kind in self.forward_adds.clone() {
                                let saved = (&data.keywords[..], &data.floats[..]);
                                if let Some(a) = self.forward_add_pass(
                                    slot,
                                    kind,
                                    saved,
                                    &add_switchable,
                                    &folds,
                                    &mut entry.switches,
                                ) {
                                    entry.add.push(a);
                                }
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
                        match self.dxbc_pass(sref, win, p, &data.keywords) {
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
                    if p.kind == 1 {
                        push_unique(
                            &mut self.out.log,
                            format!(
                                "{}: UsePass {:?} names no shader pass in the bundle",
                                win.desc.name, p.use_name
                            ),
                        );
                        continue;
                    }
                    if disabled || !forward_drawn(&light_mode, self.universal) {
                        continue;
                    }
                    let dxbc = if glsl_only {
                        Err("GLSL path requested".to_string())
                    } else {
                        self.dxbc_pass_folding(sref, win, p, &enabled, &folds)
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
                        win,
                        p,
                        program,
                        &data.keywords,
                        &["DIRECTIONAL", "LIGHTPROBE_SH"],
                        &switchable,
                        &folds,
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
                let has_caster_pass = slots.iter().any(|s| {
                    let p = s.pass();
                    (p.kind == 0 && s.light_mode().eq_ignore_ascii_case("ShadowCaster"))
                        || (p.kind == 1 && p.use_name.eq_ignore_ascii_case(BUILTIN_CASTER_PASS))
                });
                if opaque && !has_caster_pass && builtin_fallback_casts(&win.desc.fallback) && casts
                {
                    entry.caster = Some(self.builtin_caster());
                    entry.cube_caster = self.builtin_cube_caster();
                }
            }
        }
        self.out.materials.push(entry);
        let i = self.out.materials.len() - 1;
        match variant {
            None => self.material_index.insert(r, i),
            Some(v) => self.patched_index.insert((r, v), i),
        };
        if let Some(block) = follows {
            self.block_variants.push((i, r, block));
        }
        Some(i)
    }

    pub(super) fn resolve_follows(&mut self) {
        for &(variant, r, block) in &self.block_variants {
            if let Some(&material) = self.material_index.get(&r) {
                self.out.material_follows.push(pack::MaterialFollow {
                    variant,
                    material,
                    block: block.iter().map(|p| p.to_string()).collect(),
                });
            }
        }
    }
}

const SPRITE_BLOCK_PROPERTIES: &[&str] = &["_MainTex", "_RendererColor", "_Flip"];

const CANVAS_BLOCK_PROPERTIES: &[&str] = &["_MainTex", "unity_GUIZTestMode"];

const PARTICLE_SHEET_BLOCK_PROPERTIES: &[&str] = &["_MainTex"];
