use std::collections::BTreeMap;

use super::analyze::StageInfo;
use super::geometry::GEOMETRY_VERTEX_BINDING;
use super::params::Params;
use super::validate;
use crate::pack::{
    Block, GeometryProgram, Reflection, SamplerSlot, TextureDimension, TextureSlot, VertexInput,
};
use crate::shader::glsl::{ConvertError, FIRST_TEXTURE_BINDING, FIRST_UNITY_BLOCK_BINDING};

#[derive(Default)]
pub(super) struct ProgramBindings {
    /// a named constant buffer is one block across the stages, each stage's $Globals its own
    pub(super) blocks: Vec<(String, Block)>,
    pub(super) textures: Vec<TextureSlot>,
    pub(super) samplers: Vec<SamplerSlot>,
}

pub(super) fn kind_ty(k: char) -> &'static str {
    match k {
        'i' => "i32",
        'u' => "u32",
        _ => "f32",
    }
}

pub(super) fn dim_of(d: u32) -> Result<TextureDimension, String> {
    Ok(match d {
        3 | 4 => TextureDimension::D2,
        5 => TextureDimension::D3,
        6 => TextureDimension::Cube,
        8 => TextureDimension::D2Array,
        10 => TextureDimension::CubeArray,
        d => return Err(format!("texture dimension {d}")),
    })
}

fn unity_dim(d: i64) -> Result<TextureDimension, String> {
    Ok(match d {
        2 => TextureDimension::D2,
        3 => TextureDimension::D3,
        4 => TextureDimension::Cube,
        5 => TextureDimension::D2Array,
        6 => TextureDimension::CubeArray,
        d => return Err(format!("Unity texture dimension {d}")),
    })
}

/// HLSL `SAMPLE_TEXTURE2D(_Other, sampler_MainTex, uv)`: `s#` is `_MainTex`'s sampler state even
/// where `_MainTex` itself is not read, so its slot is bound for the sampler.
pub(super) fn texture_slots(
    s: &StageInfo,
    p: &Params,
    plan: &mut ProgramBindings,
) -> Result<(), String> {
    for t in &p.textures {
        let declared = s.textures.get(&t.slot);
        let sampler_used = t.sampler.is_some_and(|sm| s.samplers.contains_key(&sm));
        if (declared.is_none() && !sampler_used) || plan.textures.iter().any(|x| x.name == t.name) {
            continue;
        }
        let n = plan.textures.len() as u32;
        plan.textures.push(TextureSlot {
            name: t.name.clone(),
            dim: unity_dim(t.dim)?,
            // a comparison sampler is bound with a depth texture (the engine's shadow slots)
            shadow: match declared {
                Some(_) => s.compared.contains(&t.slot),
                None => t
                    .sampler
                    .and_then(|sm| s.samplers.get(&sm))
                    .copied()
                    .unwrap_or(false),
            },
            texture_binding: FIRST_TEXTURE_BINDING + 2 * n,
            sampler_binding: FIRST_TEXTURE_BINDING + 2 * n + 1,
            kind: declared.map_or('f', |d| d.kind),
        });
    }
    Ok(())
}

/// WebGPU's default per-stage limits (every binding is visible to every stage)
const MAX_UNIFORM_BUFFERS: usize = 12;

const MAX_TEXTURES: usize = 16;

const MAX_SAMPLERS: usize = 16;

pub(super) fn err(stage: &'static str) -> impl Fn(String) -> ConvertError {
    move |message| ConvertError {
        stage,
        message,
        source: String::new(),
    }
}

pub(super) fn validated(stage: &'static str, wgsl: &str) -> Result<(), ConvertError> {
    validate(wgsl).map_err(|message| ConvertError {
        stage,
        message,
        source: wgsl.to_string(),
    })
}

