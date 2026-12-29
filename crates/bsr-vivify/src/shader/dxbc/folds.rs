use std::collections::{BTreeMap, BTreeSet};

use super::analyze::StageInfo;
use super::bindings::BindingStage;
use super::decode::{Operand, RegisterIndex, OPERAND_RESOURCE, OPERAND_SAMPLER};

pub type FoldedTextures = BTreeMap<String, [f32; 4]>;

const SAMPLE: u32 = 69;
const SAMPLE_D: u32 = 73;
const SAMPLE_L: u32 = 72;
const SAMPLE_B: u32 = 74;

fn register(o: &Operand, ty: u32) -> Option<u32> {
    match o.idx.first() {
        Some(RegisterIndex::Immediate(n)) if o.ty == ty => Some(*n),
        _ => None,
    }
}

#[derive(Default)]
struct StageUses {
    filtered: Vec<(u32, u32)>,
    other_textures: BTreeSet<u32>,
    other_samplers: BTreeSet<u32>,
}

fn stage_uses(s: &StageInfo) -> StageUses {
    let mut uses = StageUses::default();
    for inst in &s.insts {
        let textures: Vec<u32> = inst
            .ops
            .iter()
            .filter_map(|o| register(o, OPERAND_RESOURCE))
            .collect();
        let samplers: Vec<u32> = inst
            .ops
            .iter()
            .filter_map(|o| register(o, OPERAND_SAMPLER))
            .collect();
        match (inst.op, &textures[..], &samplers[..]) {
            (SAMPLE | SAMPLE_D | SAMPLE_L | SAMPLE_B, [t], [sm]) => uses.filtered.push((*t, *sm)),
            _ => {
                uses.other_textures.extend(textures);
                uses.other_samplers.extend(samplers);
            }
        }
    }
    uses
}

pub(super) fn applied_folds(
    stages: &[BindingStage],
    candidates: &FoldedTextures,
) -> FoldedTextures {
    let uses: Vec<StageUses> = stages.iter().map(|(_, s, _, _)| stage_uses(s)).collect();
    let mut folded: BTreeSet<&str> = candidates
        .keys()
        .map(String::as_str)
        .filter(|name| {
            stages.iter().zip(&uses).all(|((_, s, p, _), u)| {
                p.textures.iter().filter(|t| t.name == *name).all(|t| {
                    s.textures.get(&t.slot).is_none_or(|d| d.kind == 'f')
                        && !s.compared.contains(&t.slot)
                        && !u.other_textures.contains(&t.slot)
                })
            })
        })
        .collect();
    loop {
        let mut kept = Vec::new();
        for ((_, _, p, _), u) in stages.iter().zip(&uses) {
            let name_of = |slot: u32| p.textures.iter().find(|t| t.slot == slot).map(|t| &t.name);
            let mut needed = u.other_samplers.clone();
            needed.extend(
                u.filtered
                    .iter()
                    .filter(|(t, _)| !name_of(*t).is_some_and(|n| folded.contains(n.as_str())))
                    .map(|(_, sm)| *sm),
            );
            kept.extend(
                p.textures
                    .iter()
                    .filter(|t| t.sampler.is_some_and(|sm| needed.contains(&sm)))
                    .filter(|t| folded.contains(t.name.as_str()))
                    .map(|t| t.name.clone()),
            );
        }
        if kept.is_empty() {
            break;
        }
        for name in &kept {
            folded.remove(name.as_str());
        }
    }
    candidates
        .iter()
        .filter(|(name, _)| folded.contains(name.as_str()))
        .map(|(name, value)| (name.clone(), *value))
        .collect()
}
