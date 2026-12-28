use std::collections::BTreeMap;

use super::bindings::{BindingStage, ProgramBindings};
use crate::pack::{TextureDimension, TextureFormat};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextureShape {
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    pub format: TextureFormat,
    pub srgb: bool,
    pub filter: i64,
    pub wrap: [i64; 2],
    pub aniso: i64,
}

pub type TextureShapes = BTreeMap<String, TextureShape>;

pub(super) fn array_groups(
    stages: &[BindingStage],
    plan: &ProgramBindings,
    shapes: &TextureShapes,
) -> Vec<Vec<String>> {
    let mut by_shape: BTreeMap<&TextureShape, Vec<String>> = BTreeMap::new();
    for slot in &plan.textures {
        let Some(shape) = shapes.get(&slot.name) else {
            continue;
        };
        if slot.dim != TextureDimension::D2
            || slot.shadow
            || slot.kind != 'f'
            || !slot.layers.is_empty()
        {
            continue;
        }
        let plain = stages.iter().all(|(_, s, p, _)| {
            p.textures.iter().filter(|t| t.name == slot.name).all(|t| {
                s.textures
                    .get(&t.slot)
                    .is_none_or(|d| d.dim == 3 && d.kind == 'f')
                    && !s.compared.contains(&t.slot)
            })
        });
        if plain {
            by_shape.entry(shape).or_default().push(slot.name.clone());
        }
    }
    by_shape.into_values().filter(|g| g.len() > 1).collect()
}
