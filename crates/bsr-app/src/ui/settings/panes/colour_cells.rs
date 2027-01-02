use std::sync::OnceLock;

use super::panel::{self, CellDef, ItemDef, SpecialDef};

pub(in crate::ui) struct ColourCell {
    pub(in crate::ui) key: &'static str,
    pub(in crate::ui) label: &'static str,
    pub(in crate::ui) title: &'static str,
    pub(in crate::ui) lights: bool,
}

type Pick = fn(&'static SpecialDef) -> Option<&'static [CellDef]>;

fn find(items: &'static [ItemDef], pick: Pick) -> Option<&'static [CellDef]> {
    items.iter().find_map(|item| match item {
        ItemDef::Special(special) => pick(&special.def),
        ItemDef::Group { items, .. } => find(items, pick),
        _ => None,
    })
}

fn colour_cells(pick: Pick) -> Vec<ColourCell> {
    panel::panel()
        .tabs
        .iter()
        .find_map(|tab| find(&tab.items, pick))
        .unwrap_or_default()
        .iter()
        .map(|cell| ColourCell {
            key: &cell.key,
            label: &cell.label,
            title: &cell.title,
            lights: cell.lights,
        })
        .collect()
}

pub(in crate::ui) fn profile_cells() -> &'static [ColourCell] {
    static CELLS: OnceLock<Vec<ColourCell>> = OnceLock::new();
    CELLS.get_or_init(|| {
        colour_cells(|special| match special {
            SpecialDef::ProfileColors { cells } => Some(cells),
            _ => None,
        })
    })
}

pub(in crate::ui) fn scheme_cells() -> &'static [ColourCell] {
    static CELLS: OnceLock<Vec<ColourCell>> = OnceLock::new();
    CELLS.get_or_init(|| {
        colour_cells(|special| match special {
            SpecialDef::SchemeColors { cells } => Some(cells),
            _ => None,
        })
    })
}
