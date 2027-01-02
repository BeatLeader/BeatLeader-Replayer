use std::rc::Rc;

use super::builder::{push_unique, Builder};
use super::materials::render_state;
use super::programs::ShaderPrograms;
use super::texture_folds::MaterialTextures;
use crate::pack::{add_keywords, AddLight, AddShadow, ForwardAdd, PassEntry};
use crate::{shader, ObjRef};

pub(super) struct PassSlot {
    pub shader_ref: ObjRef,
    pub shader: Rc<ShaderPrograms>,
    pub index: usize,
}

impl PassSlot {
    pub fn pass(&self) -> &shader::PassDesc {
        &self.shader.desc.subshaders[0].1[self.index]
    }

    pub fn light_mode(&self) -> String {
        // Unity serializes tag keys upper-case
        self.pass()
            .tags
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("LightMode"))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }
}

/// Unity's forward loop also draws ForwardAdd and Vertex passes, never any other LightMode; the
/// universal pipeline's draws its own.
pub(super) fn forward_drawn(light_mode: &str, universal: bool) -> bool {
    let drawn: &[&str] = if universal {
        &["SRPDefaultUnlit", "UniversalForward", "UniversalForwardOnly"]
    } else {
        &["Always", "ForwardBase"]
    };
    light_mode.is_empty() || drawn.iter().any(|m| m.eq_ignore_ascii_case(light_mode))
}

const MAX_USE_PASS_DEPTH: usize = 8;

impl<'a> Builder<'a> {
    /// A UsePass not found among the shader's dependencies stays a slot of its own.
    pub(super) fn pass_slots(&mut self, sref: ObjRef, win: &Rc<ShaderPrograms>) -> Vec<PassSlot> {
        let mut slots = Vec::new();
        self.push_slots(sref, win, None, 0, &mut slots);
        slots
    }

    fn push_slots(
        &mut self,
        sref: ObjRef,
        win: &Rc<ShaderPrograms>,
        only_named: Option<&str>,
        depth: usize,
        slots: &mut Vec<PassSlot>,
    ) {
        let Some((_, passes)) = win.desc.subshaders.first() else {
            return;
        };
        for (index, p) in passes.iter().enumerate() {
            if only_named.is_some_and(|n| !p.name.eq_ignore_ascii_case(n)) {
                continue;
            }
            let target = (p.kind == 1 && depth < MAX_USE_PASS_DEPTH)
                .then(|| self.use_pass_shader(win, &p.use_name))
                .flatten();
            match target {
                Some((tref, target, pass_name)) => {
                    self.push_slots(tref, &target, Some(&pass_name), depth + 1, slots)
                }
                None => slots.push(PassSlot {
                    shader_ref: sref,
                    shader: win.clone(),
                    index,
                }),
            }
        }
    }

    /// UsePass "Shader/PASS": the dependency of that name, and the pass name.
    fn use_pass_shader(
        &mut self,
        win: &ShaderPrograms,
        use_name: &str,
    ) -> Option<(ObjRef, Rc<ShaderPrograms>, String)> {
        let (shader_name, pass_name) = use_name.rsplit_once('/')?;
        win.dependencies.iter().find_map(|&d| {
            let s = self.windows_shader(d)?;
            let named = s.desc.name.eq_ignore_ascii_case(shader_name)
                && s.desc.subshaders.first().is_some_and(|(_, ps)| {
                    ps.iter().any(|p| p.name.eq_ignore_ascii_case(pass_name))
                });
            named.then(|| (d, s, pass_name.to_string()))
        })
    }

    pub(super) fn forward_add_pass(
        &mut self,
        slot: &PassSlot,
        (light, shadow): (AddLight, AddShadow),
        (saved, floats): (&[String], &[(String, f32)]),
        switchable: &[String],
        textures: &MaterialTextures,
        switches: &mut Vec<String>,
    ) -> Option<ForwardAdd> {
        let p = slot.pass();
        let fixed = add_keywords(light, shadow);
        let mut kw = saved.to_vec();
        kw.extend(fixed.iter().map(|k| k.to_string()));
        match self.dxbc_pass_folding(slot.shader_ref, &slot.shader, p, &kw, textures) {
            Ok((program, keywords)) => {
                let variants = self.pass_variants(
                    slot.shader_ref,
                    &slot.shader,
                    p,
                    program,
                    saved,
                    &fixed,
                    switchable,
                    textures,
                    switches,
                );
                Some(ForwardAdd {
                    light,
                    shadow,
                    pass: PassEntry {
                        program,
                        state: render_state(&p.state, floats),
                        light_mode: slot.light_mode(),
                        keywords,
                        variants,
                    },
                })
            }
            Err(why) => {
                push_unique(
                    &mut self.out.log,
                    format!(
                        "{} pass {} (ForwardAdd {}): {why}; those lights draw nothing on it",
                        slot.shader.desc.name,
                        slot.index,
                        fixed.join(" ")
                    ),
                );
                None
            }
        }
    }
}
