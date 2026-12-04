//! ReeSabers setups, links and module calls; the page's JS is the tests' reference.

mod convert;
mod equip;
mod link;
mod setup;
mod shown;
mod tables;

pub use convert::id_of;
pub use equip::{plan, Applied, AppliedSlot, Op, Outcome, Pending, Plan, Planned, SlotInfo};
pub use link::{
    decode_setup, encode_setup, parse_reesaber_param, parse_reesetup_param, Link, PresetEntry,
    Reesetup, Source, SOURCES, UNREADABLE_LINK,
};
pub use setup::{
    files_for, normalize_record, save_hint, setup_from_presets, ColorSettings, Group, Setup,
    Tweaks, Visibility, VERSION,
};
pub use shown::{effective, source_of, Origin, PlayerSetup, Shown};
pub use tables::{
    category_of, category_of_root, list_index, list_of, parts, Category, Input, SetupList,
    CATEGORIES, COLOR_INPUTS, COLOR_SOURCES, COLOR_TYPES, LISTS, MAX_GROUPS, NOTES_COLOR,
    ROOT_NAMES, TAGS, TWEAKS, TWEAK_INPUTS, TWEAK_MAX, VISIBILITY_FLAGS,
};