pub(super) fn no_buffers(stages: &[(&Params, &'static str)]) -> Result<(), ConvertError> {
    match stages.iter().find(|(p, _)| p.buffers > 0) {
        Some(&(_, st)) => Err(err(st)("structured buffers / UAVs".into())),
        None => Ok(()),
    }
}

pub(super) type BindingStage<'a> = (usize, &'a StageInfo, &'a Params, &'static str);

pub(super) fn plan_bindings(
    stages: &[BindingStage],
    storage: bool,
) -> Result<(ProgramBindings, [BTreeMap<u32, String>; 5]), ConvertError> {
    let mut plan = ProgramBindings::default();
    let mut keys: [BTreeMap<u32, String>; 5] = Default::default();
    for &(k, s, p, st) in stages {
        let vertex = k != 1;
        for (&slot, &declared) in &s.cbs {
            let cb = p
                .cbuffers
                .iter()
                .find(|c| c.slot == slot)
                .ok_or_else(|| err(st)(format!("cb{slot} has no Unity constant buffer")))?;
            let mut key = if cb.name == "$Globals" {
                format!("{k}:$Globals")
            } else {
                cb.name.clone()
            };
            let size = (declared * 16).max(cb.size.div_ceil(16) * 16).max(16);
            if let Some((_, b)) = plan.blocks.iter_mut().find(|b| b.0 == key) {
                let clash = cb.members.iter().any(|m| {
                    b.members.iter().any(|x| {
                        x.name == m.name && (x.offset != m.offset || x.components != m.components)
                    })
                });
                if clash {
                    key = format!("{k}:{}", cb.name);
                } else {
                    b.size = b.size.max(size);
                    for m in &cb.members {
                        if !b.members.iter().any(|x| x.name == m.name) {
                            b.members.push(m.clone());
                        }
                    }
                    b.members.sort_by_key(|m| m.offset);
                    if vertex {
                        b.vertex = true;
                    } else {
                        b.fragment = true;
                    }
                    keys[k].insert(slot, key);
                    continue;
                }
            }
            // a renamed key may exist already: another hull phase's declaration
            if !plan.blocks.iter().any(|b| b.0 == key) {
                let binding = FIRST_UNITY_BLOCK_BINDING + plan.blocks.len() as u32;
                plan.blocks.push((
                    key.clone(),
                    Block {
                        name: cb.name.clone(),
                        binding,
                        size,
                        members: cb.members.clone(),
                        vertex,
                        fragment: !vertex,
                    },
                ));
            }
            keys[k].insert(slot, key);
        }
    }
    if plan.blocks.len() + 1 > MAX_UNIFORM_BUFFERS {
        return Err(err("link")(format!(
            "{} uniform buffers",
            plan.blocks.len() + 1
        )));
    }
    for &(_, s, p, _) in stages {
        texture_slots(s, p, &mut plan).map_err(err("link"))?;
    }
    let after = FIRST_TEXTURE_BINDING + 2 * plan.textures.len() as u32;
    for &(_, s, p, _) in stages {
        for &(sm, packed) in &p.samplers {
            if !s.samplers.contains_key(&sm)
                || p.textures.iter().any(|t| {
                    t.sampler == Some(sm) && plan.textures.iter().any(|x| x.name == t.name)
                })
                || plan.samplers.iter().any(|x| x.packed == packed)
            {
                continue;
            }
            let binding = after + plan.samplers.len() as u32;
            plan.samplers.push(SamplerSlot {
                binding,
                packed,
                comparison: s.samplers[&sm],
            });
        }
    }
    if plan.textures.len() > MAX_TEXTURES
        || plan.textures.len() + plan.samplers.len() > MAX_SAMPLERS
    {
        return Err(err("link")(format!(
            "{} textures, {} samplers",
            plan.textures.len(),
            plan.textures.len() + plan.samplers.len()
        )));
    }
    if storage && after + plan.samplers.len() as u32 > GEOMETRY_VERTEX_BINDING {
        return Err(err("link")("bindings past the geometry storage".into()));
    }
    Ok((plan, keys))
}

pub(super) fn reflection(
    plan: ProgramBindings,
    inputs: Vec<VertexInput>,
    outputs: Vec<(u32, u32)>,
    geometry: Option<GeometryProgram>,
    sampled: Vec<(u32, u32)>,
) -> Reflection {
    Reflection {
        blocks: plan.blocks.into_iter().map(|(_, b)| b).collect(),
        textures: plan.textures,
        inputs,
        outputs,
        samplers: plan.samplers,
        d3d: true,
        geometry,
        sampled,
    }
}
