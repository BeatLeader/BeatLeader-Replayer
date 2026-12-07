//! ReeSabers setups, their links, the presets portal, the profile's setup and the module's calls.

mod edit;
mod equip;
mod link;
mod portal;
mod profile;
mod scope;
mod setup;
mod shown;
mod status;
mod tables;
mod values;

pub use edit::{add_file, mirror_group, Added};
pub use equip::{
    asset_name, leave_out, module_failed, plan, Applied, AppliedSlot, Op, Outcome, Pending, Plan,
    Planned, SlotInfo,
};
pub use link::{
    decode_setup, encode_setup, parse_reesaber_param, parse_reesetup_param, Link, PresetEntry,
    Reesetup, Source, SOURCES, UNREADABLE_LINK,
};
pub use portal::{
    browse_error, file_error, page_count, record_error, BrowsePage, BrowseQuery, Failure,
    PortalCard, RecordFailure, Sort, FILE_CACHE, PAGE_SIZE,
};
pub use profile::{
    answer_status, load_answer, player_answer, profile_line, remove_reply, save_answer, save_reply,
    AnswerStatus, ProfileBody, ProfileChange, ProfileLoad, ProfileReply, RemoveAnswer, SaveAnswer,
    KEPT, LINK_COPIED, SAVING,
};
pub use scope::Scope;
pub use setup::{
    files_for, normalize_record, save_hint, setup_from_presets, ColorSettings, Group, Setup,
    Tweaks, Visibility, VERSION,
};
pub use shown::{effective, source_of, Origin, PlayerSetup, Shown};
pub use status::{
    drawn_text, errors_line, hands_text, mine_note, player_line, summary, MineNote, PlayerLine,
    Situation,
};
pub use tables::{
    category_of, category_of_root, list_index, list_of, parts, Category, Input, SetupList,
    CATEGORIES, COLOR_INPUTS, COLOR_SOURCES, COLOR_TYPES, LISTS, MAX_GROUPS, NOTES_COLOR,
    ROOT_NAMES, TAGS, TWEAKS, TWEAK_INPUTS, TWEAK_MAX, VISIBILITY_FLAGS,
};
pub use values::id_of;
