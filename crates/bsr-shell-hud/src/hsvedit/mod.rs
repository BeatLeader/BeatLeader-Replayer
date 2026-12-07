//! The Hit scores tab's editor without the DOM. HitScoreVisualizer: github.com/ErisApps/HitScoreVisualizer (MIT,
//! (c) 2020 Eris).

pub mod advanced;
pub mod choice;
mod colors;
mod configs;
mod js;
mod lists;
mod problems;
mod regions;
mod samples;
mod styles;
mod text;

pub use colors::{from_hex, to_hex};
pub use configs::{
    builtin_json, config_id_of, export_name, import_name, import_text, start_points, Builtin,
    Imported, ModeCard, StartPoint, BUILTINS, MODES,
};
pub use js::to_number;
pub use lists::{list_spec, view_of, CutValue, ListSpec, RegionNumbers, View, LISTS};
pub use problems::{apply_fix, canonical_keys, explain, Fix, Problem};
pub use regions::{
    color_at, coverage, move_threshold, region_at, regions, remove_region, split_region, Region,
};
pub use samples::{
    sample_at, sample_details, time_dependence_preview, time_dependence_text, SampleCut,
    SAMPLE_CUTS,
};
pub use styles::{
    apply_style, insert_item, opacity_of, remove_item, size_at, styles_at, with_opacity,
    wrapped_by, Style, StyleState, StyleValue,
};
pub use text::{
    label, parse, partner, serialize, tag_info, token, token_set_for, Item, TagInfo, TokenInfo,
    TokenSet, TOKENS,
};
