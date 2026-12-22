//! ReeSabers setups, their links, the presets portal, the profile's setup and the module's calls.

mod edit;
mod equip;
mod link;
mod local;
mod portal;
mod preferences;
mod profile;
mod scope;
mod setup;
mod shown;
mod status;
mod tables;
mod values;
mod visibility;

pub use edit::{add_file, copy_hand, copy_other_hand, mirror_group, Added, CopyHand};
pub use equip::{
    asset_name, leave_out, module_failed, plan, Applied, AppliedSlot, Op, Outcome, Pending, Plan,
    Planned, SlotInfo,
};
pub use link::{
    decode_setup, encode_setup, parse_reesaber_param, parse_reesetup_param, Link, PresetEntry,
    Reesetup, Source, SOURCES, UNREADABLE_LINK,
};
pub use local::{
    add_local, local_link, local_missing, local_names, local_not_kept, local_notice, local_origin,
    local_record_of, local_url, local_url_error, peek_root_type, read_local, url_file_name,
    UrlFailure, LOCAL_HINT, LOCAL_URL_INVALID, MAX_LOCAL_BYTES,
};
pub use portal::{
    browse_error, file_error, page_count, record_error, BrowsePage, BrowseQuery, Failure,
    PortalCard, RecordFailure, Sort, FILE_CACHE, PAGE_SIZE,
};
pub use preferences::{effect_title, EffectMode, EffectSetting, Preferences};
pub use profile::{
    answer_status, load_answer, player_answer, profile_line, remove_reply, save_answer, save_reply,
    AnswerStatus, ProfileBody, ProfileChange, ProfileLoad, ProfileReply, RemoveAnswer, SaveAnswer,
    KEPT, LINK_COPIED, PICK_CHECKING, PICK_LOG_IN, PICK_SUPPORTERS, SAVING,
};
pub use scope::Scope;
pub use setup::{
    files_for, normalize_record, save_hint, setup_from_presets, ColorSettings, Group, Setup,
    Tweaks, VERSION,
};
pub use shown::{effective, show_control, source_of, Origin, PlayerSetup, ShowControl, Shown};
pub use status::{
    drawn_text, errors_line, hands_text, mine_note, player_line, summary, MineNote, PlayerLine,
    Situation, VIVIFY_OFF,
};
pub use tables::{
    category_of, category_of_root, effects_of, list_index, list_of, parts, Category, Effect, Input,
    SetupList, CATEGORIES, COLOR_INPUTS, COLOR_SOURCES, COLOR_TYPES, EFFECTS, EFFECT_MODES, LISTS,
    MAX_GROUPS, NOTES_COLOR, ROOT_NAMES, TAGS, TWEAKS, TWEAK_INPUTS, TWEAK_MAX, VISIBILITY_FLAGS,
    VISIBILITY_LAYERS, VISIBILITY_MODES,
};
pub use values::{id_of, is_local};
pub use visibility::{Visibility, VisibilityFlag, VisibilityMode, VisibilityOf};
