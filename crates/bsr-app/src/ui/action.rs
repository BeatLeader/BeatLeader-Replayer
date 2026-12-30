use std::str::FromStr;

use bsr_shell_core::json::Json;
use bsr_shell_core::volume::VolumeKey;
use bsr_shell_play::camera::CameraPreset;

/// The Map view tab's Notes choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotesChoice {
    #[default]
    Cut,
    Pass,
    Zen,
}

impl NotesChoice {
    pub const ALL: [NotesChoice; 3] = [NotesChoice::Cut, NotesChoice::Pass, NotesChoice::Zen];

    pub fn id(self) -> &'static str {
        match self {
            NotesChoice::Cut => "cut",
            NotesChoice::Pass => "pass",
            NotesChoice::Zen => "zen",
        }
    }
}

#[derive(Debug)]
pub struct UnknownNotesChoice;

impl FromStr for NotesChoice {
    type Err = UnknownNotesChoice;

    fn from_str(id: &str) -> Result<NotesChoice, UnknownNotesChoice> {
        NotesChoice::ALL
            .into_iter()
            .find(|choice| choice.id() == id)
            .ok_or(UnknownNotesChoice)
    }
}

/// The random replay: the start page's button, then its panel's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RandomAction {
    Start,
    Cancel,
    Reroll,
    Play,
}

#[derive(Clone, Debug)]
pub enum Action {
    /// The Cinema tab's offset step (ms; 0: reset).
    CinemaOffset(f64),
    CinemaTotalOffset(f64),
    FreeCameraPose(super::PosePart, f64),
    /// A side view's fullscreen button (Back / Right / Top; None: Main's).
    SideViewFullscreen(Option<usize>),
    TogglePlay,
    Home,
    Vsync(bool),
    Seek(f64),
    SeekBeat(f64),
    Speed(f64),
    /// Clamped, stored as its string.
    Volume(VolumeKey, f64),
    Set(String, Json),
    TrailType(String),
    Open {
        text: String,
        maps: bool,
    },
    PassThrough(bool),
    Notes(NotesChoice),
    Difficulty {
        mode: String,
        difficulty: String,
    },
    Pov(bool),
    ToggleFollow360,
    CameraPreset(CameraPreset),
    CameraSave,
    CameraRestore,
    Fullscreen,
    /// The start page's list (0 replays, 1 maps) is wanted.
    LoadList(usize),
    Precision([[u32; 2]; 2]),
    PrecisionSlot(usize),
    Leaderboard(u32),
    OpenScore(String),
    BackToPreview,
    Prefetch(String),
    OpenUrl(String),
    MapsLocal(bool),
    MapsWip(bool),
    WantMyMaps,
    PickMapsFolder,
    MapCover(std::path::PathBuf),
    OpenMap(std::path::PathBuf),
    Random(RandomAction),
    CopyLink {
        time: bool,
        camera: bool,
    },
    CopyAppLink,
    Assoc(crate::app::file_associations::AssocAction),
    Reload,
    /// A bar card shows (true: the map's, whose leaderboard statistics are fetched).
    Cards(bool),
    Skip,
    /// The map-settings banner's Apply (true) / Revert (false), this load only.
    MapSettingsApply(bool),
    FileDialog(crate::platform::FileDialog),
    ClearMapsFolder,
    JumpDistanceInput(f64),
    JumpDistanceDefault,
    UiZoom(f32),
    HsvSelect(String),
    HsvAdd {
        name: String,
        json: Json,
        message: Option<String>,
    },
    HsvEdit {
        id: String,
        json: Json,
    },
    HsvRename {
        id: String,
        name: String,
    },
    HsvDelete(String),
    HsvUndo,
    HsvMessage {
        text: String,
        error: bool,
    },
    HsvImportText {
        text: String,
        name: String,
    },
    HsvImportUrl(String),
    HsvImportShared,
    HsvExport,
    HsvStats,
    PlaylistOpen(String),
    PlaylistOpenFile {
        path: std::path::PathBuf,
        own: bool,
    },
    PlaylistPlay(usize, Option<String>),
    PlaylistStep(i32),
    PlaylistClose,
    PlaylistAdd {
        file: Option<std::path::PathBuf>,
        new: Option<String>,
        target: AddTarget,
    },
    PlaylistAddFolder {
        file: Option<std::path::PathBuf>,
        new: Option<String>,
        dir: std::path::PathBuf,
    },
    PlaylistRemove(usize),
    PlaylistEdit(crate::app::playlist_edit::PlaylistEdit),
    Picker(crate::app::playlist_picker::PickerAction),
    /// The disk cache's cap (MB).
    CacheCap(u64),
    /// A profile colour of the replay's player for this replay (PROFILE_KEYS index; None: cleared).
    ProfileColor(usize, Option<String>),
    ResetColors,
    Account(crate::app::account::AccountAction),
    Render(crate::app::render_queue::RenderAction),
    Clip(crate::app::clip::ClipAction),
    HsvServer(crate::app::hsv::ServerAction),
    ReloadNoVivify,
    ReloadNoCustomModels,
    MapsRefresh,
    Ree(crate::app::reesabers::ReeAction),
    Custom(crate::app::custom_models::CustomAction),
    /// The live pill: back to the stream's edge.
    LiveGo,
    /// The live chat shown or hidden.
    LiveChat,
    /// A link in a chat message (http / https).
    OpenChatLink(String),
    /// The live chat panel's asks.
    Live(crate::app::live::LiveAction),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AddTarget {
    pub hash: String,
    pub song: String,
    pub mapper: String,
    pub difficulty: String,
    pub mode: String,
    pub score: Option<String>,
}
