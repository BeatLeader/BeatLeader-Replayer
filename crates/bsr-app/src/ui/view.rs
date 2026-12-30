use bsr_shell_core::query::{DifficultySet, Pick};
pub use bsr_shell_play::skip::SkipKind;
use bsr_shell_play::speed::{Preset, SpeedTexts};

use crate::ui::{cards, extras, links, mapview, timeline, AddTarget, MapSettingsView, NotesChoice};

#[derive(Clone, Debug, Default)]
pub struct SongInfo {
    pub title: String,
    pub sub: String,
    pub difficulty: String,
    pub player: Option<String>,
    pub player_sub: String,
    pub player_country: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct CinemaView {
    pub status: String,
    pub offset_ms: f64,
    pub offset_note: String,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub assoc: links::AssocView,
    pub vsync: bool,
    pub present: String,
    pub cinema_map: bool,
    pub chroma_map: bool,
    pub cinema: Option<CinemaView>,
    pub has_load: bool,
    pub loaded: bool,
    pub playing: bool,
    pub time: f64,
    pub duration: f64,
    pub buffered: Option<(f32, String)>,
    pub eye_tracking: bool,
    pub tricks: bool,
    pub chroma_status: String,
    /// The side view filling the window (Back / Right / Top), None: Main.
    pub side_fullscreen: Option<usize>,
    pub speed: f64,
    pub preview: bool,
    pub sets: Vec<DifficultySet>,
    pub pick: Option<Pick>,
    pub song: Option<SongInfo>,
    pub status: String,
    pub error: Option<String>,
    pub pov: bool,
    pub free_camera: [f64; 5],
    pub rotation_mode: bool,
    pub follow_360: bool,
    pub fullscreen: bool,
    pub local: bool,
    pub serial: u32,
    /// PNG / JPEG bytes.
    pub cover: Option<std::sync::Arc<Vec<u8>>>,
    pub timeline: Option<std::sync::Arc<timeline::TimelineData>>,
    pub start: [Option<StartList>; 2],
    pub bookmarks: Option<std::sync::Arc<Vec<timeline::Bookmark>>>,
    /// RGBA, crate::audio::spectrogram COLUMNS x ROWS.
    pub spectrum: Option<std::sync::Arc<Vec<u8>>>,
    pub map_view: Option<mapview::MapViewUi>,
    pub timing: Option<std::sync::Arc<bsr_format::timing::BpmTimeline>>,
    pub notice: Option<extras::Notice>,
    pub map_key: String,
    pub my_maps: crate::app::my_maps::MyMapsView,
    /// PNG / JPEG bytes.
    pub player_avatar: Option<std::sync::Arc<Vec<u8>>>,
    pub random: Option<crate::app::random_replay::RandomView>,
    pub cards: Option<std::sync::Arc<cards::Cards>>,
    /// The speed popover's presets (the replay's SS / FS / SF among them) and the speed control's texts.
    pub speed_presets: Vec<Preset>,
    pub speed_texts: SpeedTexts,
    /// The effective speed in a mistake's slow window ("0.2x"), else "".
    pub slowed: String,
    pub skip: Option<SkipKind>,
    pub map_settings: Option<std::sync::Arc<MapSettingsView>>,
    pub jump_distance: Option<crate::app::jump::JumpDistanceView>,
    /// 1: none kept.
    pub ui_zoom: f32,
    pub hsv: crate::app::hsv::HsvView,
    pub playlist: Option<std::sync::Arc<crate::app::playlist::PlaylistView>>,
    pub own_playlists: Option<std::sync::Arc<crate::app::own_playlists::OwnPlaylists>>,
    /// "Add to playlist"'s BeatLeader part; None: not logged in or no BeatLeader replay.
    pub playlist_picker: Option<std::sync::Arc<crate::app::playlist_picker::PickerView>>,
    pub add_target: Option<AddTarget>,
    pub cache_cap_mb: u64,
    /// The replay player's profile scheme by PROFILE_KEYS (None: not set), whether it applies, the note under it.
    pub profile_colors: [Option<String>; 9],
    pub profile_applies: bool,
    pub profile_note: String,
    pub vivify_map: bool,
    pub diag: Option<String>,
    pub env_bg: crate::app::env_shots::EnvBgView,
    pub loading_text: String,
    pub gesture_text: bool,
    pub camera: Vec<f32>,
    pub notes: NotesChoice,
    /// ObjectKind names.
    pub hidden: Vec<&'static str>,
    pub zen_pill: bool,
    pub stream: bool,
    pub switching: bool,
    /// The environment's pack ("thefirst", "classic") and its parts (key, name, "lights" | "objects" | "atmosphere").
    pub env_pack: Option<String>,
    pub env_parts: Vec<(String, String, String)>,
    /// The Environment row's "map" option and title; None: the page's markup.
    pub environment: Option<bsr_shell_play::environment::EnvironmentLabel>,
    pub reesabers: Option<std::sync::Arc<crate::app::reesabers::ReeView>>,
    pub custom_models: Option<std::sync::Arc<crate::app::custom_models::CustomModelsView>>,
    pub account: crate::app::account::AccountView,
    /// The Rendering tab.
    pub render: crate::app::render_queue::RenderView,
    /// The Clip tool's GIF.
    pub clip: crate::app::clip::ClipView,
    /// ?live=: the pill, the channel's card, the chat.
    pub live: Option<crate::app::live::LiveUi>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StartItem {
    /// What opens it: the score id, the map hash.
    pub open: String,
    pub song: String,
    pub sub: String,
    pub difficulty: String,
    pub mode: String,
    pub player: String,
    pub acc: String,
    /// Views (replays), plays this week (maps).
    pub stat: String,
    pub cover_url: String,
    pub cover: Option<std::sync::Arc<Vec<u8>>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StartList {
    Loading,
    Failed,
    Items(Vec<StartItem>),
}
