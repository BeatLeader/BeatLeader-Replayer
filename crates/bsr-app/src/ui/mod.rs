//! The egui UI, mirroring the web page (web/ui.js): the bar with its timeline, chips and popovers, the settings panel,
//! the start page, the load's status. egui draws over the scene in the swapchain's non-sRGB view and gets input first.
//! The UI reads a snapshot of the app (`View`) and the settings, and answers with `Action`s applied after the UI pass.

pub mod banner;
pub mod cards;
pub mod envbg;
pub mod extras;
pub mod focus;
pub mod glass;
pub mod hsv;
pub mod hsvpreview;
pub mod icons;
pub mod links;
pub mod loadtext;
pub mod mapview;
pub mod panes;
pub mod playlist;
pub mod reesabers;
pub mod start;
pub mod style;
pub mod timeline;
pub mod widgets;

use std::time::Instant;

use bsr_shell::json::Json;
use bsr_shell::query::{self, DifficultySet, MapQuery, Pick, ReplayQuery};
use bsr_shell::settings::Settings;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

pub use banner::MapSettingsView;
use icons::Icons;
use style::{font, rgba, Weight};
use widgets::{
    bar_button, ellipsize, glass, hint, pill, play_button, range, range_row, round_to_step, row,
    section, segmented, switch, text_width,
};

/// What the UI asks of the app (applied after the UI pass).
#[derive(Clone, Debug)]
pub enum Action {
    /// The Cinema tab's offset step (ms; 0: reset).
    CinemaOffset(f64),
    /// A side view's fullscreen button (Back / Right / Top; None: Main's).
    SideViewFullscreen(Option<usize>),
    TogglePlay,
    Home,
    Vsync(bool),
    Seek(f64),
    Speed(f64),
    /// `volume`, `musicMix` or `hitSoundMix` to a value (clamped, stored as its string).
    Volume(&'static str, f64),
    Set(String, Json),
    /// The open box's text (`maps`: the Maps tab's forms).
    Open {
        text: String,
        maps: bool,
    },
    PassThrough(bool),
    /// The Map view tab's Notes choice: "cut", "pass" or "zen".
    Notes(&'static str),
    Difficulty {
        mode: String,
        difficulty: String,
    },
    Pov(bool),
    CameraPreset(&'static str),
    CameraSave,
    CameraRestore,
    Fullscreen,
    /// The start page's list (0 replays, 1 maps) is wanted.
    LoadList(usize),
    Precision([[u32; 2]; 2]),
    /// The leaderboard's page is wanted (asked every frame while its list is open).
    Leaderboard(u32),
    /// A leaderboard score's replay inside the map view (only the replay swapped in).
    OpenScore(String),
    BackToPreview,
    /// A leaderboard row the pointer rests on: its score and replay fetched ahead.
    Prefetch(String),
    OpenUrl(String),
    MapsLocal(bool),
    MapsWip(bool),
    WantMyMaps,
    PickMapsFolder,
    MapCover(std::path::PathBuf),
    OpenMap(std::path::PathBuf),
    /// The random replay's panel: "cancel", "reroll", "play".
    Random(&'static str),
    /// The page's link (with the time and speed, with the camera).
    CopyLink {
        time: bool,
        camera: bool,
    },
    /// beatleader-replays://open?<the link with time, speed and camera>.
    CopyAppLink,
    Assoc(crate::app::links_app::AssocAction),
    /// The crash box's Reload: the app again at the replay's time.
    Reload,
    /// A bar card shows (true: the map's, whose leaderboard statistics are fetched).
    Cards(bool),
    Skip,
    /// The map-settings banner's Apply (true) / Revert (false), this load only.
    MapSettingsApply(bool),
    FileDialog(crate::platform::FileDialog),
    ClearMapsFolder,
    JdInput(f64),
    JdDefault,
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
    /// A line in the Configs message line.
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
    /// A playlist id / link.
    PlaylistOpen(String),
    /// A .bplist file (`own`: one of the app's own playlists).
    PlaylistOpenFile {
        path: std::path::PathBuf,
        own: bool,
    },
    PlaylistPlay(usize, Option<String>),
    PlaylistStep(i32),
    PlaylistClose,
    /// Into an own playlist's file, or a new one by its name.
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
    /// The disk cache's cap (MB).
    CacheCap(u64),
    /// A profile colour of the replay's player for this replay (PROFILE_KEYS index; None: cleared).
    ProfileColor(usize, Option<String>),
    ResetColors,
    /// The crash box's "Play on without Vivify".
    ReloadNoVivify,
    MapsRefresh,
    /// The Sabers tab's ReeSabers section.
    Ree(crate::app::reesabers_app::ReeAction),
}

/// What "Add to playlist" adds: the map and the score with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AddTarget {
    pub hash: String,
    pub song: String,
    pub mapper: String,
    pub difficulty: String,
    pub mode: String,
    pub score: Option<String>,
}

/// The rects that keep each kind of popup open, by the page's rule that closes it:
/// - `select`: a select's box and list; a pointerdown outside closes the list and the press goes on to what it hit
///   (a wheel scroll outside the list and the window's blur close it too);
/// - `panels`: the settings panel and its button, the popovers with their buttons, the chips with their cards and any
///   open select's list: a click outside all of them closes the panel, the popovers and the pinned card;
/// - `lb` (leaderboard + button), `picker` (difficulty picker + preview chip): closed by a pointerdown outside;
/// - `ctx`: the context menu, closed by a click outside.
#[derive(Clone, Debug, Default)]
pub(crate) struct Places {
    select: Vec<Rect>,
    panels: Vec<Rect>,
    lb: Vec<Rect>,
    picker: Vec<Rect>,
    ctx: Vec<Rect>,
}

fn inside(rects: &[Rect], p: egui::Pos2) -> bool {
    rects.iter().any(|r| r.contains(p))
}

/// egui-winit's is_paste_command: Paste, Ctrl/Cmd + V (or the key in V's place on non-Latin layouts), Shift+Insert on
/// Windows.
fn paste_command(event: &winit::event::KeyEvent, m: winit::keyboard::ModifiersState) -> bool {
    use winit::keyboard::{Key, KeyCode, ModifiersState as M, NamedKey, PhysicalKey};
    let v = match &event.logical_key {
        Key::Character(c) => c.eq_ignore_ascii_case("v"),
        _ => false,
    } || event.physical_key == PhysicalKey::Code(KeyCode::KeyV);
    let command = if cfg!(target_os = "macos") {
        M::SUPER
    } else {
        M::CONTROL
    };
    event.logical_key == Key::Named(NamedKey::Paste)
        || (m == command && v)
        || (cfg!(windows) && m == M::SHIFT && event.logical_key == Key::Named(NamedKey::Insert))
}

/// The map / player shown in the bar.
#[derive(Clone, Debug, Default)]
pub struct SongInfo {
    pub title: String,
    pub sub: String,
    pub difficulty: String,
    pub player: Option<String>,
    /// The accuracy · pp, else the rank.
    pub player_sub: String,
    /// Lowercase country code (the flag before the sub line).
    pub player_country: Option<String>,
}

/// The Cinema tab's status line and offset text.
#[derive(Clone, Debug, Default)]
pub struct CinemaView {
    pub status: String,
    pub offset: String,
}

/// The app's state as the UI reads it, once per frame.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub assoc: links::AssocView,
    pub vsync: bool,
    /// What the window's surface offers for VSync.
    pub present: String,
    /// The settings' Cinema tab shows.
    pub cinema_map: bool,
    /// The difficulty requires or suggests Chroma, or names its legacy lighting: the Chroma tab shows.
    pub chroma_map: bool,
    pub cinema: Option<CinemaView>,
    pub has_load: bool,
    /// The session exists.
    pub loaded: bool,
    pub playing: bool,
    pub time: f64,
    pub duration: f64,
    /// The loaded share of the duration and its title while the replay or song streams (None: all is in).
    pub buffered: Option<(f32, String)>,
    pub eye_tracking: bool,
    pub tricks: bool,
    /// The Chroma tab's line (empty: none).
    pub chroma_status: String,
    /// The side view filling the window (Back / Right / Top), None: Main.
    pub side_fullscreen: Option<usize>,
    pub speed: f64,
    pub preview: bool,
    pub sets: Vec<DifficultySet>,
    pub pick: Option<Pick>,
    pub song: Option<SongInfo>,
    /// The load's progress (empty once playing).
    pub status: String,
    pub error: Option<String>,
    pub pov: bool,
    pub fullscreen: bool,
    /// A local map folder (the Map view tab's Reload on save applies).
    pub local: bool,
    /// The load's number.
    pub serial: u32,
    /// PNG / JPEG bytes.
    pub cover: Option<std::sync::Arc<Vec<u8>>>,
    pub timeline: Option<std::sync::Arc<timeline::TimelineData>>,
    /// The start page's trending lists (replays, maps).
    pub start: [Option<StartList>; 2],
    pub bookmarks: Option<std::sync::Arc<Vec<timeline::Bookmark>>>,
    /// RGBA, crate::spectrum COLUMNS x ROWS.
    pub spectrum: Option<std::sync::Arc<Vec<u8>>>,
    /// The load is in the map view (a preview, or a replay opened from its leaderboard).
    pub map_view: Option<mapview::MapViewUi>,
    pub timing: Option<std::sync::Arc<bsr_format::timing::BpmTimeline>>,
    pub notice: Option<extras::Notice>,
    /// The map view's map + difficulty (a switch between its preview and its replays keeps the list's page).
    pub map_key: String,
    pub my_maps: crate::app::mymaps_app::MyMapsView,
    /// PNG / JPEG bytes.
    pub player_avatar: Option<std::sync::Arc<Vec<u8>>>,
    pub random: Option<crate::app::extras::RandomView>,
    pub cards: Option<std::sync::Arc<cards::Cards>>,
    /// The replay's modifier preset (SS / FS / SF) and its speed.
    pub modifier_speed: Option<(&'static str, f64)>,
    /// The song's slowed speed in a mistake's window.
    pub slowed: Option<f64>,
    /// "intro", "outro" or "".
    pub skip: &'static str,
    pub map_settings: Option<std::sync::Arc<MapSettingsView>>,
    pub jd: Option<crate::app::jump::JdView>,
    /// 1: none kept.
    pub ui_zoom: f32,
    pub hsv: crate::app::hsv_app::HsvView,
    pub playlist: Option<std::sync::Arc<crate::app::playlist_app::PlaylistView>>,
    pub own_playlists: Option<std::sync::Arc<crate::app::playlist_app::OwnPlaylists>>,
    pub add_target: Option<AddTarget>,
    pub cache_cap_mb: u64,
    /// The replay player's profile scheme by PROFILE_KEYS (None: not set), whether it applies, the note under it.
    pub profile_colors: [Option<String>; 9],
    pub profile_applies: bool,
    pub profile_note: String,
    /// A Vivify map whose content loads: the crash box offers "Play on without Vivify".
    pub vivify_map: bool,
    /// ?diag=1's line (the environment, the song · player, the frame's CPU).
    pub diag: Option<String>,
    pub env_bg: crate::app::envshots::EnvBgView,
    /// Empty once the session is in.
    pub loading_text: String,
    /// A ready load waits for a click.
    pub gesture_text: bool,
    /// Player::camera_state for the loading pictures (empty without them).
    pub camera: Vec<f32>,
    /// "cut", "pass" or "zen".
    pub notes: &'static str,
    /// query.rs OBJECT_KINDS' names.
    pub hidden: Vec<&'static str>,
    pub zen_pill: bool,
    /// ?stream=1: the scene alone, no UI chrome.
    pub stream: bool,
    /// A map-view switch is staged (the timeline's stripe).
    pub switching: bool,
    /// The environment's pack ("thefirst", "classic") and its parts (key, name, "lights" | "objects" | "atmosphere").
    pub env_pack: Option<String>,
    pub env_parts: Vec<(String, String, String)>,
    pub ree: Option<std::sync::Arc<crate::app::reesabers_app::ReeView>>,
}

/// One card of the start page's lists.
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Popover {
    Speed,
    Volume,
}

/// A settings tab: the three built by hand (their own controls), every other one from the page's markup (panes.rs).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    MapView,
    Camera,
    Audio,
    Files,
    Page(&'static str),
}

impl Tab {
    /// By the page's tab id (index.html data-tab).
    pub fn of(id: &str) -> Tab {
        match id {
            "mapview" => Tab::MapView,
            "camera" => Tab::Camera,
            "audio" => Tab::Audio,
            "files" => Tab::Files,
            _ => tabs()
                .iter()
                .find(|(_, p)| p.id == id)
                .map_or(Tab::Camera, |(t, _)| *t),
        }
    }
}

/// The tabs in the page's order (a markup tab without rows is left out).
fn tabs() -> Vec<(Tab, &'static panes::Pane)> {
    let defaults = bsr_shell::settings::panel_defaults(true);
    let is_setting = |k: &str| defaults.iter().any(|(d, _)| d == k);
    panes::panes(&is_setting)
        .iter()
        .filter_map(|p| {
            let tab = match p.id {
                "mapview" => Tab::MapView,
                "camera" => Tab::Camera,
                "audio" => Tab::Audio,
                "files" => Tab::Files,
                id if p.items.iter().any(|i| matches!(i, panes::Item::Row { .. })) => Tab::Page(id),
                _ => return None,
            };
            Some((tab, p))
        })
        .collect()
}

const SPEED_PRESETS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
/// ui.css .row min-height (44 px under pointer: coarse).
const ROW_H: f32 = if cfg!(target_os = "ios") { 44.0 } else { 36.0 };
const DIFFICULTY_COLORS: [(&str, Color32); 5] = [
    ("Easy", Color32::from_rgb(0x3c, 0xb3, 0x71)),
    ("Normal", Color32::from_rgb(0x59, 0xb0, 0xf4)),
    ("Hard", Color32::from_rgb(0xff, 0x63, 0x47)),
    ("Expert", Color32::from_rgb(0xbf, 0x2a, 0x42)),
    ("ExpertPlus", Color32::from_rgb(0x8f, 0x48, 0xdb)),
];
const HINT_REPLAYS: &str = "A score id, a BeatLeader score link, a replay link (this player or replay.beatleader), a .bsor link or file, or a local map folder";
const HINT_MAPS: &str = "A bsr code (3f2a1, !bsr 3f2a1), a BeatSaver or BeatLeader map page, a map hash, a zip link, or a local map folder";

pub fn difficulty_name(d: &str) -> String {
    match query::normalize_difficulty(d) {
        Some("ExpertPlus") => "Expert+".into(),
        Some(n) => n.into(),
        None => d.into(),
    }
}

fn difficulty_color(d: &str) -> Color32 {
    let n = query::normalize_difficulty(d).unwrap_or("");
    DIFFICULTY_COLORS
        .iter()
        .find(|(k, _)| *k == n)
        .map_or(Color32::from_gray(0x88), |(_, c)| *c)
}

pub fn format_seconds(time: f64) -> String {
    let time = if time.is_finite() && time >= 0.0 {
        time
    } else {
        0.0
    };
    let hrs = (time / 3600.0) as u64;
    let mins = ((time % 3600.0) / 60.0) as u64;
    let secs = time as u64 % 60;
    let mut s = String::new();
    if hrs > 0 {
        s += &format!("{hrs}:{}", if mins < 10 { "0" } else { "" });
    }
    s += &format!("{mins}:{}{secs}", if secs < 10 { "0" } else { "" });
    s
}

pub fn format_seconds_precise(time: f64) -> String {
    let t = if time.is_finite() && time >= 0.0 {
        time
    } else {
        0.0
    };
    format!(
        "{}.{:03}",
        format_seconds(t),
        ((t - t.floor()) * 1000.0).round() as u64
    )
}

/// Whether the bar shows the current beat.
pub fn beats_shown(s: &Settings, map_view: bool) -> bool {
    s.is("beatTime", "always") || (s.is("beatTime", "mapView") && map_view)
}

/// Rounded to the thousandth first: a beat on a grid line reads x.000, never x.999.
pub fn format_beat(beat: f64) -> String {
    let r = (beat * 1000.0).round() / 1000.0;
    format!("{:.3}", if r == 0.0 { 0.0 } else { r })
}

/// What the typed text names.
fn describe(text: &str, maps: bool) -> Result<String, String> {
    if let Some(s) = crate::load::local_source(text) {
        return Ok(match s {
            crate::load::Source::Link(_) => "A replay file — Enter to open".into(),
            crate::load::Source::Preview {
                map: crate::load::PreviewMap::Folder(_),
                ..
            } => "A local map folder — Enter to preview".into(),
            _ => "A map zip — Enter to preview".into(),
        });
    }
    if !maps {
        return match query::parse_replay_query(text) {
            Ok(ReplayQuery::Score { score_id }) => {
                Ok(format!("BeatLeader score {score_id} — Enter to open"))
            }
            Ok(ReplayQuery::Link { .. }) => Ok("A replay file link — Enter to open".into()),
            Ok(ReplayQuery::Playlist { id }) => {
                Ok(format!("BeatLeader playlist {id} — Enter to open"))
            }
            Ok(ReplayQuery::Page { load, .. }) => Ok(match load {
                query::Load::Preview { .. } => "A map preview link — Enter to open".into(),
                query::Load::PlayerScore { player_id, .. } => {
                    format!("The replay of player {player_id} on this map — Enter to open")
                }
                query::Load::MapScore { score_id, .. } => {
                    format!("BeatLeader score {score_id} in the map view — Enter to open")
                }
                _ => {
                    "A replay player link (its time, speed and camera kept) — Enter to open".into()
                }
            }),
            Err(e) => Err(e.into()),
        };
    }
    match query::parse_map_query(text) {
        Ok(MapQuery::Key { key }) => Ok(format!("BeatSaver map {key} — Enter to preview")),
        Ok(MapQuery::Hash { .. }) => Ok("A map by its hash — Enter to preview".into()),
        Ok(MapQuery::Zip { .. }) => Ok("A map zip link — Enter to preview".into()),
        Ok(MapQuery::Leaderboard { id }) => {
            Ok(format!("BeatLeader leaderboard {id} — Enter to preview"))
        }
        Ok(MapQuery::Page { .. }) => Ok("A map preview link — Enter to open".into()),
        Err(e) => Err(e.into()),
    }
}

pub struct Ui {
    pub ctx: egui::Context,
    state: egui_winit::State,
    renderer: egui_wgpu::Renderer,
    icons: Icons,
    output: Option<(Vec<egui::ClippedPrimitive>, egui::TexturesDelta, f32)>,
    /// --no-ui: nothing drawn (the proofs' swapchain reads).
    pub hidden: bool,
    pub popover: Option<Popover>,
    pub settings_open: bool,
    pub tab: Tab,
    tab_chosen: bool,
    /// The Cinema / Chroma tab left for Graphics on a map without it: opened again on the next such map.
    tab_pending: Option<Tab>,
    pub picker_open: bool,
    picker_serial: u32,
    /// The open box over the scene (the start page; shown by itself while nothing is loaded).
    pub open_box: bool,
    pub open_maps: bool,
    pub open_text: String,
    open_error: bool,
    focus_field: bool,
    /// The last pointer move / touch / click (the user counts as active for 3 s).
    last_activity: Instant,
    /// Per load and picture.
    cover: Option<(u32, Option<egui::TextureHandle>)>,
    /// Per picture.
    avatar: Option<(usize, Option<egui::TextureHandle>)>,
    /// An animated avatar's frames with their end times (s), and their clock.
    avatar_anim: Vec<(egui::TextureHandle, f64)>,
    avatar_start: Instant,
    select_open: Option<&'static str>,
    /// The open popups' places as this frame draws them and the last frame's (what a press lands on); the primary
    /// press's position until its release.
    places: Places,
    places_prev: Places,
    press_at: Option<egui::Pos2>,
    mods: winit::keyboard::ModifiersState,
    timeline_hover: Option<f64>,
    /// The timeline markers' icons (normal, hover) per type.
    markers: Vec<(egui::TextureHandle, egui::TextureHandle)>,
    /// By URL (None: did not decode).
    start_covers: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    /// Keyed by the picture's address (one per song).
    spectrum_tex: Option<(usize, egui::TextureHandle)>,
    /// The precision value being edited (box, part, the digits typed so far).
    precision_edit: Option<(usize, usize, String)>,
    pub lb_open: bool,
    lb_page: u32,
    /// The leaderboard button (the popover's anchor).
    lb_anchor: Rect,
    /// The row the pointer rests on: its id, since when, whether its prefetch went out.
    lb_hover: Option<(String, Instant, bool)>,
    /// The map the list belongs to.
    lb_key: String,
    avatars: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    flags: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    pub maps_filter: String,
    /// 120, then 120 more each "Show more".
    maps_shown: usize,
    pub ctx_menu: Option<egui::Pos2>,
    /// The settings pane's section to scroll to.
    scroll_section: Option<&'static str>,
    pub help_open: bool,
    pub drop_hover: bool,
    pub crash: Option<String>,
    /// The controls hidden by H.
    pub manual_hidden: bool,
    /// The last frame's named controls (--ui-rects).
    pub probe: Option<widgets::Probe>,
    /// The bar's chips this frame and their cards' last rects (0 the map's, 1 the player's).
    chip_rects: [Rect; 2],
    card_rects: [Rect; 2],
    pub card_pinned: Option<usize>,
    card_open: Option<usize>,
    pub banner_details: bool,
    /// The pane's map settings and tab (select() reads them).
    pane_ms: Option<std::sync::Arc<MapSettingsView>>,
    pane_tab: &'static str,
    /// When the system's reduced motion was last asked, and its answer.
    motion_checked: Option<(Instant, bool)>,
    /// The picture's key, its texture, its card backdrop's.
    env_tex: Vec<(u64, egui::TextureHandle, Option<egui::TextureHandle>)>,
    /// The texts over the loading screen.
    load_text: loadtext::LoadText,
    /// The bar shows from the first session on.
    bar_seen: bool,
    /// The UI scale applied (None: the kept one not set yet).
    zoom_known: Option<f32>,
    pub hsv: hsv::HsvUi,
    /// The Sabers tab's ReeSabers section.
    pub ree: reesabers::ReeUi,
    /// The highlight gradient being edited.
    pub gradient_open: Option<&'static str>,
    /// The "Add to playlist" picker: what it adds, a My maps folder.
    pub picker: Option<(Option<AddTarget>, Option<std::path::PathBuf>)>,
    pub picker_name: String,
    pub playlist_link: String,
    /// What "Add to playlist" adds for the current load (the leaderboard rows add their score to it).
    add_base: Option<AddTarget>,
    /// The last load seen (a new load closes the open box once).
    seen_serial: u32,
    /// The egui pass's format (the glass pipeline is made at the first glass frame).
    glass_format: wgpu::TextureFormat,
    /// The toast after a section's Reset: its text, the values before (Undo), when it showed.
    panel_toast: Option<(String, Vec<(String, Json)>, Instant)>,
    /// The last load before a crash was a Vivify map with its content.
    pub crash_vivify: bool,
    /// The start page's file button opened the dialog: the load after this serial closes the open box.
    file_open_serial: Option<u32>,
}

impl Ui {
    /// The settings panel on a tab, scrolled to a section's heading (the bar's pill; ui-script `section:`).
    pub fn show_section(&mut self, tab: Tab, section: &'static str) {
        self.settings_open = true;
        self.popover = None;
        self.tab = tab;
        self.tab_chosen = true;
        self.scroll_section = Some(section);
    }

    pub fn new(
        window: &winit::window::Window,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        max_texture_side: usize,
    ) -> Result<Ui, String> {
        let ctx = egui::Context::default();
        style::install(&ctx)?;
        let state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            window,
            Some(window.scale_factor() as f32),
            None,
            Some(max_texture_side),
        );
        // The page composites its DOM without dithering.
        let options = egui_wgpu::RendererOptions {
            dithering: false,
            ..Default::default()
        };
        let renderer = egui_wgpu::Renderer::new(device, format, options);
        Ok(Ui {
            ctx,
            state,
            renderer,
            icons: Icons::new(),
            output: None,
            hidden: false,
            popover: None,
            settings_open: false,
            tab: Tab::Page("player"),
            tab_chosen: false,
            tab_pending: None,
            picker_open: false,
            picker_serial: 0,
            open_box: false,
            open_maps: false,
            open_text: String::new(),
            open_error: false,
            focus_field: true,
            last_activity: Instant::now(),
            cover: None,
            avatar: None,
            avatar_anim: Vec::new(),
            avatar_start: Instant::now(),
            select_open: None,
            places: Places::default(),
            places_prev: Places::default(),
            press_at: None,
            mods: Default::default(),
            timeline_hover: None,
            markers: Vec::new(),
            start_covers: std::collections::HashMap::new(),
            spectrum_tex: None,
            precision_edit: None,
            lb_open: false,
            lb_page: 1,
            lb_anchor: Rect::NOTHING,
            lb_hover: None,
            lb_key: String::new(),
            avatars: std::collections::HashMap::new(),
            flags: std::collections::HashMap::new(),
            maps_filter: String::new(),
            maps_shown: 120,
            ctx_menu: None,
            scroll_section: None,
            help_open: false,
            drop_hover: false,
            crash: None,
            manual_hidden: false,
            probe: None,
            chip_rects: [Rect::NOTHING; 2],
            card_rects: [Rect::NOTHING; 2],
            card_pinned: None,
            card_open: None,
            banner_details: false,
            pane_ms: None,
            pane_tab: "",
            motion_checked: None,
            env_tex: Vec::new(),
            load_text: loadtext::LoadText::default(),
            bar_seen: false,
            zoom_known: None,
            hsv: hsv::HsvUi::default(),
            ree: reesabers::ReeUi::default(),
            gradient_open: None,
            picker: None,
            picker_name: String::new(),
            playlist_link: String::new(),
            add_base: None,
            seen_serial: 0,
            glass_format: format,
            panel_toast: None,
            crash_vivify: false,
            file_open_serial: None,
        })
    }

    /// A window event, egui first: whether egui took it.
    pub fn on_event(
        &mut self,
        window: &winit::window::Window,
        event: &winit::event::WindowEvent,
    ) -> bool {
        use winit::event::WindowEvent as W;
        match event {
            W::CursorMoved { .. } | W::MouseInput { .. } | W::MouseWheel { .. } | W::Touch(_) => {
                self.last_activity = Instant::now()
            }
            // A paste command copies the system clipboard into egui-winit's own, which pastes it (only then: asking the
            // clipboard on every typed "v" is slow).
            W::ModifiersChanged(m) => self.mods = m.state(),
            W::KeyboardInput { event, .. }
                if event.state.is_pressed() && paste_command(event, self.mods) =>
            {
                if let Some(t) = crate::platform::clipboard_text() {
                    self.state.set_clipboard_text(t);
                }
            }
            _ => {}
        }
        if self.hidden {
            return false;
        }
        self.state.on_window_event(window, event).consumed
    }

    /// Whether the pointer belongs to the UI (over a panel, or a drag that started on one).
    pub fn wants_pointer(&self) -> bool {
        !self.hidden && (self.ctx.is_pointer_over_egui() || self.ctx.egui_is_using_pointer())
    }

    /// Whether a point (in points) is over one of the UI's areas, not the root's background: a touch starting there is
    /// the UI's. Touches can't use wants_pointer: their position arrives with the start, and egui's pointer state is
    /// the last frame's.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    pub fn over_ui(&self, x: f32, y: f32) -> bool {
        !self.hidden
            && self
                .ctx
                .layer_id_at(egui::pos2(x, y))
                .is_some_and(|l| l.order != egui::Order::Background)
    }

    /// The system is short of memory: drops the decoded pictures the UI can make again; returns their count.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    pub fn memory_warning(&mut self) -> usize {
        let n = self.start_covers.len() + self.avatars.len() + self.flags.len();
        self.start_covers.clear();
        self.avatars.clear();
        self.flags.clear();
        n
    }

    /// Keys go to the UI only while a text field has the focus (the controls take no keyboard focus: the page's hotkeys
    /// stay the player's).
    pub fn wants_keyboard(&self) -> bool {
        !self.hidden && (self.ctx.text_edit_focused() || self.precision_edit.is_some())
    }

    /// Whether a pressed key is the UI's: a text field's, or, while a control of the open settings panel has the keyboard
    /// focus, every key but Esc, the F keys and Ctrl combinations.
    pub fn wants_key(&self, code: winit::keyboard::KeyCode, ctrl: bool) -> bool {
        use winit::keyboard::KeyCode as K;
        if self.wants_keyboard() {
            return true;
        }
        let f_key = matches!(
            code,
            K::F1
                | K::F2
                | K::F3
                | K::F4
                | K::F5
                | K::F6
                | K::F7
                | K::F8
                | K::F9
                | K::F10
                | K::F11
                | K::F12
        );
        !self.hidden
            && self.settings_open
            && focus::owns_keys()
            && !ctrl
            && !f_key
            && code != K::Escape
    }

    /// --ui-rects: every frame records its named controls (`probe`) for the proofs' real clicks.
    pub fn record_rects() {
        widgets::PROBING.store(true, std::sync::atomic::Ordering::Relaxed);
        focus::PROBE_KEYS.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Something open the Esc key closes; true when it closed one.
    pub fn escape(&mut self, has_load: bool) -> bool {
        if self.help_open {
            self.help_open = false;
            return true;
        }
        if self.ctx_menu.take().is_some() {
            return true;
        }
        if self.card_pinned.take().is_some() {
            return true;
        }
        if self.select_open.take().is_some() {
            return true;
        }
        if self.lb_open {
            self.lb_open = false;
            return true;
        }
        if self.picker_open {
            self.picker_open = false;
            return true;
        }
        if self.popover.take().is_some() {
            return true;
        }
        if self.settings_open {
            self.settings_open = false;
            return true;
        }
        if self.open_box && has_load {
            self.open_box = false;
            return true;
        }
        false
    }

    /// The UI pass of this frame: the actions to apply. Its paint waits for `paint`.
    pub fn run(
        &mut self,
        window: &winit::window::Window,
        view: &View,
        settings: &Settings,
    ) -> Vec<Action> {
        let mut raw = self.state.take_egui_input(window);
        // iPadOS 26's window controls take a windowed app's top-left corner: a safe area that keeps it clear, every
        // frame (egui-winit reads the plain one at a resize only).
        #[cfg(target_os = "ios")]
        if let Some([top, left, bottom, right]) = crate::platform::ios::corner_safe_insets() {
            raw.safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
                top,
                left,
                right,
                bottom,
            }));
        }
        let ctx = self.ctx.clone();
        let mut actions = Vec::new();
        let panel_keys = self.settings_open && self.crash.is_none() && !self.hidden;
        let text_focused = ctx.text_edit_focused();
        focus::take_keys(&raw.events, panel_keys, text_focused);
        // The panel handles Tab itself (focus.rs): egui's focus navigation would also move into the next text field,
        // which then takes the arrows and Delete.
        if panel_keys && !text_focused {
            raw.events.retain(|e| {
                !matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::Tab,
                        ..
                    }
                )
            });
        }
        // uiAnimations always / never, else the system's reduced motion (asked every 2 s).
        if self
            .motion_checked
            .is_none_or(|(at, _)| at.elapsed().as_secs_f32() > 2.0)
        {
            self.motion_checked = Some((Instant::now(), crate::platform::reduced_motion()));
        }
        let reduce = self.motion_checked.is_some_and(|(_, r)| r);
        let motion = match settings.get("uiAnimations").and_then(Json::as_str) {
            Some("always") => 0,
            Some("never") => 2,
            _ => u8::from(reduce),
        };
        widgets::MOTION.store(motion, std::sync::atomic::Ordering::Relaxed);
        let probing = widgets::PROBING.load(std::sync::atomic::Ordering::Relaxed);
        if probing {
            ctx.data_mut(|d| d.insert_temp(widgets::probe_id(), widgets::Probe::default()));
        }
        let mut out = ctx.run_ui(raw, |ui| {
            if !self.hidden {
                self.build(ui, view, settings, &mut actions);
            }
        });
        if probing {
            self.probe = ctx.data_mut(|d| d.remove_temp::<widgets::Probe>(widgets::probe_id()));
            if let Some(p) = &mut self.probe {
                p.0.extend(widgets::layout_faults(&out.shapes));
            }
        }
        // The UI scale (the browser's zoom): egui's Ctrl + = / - / 0, kept per viewer.
        match self.zoom_known {
            None => {
                let z = if view.ui_zoom > 0.0 {
                    view.ui_zoom.clamp(0.5, 3.0)
                } else {
                    1.0
                };
                ctx.set_zoom_factor(z);
                self.zoom_known = Some(z);
            }
            Some(z) if (ctx.zoom_factor() - z).abs() > 1e-4 => {
                self.zoom_known = Some(ctx.zoom_factor());
                actions.push(Action::UiZoom(ctx.zoom_factor()));
            }
            _ => {}
        }
        // egui-winit's own clipboard is in-process without its clipboard feature.
        for c in &out.platform_output.commands {
            if let egui::OutputCommand::CopyText(t) = c {
                crate::platform::set_clipboard_text(t);
            }
        }
        let platform = std::mem::take(&mut out.platform_output);
        self.state.handle_platform_output(window, platform);
        let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        // A frame whose paint was skipped (no swapchain image) hands its texture updates on to the next paint: egui
        // uploads the font atlas whole only once, and a partial update of a texture never set panics in egui-wgpu.
        let mut delta = out.textures_delta;
        if let Some((_, mut pending, _)) = self.output.take() {
            pending.append(delta);
            delta = pending;
        }
        self.output = Some((prims, delta, out.pixels_per_point));
        actions
    }

    /// The UI over `target`, the swapchain's Bgra8Unorm view: egui's gamma-space colours blend on the encoded bytes, as a
    /// browser composites the DOM over its canvas. `scene`: the engine's frame, the glass's backdrop.
    pub fn paint(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: [u32; 2],
        scene: Option<&wgpu::Texture>,
    ) {
        let Some((prims, mut delta, ppp)) = self.output.take() else {
            return;
        };
        for (id, deltas) in &delta.set {
            for d in deltas {
                self.renderer.update_texture(device, queue, *id, d);
            }
        }
        // Glass rects are paint callbacks.
        let glassy = prims
            .iter()
            .any(|p| matches!(p.primitive, egui::epaint::Primitive::Callback(_)));
        match (glassy, scene) {
            (true, Some(scene)) => {
                if self
                    .renderer
                    .callback_resources
                    .get::<glass::GlassRes>()
                    .is_none()
                {
                    self.renderer
                        .callback_resources
                        .insert(glass::GlassRes::new(device, self.glass_format));
                }
                let raw = scene.create_view(&wgpu::TextureViewDescriptor {
                    format: Some(crate::gpu::SCENE_FORMAT),
                    ..Default::default()
                });
                if let Some(g) = self
                    .renderer
                    .callback_resources
                    .get_mut::<glass::GlassRes>()
                {
                    g.begin(raw, size, ppp);
                }
            }
            _ => {
                if let Some(g) = self
                    .renderer
                    .callback_resources
                    .get_mut::<glass::GlassRes>()
                {
                    g.idle();
                }
            }
        }
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: ppp,
        };
        let extra = self
            .renderer
            .update_buffers(device, queue, encoder, &prims, &screen);
        // --glass-bench: the first glass frame's blur timed alone.
        if glassy && glass::BENCH.swap(false, std::sync::atomic::Ordering::Relaxed) {
            if let Some(g) = self
                .renderer
                .callback_resources
                .get_mut::<glass::GlassRes>()
            {
                let (cpu, gpu, regions) = g.bench(device, queue, 15);
                println!(
                    "{}",
                    serde_json::json!({"event": "glassBench", "cpuMs": cpu, "gpuMs": gpu, "regions": regions, "passes": g.passes, "size": size, "ppp": ppp})
                );
            }
        }
        debug_assert!(extra.is_empty());
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let mut pass = pass.forget_lifetime();
            self.renderer.render(&mut pass, &prims, &screen);
        }
        for id in &delta.free {
            self.renderer.free_texture(id);
        }
        // epaint's drop check asserts an empty delta in debug builds.
        delta.clear();
    }

    fn any_panel(&self) -> bool {
        self.popover.is_some()
            || self.settings_open
            || self.picker_open
            || self.select_open.is_some()
            || self.lb_open
            || self.precision_edit.is_some()
            || self.ctx_menu.is_some()
            || self.card_open.is_some()
    }

    fn build(&mut self, ui: &mut egui::Ui, view: &View, s: &Settings, actions: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let screen = ctx.content_rect();
        // Popups closed by a press outside them (the last frame's places), before this frame draws.
        self.outside(&ctx);
        // The glass shows the scene unless the start page sets its own backdrop this frame.
        glass::BACKDROP.with(|c| c.set(None));
        self.env_prune(&view.env_bg);
        if let Some(message) = self.crash.clone() {
            self.crash_box(ui, screen, &message, actions);
            return;
        }
        self.crash_vivify = view.vivify_map;
        if let Some(serial) = self.file_open_serial {
            if view.has_load && view.serial != serial {
                self.open_box = false;
                self.file_open_serial = None;
            }
        }
        if !view.has_load {
            self.open_box = true;
        }
        // The root Ui's layer: the lowest of the Background order, under the status and every panel.
        let root = ui.painter().clone();
        // The whole window, under the safe area's insets too (viewport-fit=cover on the page).
        self.load_bg(&root, ctx.viewport_rect(), &view.env_bg);
        if view.has_load {
            self.load_texts(
                &root,
                screen,
                &view.camera,
                &view.loading_text,
                view.gesture_text,
            );
        }
        if view.loaded {
            self.bar_seen = true;
        }
        self.add_base = view.add_target.clone();
        // Every new load closes the open box, whatever started it.
        if self.seen_serial != view.serial && view.has_load {
            self.seen_serial = view.serial;
            self.open_box = false;
        }
        // A new load opens the picker when the source named no difficulty.
        if self.picker_serial != view.serial && view.pick.is_some() {
            self.picker_serial = view.serial;
            self.picker_open =
                view.pick.as_ref().is_some_and(|p| !p.requested) && !self.open_box && !view.stream;
        }
        // Decoded once per picture (they may come after the session).
        let thumb = |name: &str, bytes: &Option<std::sync::Arc<Vec<u8>>>| {
            bytes
                .as_ref()
                .and_then(|b| image::load_from_memory(b).ok())
                .map(|img| {
                    let img = img.thumbnail(128, 128).to_rgba8();
                    ctx.load_texture(
                        name,
                        egui::ColorImage::from_rgba_unmultiplied(
                            [img.width() as usize, img.height() as usize],
                            img.as_raw(),
                        ),
                        egui::TextureOptions::LINEAR,
                    )
                })
        };
        let key = |b: &Option<std::sync::Arc<Vec<u8>>>| {
            b.as_ref().map_or(0, |b| std::sync::Arc::as_ptr(b) as usize)
        };
        if self.cover.as_ref().map(|c| c.0) != Some(key(&view.cover) as u32 ^ view.serial)
            && view.loaded
        {
            self.cover = Some((
                key(&view.cover) as u32 ^ view.serial,
                thumb("cover", &view.cover),
            ));
        }
        if self.avatar.as_ref().map(|c| c.0) != Some(key(&view.player_avatar)) {
            self.avatar = Some((
                key(&view.player_avatar),
                thumb("avatar", &view.player_avatar),
            ));
            self.avatar_anim = view
                .player_avatar
                .as_ref()
                .filter(|b| b.starts_with(b"GIF8"))
                .map_or_else(Vec::new, |b| gif_frames(&ctx, b));
        }
        if self.avatar_anim.len() > 1 {
            let total = self.avatar_anim.last().map_or(1.0, |f| f.1);
            let t = self.avatar_start.elapsed().as_secs_f64() % total;
            if let Some(k) = self.avatar_anim.iter().position(|f| t < f.1) {
                if let Some(a) = &mut self.avatar {
                    a.1 = Some(self.avatar_anim[k].0.clone());
                }
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                    (self.avatar_anim[k].1 - t).max(0.01),
                ));
            }
        }
        // The controls show while the user is active (3 s), over a panel, or paused.
        let pointer_over = ctx.is_pointer_over_egui();
        let active =
            self.last_activity.elapsed().as_secs_f32() < 3.0 || pointer_over || self.any_panel();
        let show = view.has_load
            && !self.open_box
            && !self.manual_hidden
            && (active || !view.playing)
            && !view.stream;
        let t = widgets::ease(widgets::anim(&ctx, Id::unique("controls"), show, 0.32));
        if (!show && view.has_load && !self.open_box || view.stream)
            && ctx.input(|i| i.pointer.hover_pos()).is_some()
        {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
        if view.stream {
            self.ctx_menu = None;
        }
        // A new map or difficulty starts the list at page 1, closed.
        if view.map_key != self.lb_key {
            self.lb_key = view.map_key.clone();
            self.lb_page = 1;
            self.lb_open = false;
        }
        if view.map_view.is_none() {
            self.lb_open = false;
            self.precision_edit = None;
        }
        if view.has_load && !self.open_box {
            if !view.stream {
                self.status(ui, screen, view);
            }
            if let Some(d) = &view.diag {
                let p = ui.painter().clone().with_layer_id(egui::LayerId::new(
                    egui::Order::Background,
                    Id::unique("diag"),
                ));
                let at = pos2(screen.right() - 8.0, screen.bottom() - style::BAR_H - 8.0);
                let f = font(11.0, Weight::Regular);
                for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                    p.text(
                        at + vec2(dx, dy),
                        Align2::RIGHT_BOTTOM,
                        d,
                        f.clone(),
                        rgba(0, 0, 0, 0.6),
                    );
                }
                let r = p.text(
                    at,
                    Align2::RIGHT_BOTTOM,
                    d,
                    f,
                    Color32::from_rgb(0xaa, 0xaa, 0xaa),
                );
                widgets::probe(ui, || format!("diag:{d}"), r, None);
            }
            if t > 0.0 {
                self.home(ui, screen, t, actions);
                self.side_view_buttons(ui, screen, t, view, s, actions);
                self.lb_anchor = Rect::NOTHING;
                if self.bar_seen {
                    let bar = self.bar(ui, screen, t, view, s, actions);
                    // The speed and volume buttons keep their popovers open.
                    self.places
                        .panels
                        .extend(bar.iter().filter(|r| **r != Rect::NOTHING));
                    if let Some(p) = self.popover {
                        self.popover_ui(ui, p, bar, view, s, actions);
                    }
                } else {
                    self.popover = None;
                }
                if self.picker_open && view.preview {
                    self.picker(ui, screen, view, actions);
                }
                if let (true, Some(mv)) = (self.lb_open, &view.map_view) {
                    self.leaderboard(ui, screen, mv, actions);
                }
                self.cards_ui(ui, screen, view, actions);
            } else {
                self.card_pinned = None;
                self.card_open = None;
            }
            if let Some(n) = view.notice.as_ref().filter(|_| !view.stream) {
                self.notice(ui, screen, n);
            }
            // Over the bar's left end, with or without the controls.
            if !view.skip.is_empty() && !view.stream {
                let label = if view.skip == "intro" {
                    "Skip intro (i)"
                } else {
                    "Skip outro (i)"
                };
                let f = font(13.0, Weight::Semibold);
                let w = text_width(ui, label, &f) + 32.0;
                let pos = pos2(
                    screen.left() + style::GUTTER,
                    screen.bottom() - style::BAR_H - 16.0 - 34.0,
                );
                egui::Area::new(Id::unique("skip-intro"))
                    .fixed_pos(pos)
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        let (rect, r) = ui.allocate_exact_size(vec2(w, 34.0), Sense::CLICK);
                        let rect = if r.is_pointer_button_down_on() {
                            rect.shrink(rect.width() * 0.02)
                        } else {
                            rect
                        };
                        glass(
                            ui,
                            rect,
                            17.0,
                            if r.hovered() {
                                style::PANEL
                            } else {
                                style::GLASS
                            },
                        );
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            label,
                            f,
                            style::TEXT,
                        );
                        widgets::probe(ui, || "button:skip".to_owned(), rect, None);
                        if r.clicked() {
                            actions.push(Action::Skip);
                        }
                    });
            }
            if let Some(r) = view.random.as_ref().filter(|_| !view.stream) {
                self.random_panel(ui, screen, r, actions);
            }
            if let Some(at) = self.ctx_menu {
                self.context_menu(ui, screen, at, actions);
            }
            if self.settings_open {
                self.settings_panel(ui, screen, view, s, actions);
            }
            if let Some(e) = &view.error {
                self.error_box(ui, screen, e);
            }
        }
        if self.open_box {
            self.open_box_ui(ui, screen, view, actions);
        }
        // Also before its first load (its status).
        if let Some(p) = &view.playlist {
            if !self.settings_open {
                // Fades with the controls, except before the first load and under the open box.
                let hidden = if view.has_load && !self.open_box {
                    1.0 - t
                } else {
                    0.0
                };
                self.playlist_panel(
                    ui,
                    screen,
                    p,
                    s.truthy("playlistCollapsed"),
                    hidden,
                    actions,
                );
            }
        }
        if self.help_open {
            self.help(ui, screen);
        }
        if self.picker.is_some() {
            self.playlist_picker(ui, screen, view, actions);
        }
        if self.drop_hover {
            self.drop_overlay(ui, screen);
        }
    }

    /// The page's outside rules (`Places`) for this frame's input, against the last frame's places: a press or click
    /// elsewhere closes the popup and still acts on what it landed on (the page's listeners don't stop it).
    fn outside(&mut self, ctx: &egui::Context) {
        self.places_prev = std::mem::take(&mut self.places);
        let hsv_select = hsv::OPEN_PLACES.with(|p| std::mem::take(&mut *p.borrow_mut()));
        self.places_prev.panels.extend(hsv_select.iter().copied());
        let p = &self.places_prev;
        let (pressed, origin, primary, released, at) = ctx.input(|i| {
            (
                i.pointer.any_pressed(),
                i.pointer.press_origin(),
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
            )
        });
        let (wheel, blur, hover) = ctx.input(|i| {
            (
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::MouseWheel { .. })),
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::WindowFocused(false))),
                i.pointer.hover_pos(),
            )
        });
        // egui's own popups (the colour pickers) close themselves on a press outside them: that press is theirs.
        let egui_popup = ctx.any_popup_open();
        let mut closed = Vec::new();
        if pressed && !egui_popup {
            if let Some(o) = origin {
                if self.select_open.is_some() && !inside(&p.select, o) {
                    self.select_open = None;
                    closed.push("select");
                }
                if self.hsv.open_select.is_some() && !inside(&hsv_select, o) {
                    self.hsv.open_select = None;
                    closed.push("hsvSelect");
                }
                if self.lb_open && !inside(&p.lb, o) {
                    self.lb_open = false;
                    closed.push("leaderboard");
                }
                if self.picker_open && !inside(&p.picker, o) {
                    self.picker_open = false;
                    closed.push("picker");
                }
            }
        }
        if primary {
            self.press_at = origin;
        }
        if self.select_open.is_some()
            && ((wheel && !hover.is_some_and(|h| inside(&p.select, h))) || blur)
        {
            self.select_open = None;
            closed.push("select");
        }
        if self.hsv.open_select.is_some()
            && ((wheel && !hover.is_some_and(|h| inside(&hsv_select, h))) || blur)
        {
            self.hsv.open_select = None;
            closed.push("hsvSelect");
        }
        if released {
            let from = self.press_at.take();
            let click_out = |rects: &[Rect]| {
                from.is_some_and(|f| !inside(rects, f)) && at.is_some_and(|a| !inside(rects, a))
            };
            if !egui_popup
                && click_out(&p.panels)
                && (self.settings_open || self.popover.is_some() || self.card_pinned.is_some())
            {
                self.settings_open = false;
                self.popover = None;
                self.card_pinned = None;
                closed.push("panels");
            }
            if self.ctx_menu.is_some() && click_out(&p.ctx) {
                self.ctx_menu = None;
                closed.push("contextMenu");
            }
        }
        if !closed.is_empty() && widgets::PROBING.load(std::sync::atomic::Ordering::Relaxed) {
            println!(
                "{}",
                serde_json::json!({"event": "outsideClosed", "closed": closed, "at": origin.or(at).map(|q| [q.x, q.y])})
            );
        }
    }

    /// #loading (top right): the load's progress while it loads.
    fn status(&mut self, ui: &egui::Ui, screen: Rect, view: &View) {
        if view.status.is_empty() || view.error.is_some() {
            return;
        }
        let p = ui.painter().clone().with_layer_id(egui::LayerId::new(
            egui::Order::Background,
            Id::unique("status"),
        ));
        let f = font(13.0, Weight::Regular);
        // Beside the playlist's panel (under it at most 640 px wide).
        let (right, top) = match (view.playlist.is_some(), screen.width() > 640.0) {
            (true, true) => (372.0, 12.0),
            (true, false) => (style::GUTTER, 72.0),
            _ => (style::GUTTER, 12.0),
        };
        let mut pos = pos2(screen.right() - right, screen.top() + top);
        for line in view.status.split('\n') {
            p.text(
                pos + vec2(1.0, 1.0),
                Align2::RIGHT_TOP,
                line,
                f.clone(),
                rgba(0, 0, 0, 0.8),
            );
            let r = p.text(
                pos,
                Align2::RIGHT_TOP,
                line,
                f.clone(),
                Color32::from_gray(0xaa),
            );
            widgets::probe(ui, || format!("status:{line}"), r, None);
            pos.y += r.height().max(16.0);
        }
    }

    fn error_box(&mut self, ui: &egui::Ui, screen: Rect, message: &str) {
        let p = ui
            .painter()
            .clone()
            .with_layer_id(egui::LayerId::new(egui::Order::Middle, Id::unique("error")));
        p.rect_filled(screen, 0.0, rgba(0, 0, 0, 0.6));
        let galley = p.layout(
            message.to_owned(),
            font(15.0, Weight::Regular),
            style::TEXT,
            (screen.width() - 32.0).min(640.0),
        );
        let pos = screen.center() - galley.size() / 2.0;
        p.galley(pos, galley, style::TEXT);
    }

    /// Over each enabled side view's corner a button that fills the window with that camera; Main's while a side view
    /// fills it (.orthoFullscreen).
    fn side_view_buttons(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        t: f32,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        // (id, side-view index, left, top)
        let buttons: [(&str, Option<usize>, bool, bool); 4] = [
            ("Back", Some(0), false, false),
            ("Right", Some(1), false, true),
            ("Top", Some(2), true, false),
            ("Main", None, true, true),
        ];
        let size = screen.width() * 0.015;
        for (name, idx, left, top) in buttons {
            let available = match idx {
                None => view.side_fullscreen.is_some(),
                Some(_) => s.truthy(&format!("orthographic{name}Enabled")),
            };
            if !available {
                continue;
            }
            let x = if left {
                screen.left() + screen.width() * 0.005
            } else {
                screen.right() - screen.width() * 0.005 - size
            };
            let y = if top {
                screen.top() + screen.height() * 0.25
            } else {
                screen.bottom() - screen.height() * 0.25 - size
            };
            let rect = Rect::from_min_size(pos2(x, y), vec2(size, size));
            let inside = view.side_fullscreen == idx && idx.is_some();
            egui::Area::new(Id::unique("side-fullscreen").with(name))
                .fixed_pos(rect.min)
                .order(egui::Order::Middle)
                .show(ui.ctx(), |ui| {
                    ui.multiply_opacity(t);
                    let (r, resp) = ui.allocate_exact_size(rect.size(), Sense::CLICK);
                    let k = r.width() / 20.0;
                    let at = |x: f32, y: f32| pos2(r.left() + x * k, r.top() + y * k);
                    // index.html's exit / enter fullscreen SVGs (20 x 20): four L-shaped corners of two bars each.
                    let bars: [[f32; 4]; 8] = if inside {
                        [
                            [6.0, 3.0, 8.0, 8.0],
                            [2.0, 6.0, 8.0, 8.0],
                            [12.0, 3.0, 14.0, 8.0],
                            [12.0, 6.0, 18.0, 8.0],
                            [12.0, 12.0, 14.0, 17.0],
                            [12.0, 12.0, 18.0, 14.0],
                            [6.0, 12.0, 8.0, 17.0],
                            [2.0, 12.0, 8.0, 14.0],
                        ]
                    } else {
                        [
                            [2.0, 3.0, 7.0, 5.0],
                            [2.0, 3.0, 4.0, 8.0],
                            [13.0, 3.0, 18.0, 5.0],
                            [16.0, 3.0, 18.0, 8.0],
                            [13.0, 15.0, 18.0, 17.0],
                            [16.0, 12.0, 18.0, 17.0],
                            [2.0, 15.0, 7.0, 17.0],
                            [2.0, 12.0, 4.0, 17.0],
                        ]
                    };
                    for b in bars {
                        ui.painter().rect_filled(
                            Rect::from_min_max(at(b[0], b[1]), at(b[2], b[3])),
                            0.0,
                            Color32::WHITE,
                        );
                    }
                    widgets::probe(ui, || format!("sideFullscreen:{name}"), r, Some(inside));
                    if resp.on_hover_text("Show fullscreen this camera").clicked() {
                        actions.push(Action::SideViewFullscreen(idx));
                    }
                });
        }
    }

    /// #homeButton, top left with the bar (fades and slides 6 px as the bar hides); the icon alone at most 520 px wide.
    /// A click stops the load and shows the start page, closing the panels.
    fn home(&mut self, ui: &mut egui::Ui, screen: Rect, t: f32, actions: &mut Vec<Action>) {
        egui::Area::new(Id::unique("home"))
            .fixed_pos(pos2(
                screen.left() + style::GUTTER,
                screen.top() + 12.0 - 6.0 * (1.0 - t),
            ))
            .order(egui::Order::Middle)
            .show(ui.ctx(), |ui| {
                ui.multiply_opacity(t);
                let f = font(13.0, Weight::Semibold);
                let narrow = screen.width() <= 520.0;
                let size = if narrow {
                    vec2(9.0 + 15.0 + 9.0, 33.0)
                } else {
                    vec2(11.0 + 15.0 + 7.0 + text_width(ui, "Home", &f) + 14.0, 32.0)
                };
                let (rect, r) = ui.allocate_exact_size(size, Sense::CLICK);
                let fill = if r.hovered() {
                    style::PANEL
                } else {
                    style::GLASS
                };
                glass(ui, rect, 16.0, fill);
                let icon = if narrow {
                    Rect::from_center_size(rect.center(), vec2(15.0, 15.0))
                } else {
                    Rect::from_min_size(rect.min + vec2(11.0, 8.5), vec2(15.0, 15.0))
                };
                self.icons.paint(ui, "home", icon, style::TEXT);
                if !narrow {
                    ui.painter().text(
                        pos2(rect.left() + 33.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        "Home",
                        f,
                        style::TEXT,
                    );
                }
                widgets::probe(ui, || "button:home".to_owned(), rect, None);
                if r.clicked() && t > 0.5 {
                    actions.push(Action::Home);
                    self.popover = None;
                    self.settings_open = false;
                    self.picker_open = false;
                    self.select_open = None;
                    self.lb_open = false;
                    self.precision_edit = None;
                    self.ctx_menu = None;
                    self.card_pinned = None;
                    self.card_open = None;
                    self.open_box = true;
                    self.focus_field = true;
                }
                r.on_hover_text("Home: the start page");
            });
    }

    /// The bottom bar; returns the rects of the speed and volume buttons (the popovers' anchors).
    fn bar(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        t: f32,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) -> [Rect; 2] {
        let top = screen.bottom() - style::BAR_H + (1.0 - t) * (style::BAR_H + 4.0);
        let mut anchors = [Rect::NOTHING; 2];
        egui::Area::new(Id::unique("bar"))
            .fixed_pos(pos2(screen.left(), top))
            .order(egui::Order::Middle)
            .show(ui.ctx(), |ui| {
                ui.multiply_opacity(t);
                let (bar, _) =
                    ui.allocate_exact_size(vec2(screen.width(), style::BAR_H), Sense::hover());
                // The bar's backdrop reaches under the safe area's bottom and side insets; the row stays inside.
                let full = ui.ctx().viewport_rect();
                let back = Rect::from_min_max(
                    pos2(full.left(), bar.top() - 1.0),
                    pos2(
                        full.right(),
                        bar.bottom() + (full.bottom() - screen.bottom()).max(0.0),
                    ),
                );
                glass::add(ui, back, 0.0, style::BAR);
                ui.painter().rect_filled(back, 0.0, style::BAR);
                ui.painter().hline(
                    back.x_range(),
                    bar.top() - 0.5,
                    Stroke::new(1.0, style::BORDER),
                );
                let tl = Rect::from_min_max(
                    pos2(bar.left() + style::GUTTER + 2.0, bar.top()),
                    pos2(
                        bar.right() - style::GUTTER - 2.0,
                        bar.top() + style::TIMELINE_H,
                    ),
                );
                self.timeline(ui, tl, bar, view, s, actions);
                // The row's content is centred 7 px above the bar's bottom (--bar-row-lift).
                let cy = bar.top() + style::TIMELINE_H + (style::BAR_ROW - 7.0) / 2.0;
                let mut x = bar.left() + style::GUTTER;
                // The playlist's previous / next around play / pause.
                let steps = view.playlist.as_ref().map(|p| (p.can_prev, p.can_next));
                // ui.css's narrow rules: at most 520 px smaller buttons and no first-person switch, at most 640 no speed /
                // volume buttons, at most 400 no duration.
                let (narrow640, narrow520, narrow400) = (
                    screen.width() <= 640.0,
                    screen.width() <= 520.0,
                    screen.width() <= 400.0,
                );
                let bb = if narrow520 { 34.0 } else { 40.0 };
                if let Some((can_prev, _)) = steps {
                    let r = Rect::from_center_size(pos2(x + bb / 2.0, cy), vec2(bb, bb));
                    if widgets::bar_button(
                        ui,
                        &mut self.icons,
                        r,
                        Id::unique("bar-previous"),
                        "step-backward",
                        false,
                    )
                    .on_hover_text("Previous replay (Shift+P)")
                    .clicked()
                        && can_prev
                    {
                        actions.push(Action::PlaylistStep(-1));
                    }
                    widgets::probe(ui, || "button:barPrevious".to_owned(), r, Some(can_prev));
                    x = r.right() + 4.0;
                }
                let pb = if narrow520 { 38.0 } else { 44.0 };
                let play = Rect::from_center_size(pos2(x + pb / 2.0, cy), vec2(pb, pb));
                if play_button(ui, play, Id::unique("play"), view.playing)
                    .on_hover_text("Play / pause (space)")
                    .clicked()
                {
                    actions.push(Action::TogglePlay);
                }
                widgets::probe(ui, || "button:play".to_owned(), play, Some(view.playing));
                x = play.right() + 4.0 + 4.0;
                if let Some((_, can_next)) = steps {
                    let r = Rect::from_center_size(pos2(x + bb / 2.0 - 4.0, cy), vec2(bb, bb));
                    if widgets::bar_button(
                        ui,
                        &mut self.icons,
                        r,
                        Id::unique("bar-next"),
                        "step-forward",
                        false,
                    )
                    .on_hover_text("Next replay (Shift+N)")
                    .clicked()
                        && can_next
                    {
                        actions.push(Action::PlaylistStep(1));
                    }
                    widgets::probe(ui, || "button:barNext".to_owned(), r, Some(can_next));
                    x = r.right() + 4.0 + 4.0;
                }
                let f = font(if narrow520 { 12.0 } else { 13.0 }, Weight::Regular);
                let progress = format_seconds(view.time);
                let total = if view.duration > 0.0 {
                    format_seconds(view.duration)
                } else {
                    "-:--".into()
                };
                let r1 = ui.painter().text(
                    pos2(x, cy),
                    Align2::LEFT_CENTER,
                    &progress,
                    f.clone(),
                    style::TEXT,
                );
                let mut r2 = if narrow400 {
                    r1
                } else {
                    ui.painter().text(
                        pos2(r1.right(), cy),
                        Align2::LEFT_CENTER,
                        format!(" / {total}"),
                        f.clone(),
                        style::DIM,
                    )
                };
                if let (true, Some(tm)) = (
                    beats_shown(s, view.map_view.is_some()) && view.loaded,
                    view.timing.as_ref(),
                ) {
                    let beat = tm.time_to_beat(view.time as f32) as f64;
                    if beat.is_finite() {
                        let a = ui.painter().text(
                            pos2(r2.right(), cy),
                            Align2::LEFT_CENTER,
                            " · ",
                            f.clone(),
                            style::DIM,
                        );
                        r2 = ui.painter().text(
                            pos2(a.right(), cy),
                            Align2::LEFT_CENTER,
                            format_beat(beat),
                            font(13.0, Weight::Bold),
                            style::TEXT,
                        );
                    }
                }
                x = r2.right() + 6.0 + 4.0;
                let mut rx = bar.right() - style::GUTTER;
                let mut right_button =
                    |icon: &str, id: &str, active: bool, tip: &str| -> (Rect, bool) {
                        let r = Rect::from_min_size(pos2(rx - bb, cy - bb / 2.0), vec2(bb, bb));
                        rx -= bb + 4.0;
                        let resp = bar_button(ui, &mut self.icons, r, Id::unique(id), icon, active)
                            .on_hover_text(tip);
                        widgets::probe(ui, || format!("button:{id}"), r, Some(active));
                        (r, resp.clicked())
                    };
                // An iOS app is always the whole screen.
                if !cfg!(target_os = "ios")
                    && right_button(
                        if view.fullscreen {
                            "compress"
                        } else {
                            "expand"
                        },
                        "fullscreen",
                        false,
                        if view.fullscreen {
                            "Exit fullscreen (f)"
                        } else {
                            "Enter fullscreen (f)"
                        },
                    )
                    .1
                {
                    actions.push(Action::Fullscreen);
                }
                if !narrow520
                    && right_button(
                        "vr-cardboard",
                        "pov",
                        view.pov,
                        "First person view (shift+f)",
                    )
                    .1
                {
                    actions.push(Action::Pov(!view.pov));
                }
                let settings_open = self.settings_open;
                let (gear, gear_clicked) =
                    right_button("gear", "settings", settings_open, "Settings");
                self.places.panels.push(gear);
                if gear_clicked {
                    self.settings_open = !settings_open;
                    self.popover = None;
                    // A map preview opens on its Map view tab until another tab is chosen.
                    if self.settings_open && view.preview && !self.tab_chosen {
                        self.tab = Tab::MapView;
                    }
                }
                if narrow640 {
                    self.popover = None;
                } else {
                    let master = bsr_shell::settings_apply::volume_levels(s).master;
                    let vol_icon = if master <= 0.001 {
                        "volume-mute"
                    } else if master < 0.4 {
                        "volume-down"
                    } else {
                        "volume-up"
                    };
                    let (vol_rect, vol_click) = right_button(
                        vol_icon,
                        "volume",
                        self.popover == Some(Popover::Volume),
                        "Volume",
                    );
                    if vol_click {
                        self.popover = if self.popover == Some(Popover::Volume) {
                            None
                        } else {
                            Some(Popover::Volume)
                        };
                    }
                    // The speed pill: the modifier's name at SS / FS / SF's speed, the slowed song's speed after it.
                    let pf = font(13.0, Weight::Semibold);
                    let modifier = crate::app::speed::speed_modifier(view.speed);
                    let label = modifier.map_or_else(
                        || format!("{}x", round_to_step(view.speed, 0.0001)),
                        |m| m.0.to_owned(),
                    );
                    let slowed = view
                        .slowed
                        .map(|s| format!(" → {}x", bsr_shell::json::js_number(s)));
                    let ef = font(11.0, Weight::Regular);
                    let slowed_w = slowed.as_ref().map_or(0.0, |s| text_width(ui, s, &ef));
                    let w = (text_width(ui, &label, &pf) + slowed_w + 20.0).max(48.0);
                    let speed_rect = Rect::from_min_size(pos2(rx - w, cy - 20.0), vec2(w, 40.0));
                    rx -= w + 4.0;
                    let open = self.popover == Some(Popover::Speed);
                    let tip = format!(
                        "Replay speed: {}{}x (- / +)",
                        modifier.map_or(String::new(), |m| format!("{}, ", m.1)),
                        round_to_step(view.speed, 0.0001)
                    );
                    let sr = ui
                        .interact(speed_rect, Id::unique("speed"), Sense::CLICK)
                        .on_hover_text(tip);
                    widgets::probe(ui, || "button:speed".to_owned(), speed_rect, Some(open));
                    ui.painter().rect_filled(
                        speed_rect,
                        style::RADIUS_S,
                        if open {
                            rgba(232, 49, 125, 0.35)
                        } else if sr.hovered() {
                            style::HOVER
                        } else {
                            Color32::TRANSPARENT
                        },
                    );
                    let lw = text_width(ui, &label, &pf);
                    let lx = speed_rect.center().x - (lw + slowed_w) / 2.0;
                    ui.painter().text(
                        pos2(lx, speed_rect.center().y),
                        Align2::LEFT_CENTER,
                        &label,
                        pf,
                        if open { Color32::WHITE } else { style::TEXT },
                    );
                    if let Some(s) = &slowed {
                        ui.painter().text(
                            pos2(lx + lw, speed_rect.center().y + 1.0),
                            Align2::LEFT_CENTER,
                            s,
                            ef,
                            Color32::from_rgb(0xff, 0xcf, 0x66),
                        );
                    }
                    if sr.clicked() {
                        self.popover = if open { None } else { Some(Popover::Speed) };
                    }
                    if sr.hovered() {
                        let dy: f32 = ui.ctx().input(|i| {
                            i.events
                                .iter()
                                .map(|e| {
                                    if let egui::Event::MouseWheel { delta, .. } = e {
                                        delta.y
                                    } else {
                                        0.0
                                    }
                                })
                                .sum()
                        });
                        if dy != 0.0 {
                            actions.push(Action::Speed(
                                (view.speed + if dy > 0.0 { 0.05 } else { -0.05 }).clamp(0.0, 2.0),
                            ));
                        }
                    }
                    anchors = [speed_rect, vol_rect];
                }
                // #hiddenObjects: the amber pill of the hidden kinds and the preview's Zen Mode (no text at most 640 px wide).
                if view.zen_pill || !view.hidden.is_empty() {
                    let label_of = |n: &str| {
                        if n == "decor" {
                            "decorative walls".to_owned()
                        } else {
                            n.to_owned()
                        }
                    };
                    let list = if view.hidden.len() == bsr_shell::query::OBJECT_KINDS.len() {
                        "All objects".to_owned()
                    } else {
                        view.hidden
                            .iter()
                            .enumerate()
                            .map(|(i, n)| {
                                if i == 0 {
                                    let l = label_of(n);
                                    l[..1].to_uppercase() + &l[1..]
                                } else {
                                    label_of(n)
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    let mut parts = Vec::new();
                    if view.zen_pill {
                        parts.push("Zen Mode".to_owned());
                    }
                    if !view.hidden.is_empty() {
                        parts.push(format!("{list} hidden"));
                    }
                    let text = parts.join(" · ");
                    let names = view
                        .hidden
                        .iter()
                        .map(|n| label_of(n))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let title = format!(
                        "{}{} Click to change.",
                        if view.zen_pill {
                            "The map preview plays in Zen Mode (Map view tab). "
                        } else {
                            ""
                        },
                        if view.hidden.is_empty() {
                            String::new()
                        } else {
                            format!("Not drawn: {names} (Player tab, Objects; for this page only).")
                        }
                    );
                    let pf = font(13.0, Weight::Semibold);
                    let amber = Color32::from_rgb(0xff, 0xcf, 0x66);
                    let w = if narrow640 {
                        40.0
                    } else {
                        (10.0 + 16.0 + 6.0 + text_width(ui, &text, &pf) + 10.0).clamp(48.0, 260.0)
                    };
                    let r = Rect::from_min_size(pos2(rx - w, cy - bb / 2.0), vec2(w, bb));
                    rx -= w + 4.0;
                    let resp = ui
                        .interact(r, Id::unique("hidden-objects"), Sense::CLICK)
                        .on_hover_text(title);
                    widgets::probe(ui, || format!("button:hiddenObjects:{text}"), r, None);
                    ui.painter().rect_filled(
                        r,
                        style::RADIUS_S,
                        if resp.hovered() {
                            style::HOVER
                        } else {
                            Color32::TRANSPARENT
                        },
                    );
                    let icon_at = if narrow640 {
                        r.center().x - 8.0
                    } else {
                        r.left() + 10.0
                    };
                    self.icons.paint(
                        ui,
                        "eye-slash",
                        Rect::from_min_size(pos2(icon_at, r.center().y - 8.0), vec2(16.0, 16.0)),
                        amber,
                    );
                    if !narrow640 {
                        let room = r.right() - 10.0 - (r.left() + 32.0);
                        ui.painter().text(
                            pos2(r.left() + 32.0, r.center().y),
                            Align2::LEFT_CENTER,
                            ellipsize(ui, &text, &pf, room),
                            pf,
                            amber,
                        );
                    }
                    if resp.clicked() {
                        self.settings_open = true;
                        self.popover = None;
                        self.tab = if view.zen_pill && view.hidden.is_empty() {
                            Tab::MapView
                        } else {
                            Tab::Page("player")
                        };
                        self.tab_chosen = true;
                        self.scroll_section = (!view.hidden.is_empty()).then_some("Objects");
                    }
                    // Its click doesn't close the panel it opens (stopPropagation on the page).
                    self.places.panels.push(r);
                }
                // The chips between the time and the right side, the map view's tools after them, a map-view replay's way
                // back first.
                let tools = view
                    .map_view
                    .as_ref()
                    .map_or(0.0, |_| self.map_view_tools_width(ui));
                if view.map_view.as_ref().is_some_and(|m| m.replay) && rx - 8.0 - x - tools > 200.0
                {
                    x = self.back_chip(ui, x, cy, actions);
                }
                let room = rx - 8.0 - x - tools;
                let end = self.chips(ui, pos2(x, cy), room, view);
                if let Some(mv) = &view.map_view {
                    if end + tools <= rx - 8.0 + 1.0 {
                        self.map_view_tools(ui, end, cy, mv, actions);
                    }
                }
            });
        anchors
    }

    /// The map / player chips, or the map preview's chip (its difficulty opens the picker); returns where they end.
    fn chips(&mut self, ui: &mut egui::Ui, at: egui::Pos2, room: f32, view: &View) -> f32 {
        let Some(song) = &view.song else { return at.x };
        let mut x = at.x;
        let sw = ui.ctx().content_rect().width();
        let chip_max: f32 = if sw <= 400.0 {
            100.0
        } else if sw <= 520.0 {
            130.0
        } else if sw <= 760.0 {
            200.0
        } else {
            280.0
        };
        let chip = |ui: &mut egui::Ui,
                    x: f32,
                    max_w: f32,
                    id: &str,
                    title: &str,
                    sub: &str,
                    badge: Option<(&str, Color32)>,
                    flag: Option<egui::TextureId>|
         -> (Rect, egui::Response) {
            let tf = font(13.0, Weight::Semibold);
            let sf = font(11.0, Weight::Regular);
            let badge_w = badge.map_or(0.0, |(b, _)| {
                text_width(ui, b, &font(10.0, Weight::Semibold)) + 10.0 + 5.0
            }) + if flag.is_some() { 20.0 } else { 0.0 };
            let text_w = text_width(ui, title, &tf).max(badge_w + text_width(ui, sub, &sf));
            let w = (6.0 + 32.0 + 8.0 + text_w + 10.0).min(max_w).min(chip_max);
            let rect = Rect::from_min_size(pos2(x, at.y - 22.0), vec2(w, 44.0));
            let r = ui.interact(rect, Id::unique(id), Sense::CLICK);
            ui.painter().rect_filled(
                rect,
                12.0,
                if r.hovered() {
                    rgba(255, 255, 255, 0.12)
                } else {
                    rgba(255, 255, 255, 0.05)
                },
            );
            let tx = rect.left() + 6.0 + 32.0 + 8.0;
            let avail = rect.right() - 10.0 - tx;
            ui.painter().text(
                pos2(tx, at.y - 1.0),
                Align2::LEFT_BOTTOM,
                ellipsize(ui, title, &tf, avail),
                tf,
                style::TEXT,
            );
            let mut sx = tx;
            if let Some((b, c)) = badge {
                let bf = font(10.0, Weight::Semibold);
                let bw = text_width(ui, b, &bf) + 10.0;
                let br = Rect::from_min_size(pos2(sx, at.y + 1.0), vec2(bw, 15.0));
                ui.painter().rect_filled(br, 4.0, c);
                ui.painter()
                    .text(br.center(), Align2::CENTER_CENTER, b, bf, Color32::WHITE);
                sx = br.right() + 5.0;
            }
            if let Some(f) = flag {
                let fr = Rect::from_min_size(pos2(sx, at.y + 3.0), vec2(16.0, 11.0));
                ui.painter().add(
                    egui::epaint::RectShape::filled(fr, 2.0, Color32::WHITE)
                        .with_texture(f, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))),
                );
                widgets::probe(ui, || format!("chipflag:{id}"), fr, None);
                sx = fr.right() + 4.0;
            }
            ui.painter().text(
                pos2(sx, at.y + 1.0),
                Align2::LEFT_TOP,
                ellipsize(ui, sub, &sf, (rect.right() - 10.0 - sx).max(0.0)),
                sf,
                style::DIM,
            );
            (rect, r)
        };
        // The page's order: the song chip with its difficulty badge first, the preview chip after it.
        if view.preview {
            let rest = (at.x + room - x).max(0.0);
            if rest > 60.0 {
                let d = view
                    .pick
                    .as_ref()
                    .map_or(song.difficulty.as_str(), |p| p.difficulty.as_str());
                let diff = difficulty_name(d);
                let (rect, r) = chip(
                    ui,
                    x,
                    rest,
                    "songChip",
                    &song.title,
                    &song.sub,
                    Some((&diff, difficulty_color(d))),
                    None,
                );
                self.chip_card(0, rect, &r);
                widgets::probe(ui, || "chip:song".to_owned(), rect, None);
                self.chip_cover(ui, rect, at.y);
                x = rect.right() + 6.0;
            }
        }
        if view.preview && (at.x + room - x) > 60.0 {
            let room = (at.x + room - x).max(0.0);
            let diff = view.pick.as_ref().map_or_else(
                || difficulty_name(&song.difficulty),
                |p| {
                    format!(
                        "{}{}",
                        difficulty_name(&p.difficulty),
                        if view.sets.len() > 1 || p.characteristic != "Standard" {
                            format!(" · {}", p.characteristic)
                        } else {
                            String::new()
                        }
                    )
                },
            );
            let (rect, r) = chip(ui, x, room, "previewChip", "Map preview", &diff, None, None);
            let badge = Rect::from_min_size(pos2(rect.left() + 6.0, at.y - 16.0), vec2(32.0, 32.0));
            ui.painter().rect_filled(badge, 8.0, style::ACCENT);
            self.icons.paint(
                ui,
                "cube",
                Rect::from_center_size(badge.center(), vec2(17.0, 17.0)),
                Color32::WHITE,
            );
            // The difficulty's dotted underline.
            let sf = font(11.0, Weight::Regular);
            let dw = text_width(ui, &diff, &sf).min(rect.right() - 10.0 - (badge.right() + 8.0));
            let uy = at.y + 15.0;
            let mut dx = badge.right() + 8.0;
            while dx < badge.right() + 8.0 + dw {
                ui.painter().line_segment(
                    [
                        pos2(dx, uy),
                        pos2((dx + 1.0).min(badge.right() + 8.0 + dw), uy),
                    ],
                    Stroke::new(1.0, style::DIM),
                );
                dx += 3.0;
            }
            self.places.picker.push(rect);
            if r.on_hover_text("Difficulty and characteristic").clicked() {
                self.picker_open = !self.picker_open;
            }
            x = rect.right() + 6.0;
        }
        let rest = (at.x + room - x).max(0.0);
        if rest > 60.0 && !view.preview {
            let diff = difficulty_name(&song.difficulty);
            let (sub, badge) = if sw <= 520.0 {
                ("", None)
            } else {
                (
                    song.sub.as_str(),
                    Some((diff.as_str(), difficulty_color(&song.difficulty))),
                )
            };
            let (rect, r) = chip(ui, x, rest, "songChip", &song.title, sub, badge, None);
            self.chip_card(0, rect, &r);
            widgets::probe(ui, || "chip:song".to_owned(), rect, None);
            self.chip_cover(ui, rect, at.y);
            x = rect.right() + 6.0;
            if let Some(player) = &song.player {
                let rest = (at.x + room - x).max(0.0);
                if rest > 60.0 {
                    // No sub line at most 760 px wide, the avatar alone at most 520.
                    let flag = if sw <= 760.0 {
                        None
                    } else {
                        song.player_country.as_deref().and_then(|c| self.flag(c))
                    };
                    let (name, sub, room) = if sw <= 520.0 {
                        ("", "", rest.min(42.0))
                    } else if sw <= 760.0 {
                        (player.as_str(), "", rest)
                    } else {
                        (player.as_str(), song.player_sub.as_str(), rest)
                    };
                    let (rect, r) = chip(ui, x, room, "playerChip", name, sub, None, flag);
                    self.chip_card(1, rect, &r);
                    widgets::probe(ui, || "chip:player".to_owned(), rect, None);
                    let img =
                        Rect::from_min_size(pos2(rect.left() + 6.0, at.y - 16.0), vec2(32.0, 32.0));
                    ui.painter()
                        .circle_filled(img.center(), 16.0, rgba(255, 255, 255, 0.06));
                    if let Some((_, Some(tex))) = &self.avatar {
                        ui.painter().add(
                            egui::epaint::RectShape::filled(img, 16.0, Color32::WHITE)
                                .with_texture(
                                    tex.id(),
                                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                ),
                        );
                    } else {
                        let initial: String =
                            player.chars().take(1).collect::<String>().to_uppercase();
                        ui.painter().text(
                            img.center(),
                            Align2::CENTER_CENTER,
                            initial,
                            font(14.0, Weight::Bold),
                            style::DIM,
                        );
                    }
                    x = rect.right() + 6.0;
                }
            }
        }
        x
    }

    /// The map chip's cover.
    fn chip_cover(&self, ui: &egui::Ui, chip: Rect, cy: f32) {
        let img = Rect::from_min_size(pos2(chip.left() + 6.0, cy - 16.0), vec2(32.0, 32.0));
        ui.painter()
            .rect_filled(img, 8.0, rgba(255, 255, 255, 0.06));
        if let Some((_, Some(tex))) = &self.cover {
            ui.painter().add(
                egui::epaint::RectShape::filled(img, 8.0, Color32::WHITE)
                    .with_texture(tex.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))),
            );
        }
    }

    /// The track, the played part, the knob and a time label while hovered; a click or a drag seeks.
    fn timeline(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        bar: Rect,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        let r = ui.interact(rect, Id::unique("timeline"), Sense::CLICK | Sense::DRAG);
        widgets::probe(ui, || "timeline".to_owned(), rect, None);
        let hot = r.hovered() || r.dragged();
        let k = widgets::ease(widgets::anim(
            ui.ctx(),
            Id::unique("timeline-hot"),
            hot,
            0.14,
        ));
        // In the map view the spectrogram takes the accuracy graph's place, also for its replays.
        let spectrum = view.spectrum.clone().filter(|_| view.map_view.is_some());
        // The graph rises while hovered (180 ms in, 160 out).
        if let Some(data) = view.timeline.clone() {
            let g = widgets::ease(widgets::anim(
                ui.ctx(),
                Id::unique("timeline-graph"),
                hot,
                if hot { 0.18 } else { 0.16 },
            ));
            let hover = r.hover_pos().map(|p| {
                ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * view.duration
            });
            self.timeline_graph(
                ui,
                rect,
                bar,
                &data,
                view.duration,
                view.time,
                hover,
                if spectrum.is_some() { 0.0 } else { g },
                s,
            );
        }
        if let Some(px) = &spectrum {
            let g = widgets::ease(widgets::anim(
                ui.ctx(),
                Id::unique("spectrum-graph"),
                hot,
                if hot { 0.18 } else { 0.16 },
            ));
            self.spectrum_graph(ui, rect, bar, px, view.duration, view.time, g);
        }
        if let Some(bm) = view
            .bookmarks
            .as_ref()
            .filter(|_| view.map_view.is_some() && s.truthy("mapBookmarks"))
        {
            let g = widgets::ease(widgets::anim(
                ui.ctx(),
                Id::unique("bookmarks-up"),
                hot,
                0.22,
            ));
            if let Some(t) = self.bookmark_strip(ui, rect, bm, view.duration, g) {
                actions.push(Action::Seek(t));
            }
        }
        let (top, h) = (7.0 - 1.5 * k, 4.0 + 3.0 * k);
        let track = Rect::from_min_size(pos2(rect.left(), rect.top() + top), vec2(rect.width(), h));
        ui.painter()
            .rect_filled(track, 4.0, rgba(255, 255, 255, 0.16));
        if let Some((f, title)) = &view.buffered {
            let w = track.width() * f.clamp(0.0, 1.0);
            let loaded = Rect::from_min_max(track.min, pos2(track.left() + w, track.bottom()));
            ui.painter()
                .with_clip_rect(loaded)
                .rect_filled(track, 4.0, rgba(255, 255, 255, 0.28));
            widgets::probe(ui, || format!("buffered:{title}"), loaded, None);
            if r.hover_pos().is_some_and(|p| p.x <= loaded.right()) {
                r.clone().on_hover_text(title.as_str());
            }
        }
        let p = if view.duration > 0.0 {
            (view.time / view.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        if p > 0.0 {
            let played = Rect::from_min_max(
                track.min,
                pos2(track.left() + track.width() * p, track.bottom()),
            );
            ui.painter()
                .with_clip_rect(played)
                .rect_filled(track, 4.0, style::ACCENT);
        }
        // A switch under way: a stripe 30% of the track wide sweeps across it (-100% .. 340% in 1.1 s); without motion a
        // still white 0.2 over the track.
        if view.switching {
            let clip = ui.painter().with_clip_rect(track);
            widgets::probe(ui, || "timeline:switching".to_owned(), track, None);
            if widgets::MOTION.load(std::sync::atomic::Ordering::Relaxed) == 2 {
                clip.rect_filled(track, 4.0, rgba(255, 255, 255, 0.2));
            } else {
                ui.ctx().request_repaint();
                let phase = (ui.ctx().input(|i| i.time) % 1.1 / 1.1) as f32;
                let sw = track.width() * 0.3;
                let x0 = track.left() + sw * (-1.0 + 4.4 * phase);
                let stripe = Rect::from_min_size(pos2(x0, track.top()), vec2(sw, track.height()));
                let mut mesh = egui::Mesh::default();
                for ((fa, aa), (fb, ab)) in [
                    ((0.0f32, 0.0f32), (0.5f32, 0.45f32)),
                    ((0.5, 0.45), (1.0, 0.0)),
                ] {
                    let (xa, xb) = (stripe.left() + sw * fa, stripe.left() + sw * fb);
                    let (ca, cb) = (rgba(255, 255, 255, aa), rgba(255, 255, 255, ab));
                    let i = mesh.vertices.len() as u32;
                    for (x, y, c) in [
                        (xa, stripe.top(), ca),
                        (xb, stripe.top(), cb),
                        (xb, stripe.bottom(), cb),
                        (xa, stripe.bottom(), ca),
                    ] {
                        mesh.colored_vertex(pos2(x, y), c);
                    }
                    mesh.add_triangle(i, i + 1, i + 2);
                    mesh.add_triangle(i, i + 2, i + 3);
                }
                clip.add(egui::Shape::mesh(mesh));
            }
        }
        let to_time =
            |x: f32| ((x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * view.duration;
        if k > 0.0 {
            let knob = pos2(track.left() + track.width() * p, rect.top() + 9.0);
            ui.painter()
                .circle_filled(knob, 6.5 * k + 3.0 * k, rgba(232, 49, 125, 0.5));
            ui.painter().circle_filled(knob, 6.5 * k, Color32::WHITE);
        }
        self.timeline_hover = r.hover_pos().map(|p| to_time(p.x));
        if (r.dragged() || r.clicked()) && view.duration > 0.0 {
            if let Some(pos) = r.interact_pointer_pos() {
                actions.push(Action::Seek(to_time(pos.x)));
            }
        }
        if let (Some(_), Some(pos)) = (self.timeline_hover, r.hover_pos()) {
            if view.duration > 0.0 {
                // The time, the next note's accuracy, the markers under the cursor; above the raised graph if any.
                let x = (pos.x - rect.left()).clamp(0.0, rect.width());
                let beats = beats_shown(s, view.map_view.is_some());
                let (head, lines) = Ui::timeline_label(
                    view.timeline.as_deref(),
                    view.timing.as_deref(),
                    spectrum.is_some(),
                    beats,
                    x,
                    rect.width(),
                    view.duration,
                    s,
                );
                // The bookmarks within 6 px.
                let mut tags: Vec<(String, Color32, bool)> = Vec::new();
                if let Some(bm) = view
                    .bookmarks
                    .as_ref()
                    .filter(|_| view.map_view.is_some() && s.truthy("mapBookmarks"))
                {
                    for b in bm.iter() {
                        let bx = (b.time / view.duration).clamp(0.0, 1.0) as f32 * rect.width();
                        if (bx - x).abs() <= 6.0 {
                            tags.push((
                                if b.name.is_empty() {
                                    "Bookmark".to_owned()
                                } else {
                                    b.name.clone()
                                },
                                b.color,
                                b.dark,
                            ));
                        }
                    }
                }
                let (fb, f) = (font(12.0, Weight::Bold), font(12.0, Weight::Regular));
                let seg_w = |ui: &egui::Ui, (t, _, bold): &(String, Color32, bool)| {
                    text_width(ui, t, if *bold { &fb } else { &f })
                };
                let head_w: f32 = head.iter().map(|sg| seg_w(ui, sg)).sum();
                let w = lines
                    .iter()
                    .map(|l| text_width(ui, l, &f))
                    .chain(tags.iter().map(|t| text_width(ui, &t.0, &f) + 10.0))
                    .fold(head_w, f32::max)
                    + 18.0;
                let h = 10.0 + 16.0 * (1 + lines.len()) as f32 + 18.0 * tags.len() as f32;
                let above = if view.timeline.is_some() || spectrum.is_some() {
                    86.0
                } else {
                    6.0
                };
                let lr = Rect::from_min_size(
                    pos2(
                        pos.x
                            .clamp(rect.left() + w / 2.0 - 2.0, rect.right() - w / 2.0 + 2.0)
                            - w / 2.0,
                        rect.top() - above - h,
                    ),
                    vec2(w, h),
                );
                let p = ui.painter().clone().with_layer_id(egui::LayerId::new(
                    egui::Order::Tooltip,
                    Id::unique("timeline-label"),
                ));
                p.rect_filled(lr, 9.0, style::PANEL);
                p.rect_stroke(lr, 9.0, Stroke::new(1.0, style::BORDER), StrokeKind::Inside);
                let mut y = lr.top() + 5.0 + 8.0;
                let mut hx = lr.left() + 9.0;
                for sg in &head {
                    let r = p.text(
                        pos2(hx, y),
                        Align2::LEFT_CENTER,
                        &sg.0,
                        if sg.2 { fb.clone() } else { f.clone() },
                        sg.1,
                    );
                    hx = r.right();
                }
                for l in lines {
                    y += 16.0;
                    p.text(
                        pos2(lr.left() + 9.0, y),
                        Align2::LEFT_CENTER,
                        l,
                        f.clone(),
                        Color32::WHITE,
                    );
                }
                for (name, color, dark) in &tags {
                    y += 18.0;
                    let tw = text_width(ui, name, &f) + 10.0;
                    let tr = Rect::from_min_size(pos2(lr.left() + 9.0, y - 8.0), vec2(tw, 16.0));
                    p.rect_filled(tr, 4.0, *color);
                    p.text(
                        pos2(tr.left() + 5.0, y),
                        Align2::LEFT_CENTER,
                        name,
                        f.clone(),
                        if *dark {
                            Color32::from_rgb(0x12, 0x12, 0x18)
                        } else {
                            Color32::WHITE
                        },
                    );
                }
            }
        }
    }

    /// The speed and volume popovers over their buttons (right -6 px, 14 px above).
    fn popover_ui(
        &mut self,
        ui: &mut egui::Ui,
        which: Popover,
        anchors: [Rect; 2],
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        let anchor = if which == Popover::Speed {
            anchors[0]
        } else {
            anchors[1]
        };
        if anchor == Rect::NOTHING {
            return;
        }
        let w = if which == Popover::Speed {
            260.0
        } else {
            300.0
        };
        let mixed = s.truthy("volumeMixed");
        // The presets wrap; the replay's modifier preset sits among them by speed, named and bold.
        let pf = font(12.0, Weight::Regular);
        let mut presets = Vec::new();
        let (mut px, mut py) = (0.0f32, 0.0f32);
        let mut values: Vec<(f64, Option<&'static str>)> =
            SPEED_PRESETS.iter().map(|v| (*v, None)).collect();
        if let Some((m, v)) = view.modifier_speed {
            values.push((v, Some(m)));
        }
        values.sort_by(|a, b| a.0.total_cmp(&b.0));
        let pfb = font(12.0, Weight::Bold);
        for (v, modifier) in values {
            let label = modifier.map_or_else(|| format!("{v}x"), str::to_owned);
            let bw = text_width(ui, &label, if modifier.is_some() { &pfb } else { &pf }) + 18.0;
            if px > 0.0 && px + bw > w - 24.0 {
                px = 0.0;
                py += 26.0;
            }
            presets.push((v, label, px, py, bw, modifier));
            px += bw + 4.0;
        }
        let h = match which {
            Popover::Speed => 12.0 + 20.0 + 8.0 + 24.0 + 8.0 + py + 22.0 + 12.0,
            Popover::Volume => 12.0 + 26.0 + 8.0 + if mixed { 4.0 * 36.0 } else { 36.0 } + 12.0,
        };
        let rect = Rect::from_min_size(
            pos2(anchor.right() + 6.0 - w, anchor.top() - 14.0 - h),
            vec2(w, h),
        );
        // The popover and the bridge down to its button.
        self.places.panels.push(rect.union(anchor));
        egui::Area::new(Id::unique("popover"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::CLICK);
                glass(ui, rect, style::RADIUS, style::PANEL);
                let inner = rect.shrink(12.0);
                let tf = font(13.0, Weight::Semibold);
                match which {
                    Popover::Speed => {
                        ui.painter().text(
                            pos2(inner.left() + 4.0, inner.top() + 10.0),
                            Align2::LEFT_CENTER,
                            "Speed",
                            tf,
                            style::TEXT,
                        );
                        let m = crate::app::speed::speed_modifier(view.speed)
                            .map_or(String::new(), |m| format!(" ({})", m.0));
                        ui.painter().text(
                            pos2(inner.right() - 4.0, inner.top() + 10.0),
                            Align2::RIGHT_CENTER,
                            format!("{}x{m}", round_to_step(view.speed, 0.0001)),
                            font(13.0, Weight::Regular),
                            style::DIM,
                        );
                        let sr = Rect::from_min_size(
                            pos2(inner.left(), inner.top() + 28.0),
                            vec2(inner.width(), 24.0),
                        );
                        if let Some(v) = range(
                            ui,
                            sr,
                            Id::unique("speed-slider"),
                            view.speed,
                            0.0,
                            2.0,
                            0.01,
                        ) {
                            actions.push(Action::Speed(v));
                        }
                        for (v, label, px, py, bw, modifier) in &presets {
                            let br = Rect::from_min_size(
                                pos2(inner.left() + px, sr.bottom() + 8.0 + py),
                                vec2(*bw, 22.0),
                            );
                            let on = (view.speed - v).abs() < 1e-4;
                            let r = if modifier.is_some() {
                                widgets::pill_bold(
                                    ui,
                                    br,
                                    Id::unique("preset").with(label.as_str()),
                                    label,
                                    on,
                                    12.0,
                                )
                            } else {
                                pill(
                                    ui,
                                    br,
                                    Id::unique("preset").with(label.as_str()),
                                    label,
                                    on,
                                    12.0,
                                )
                            };
                            let r = r.on_hover_text(if modifier.is_some() {
                                format!("The replay's {label} modifier ({v}x)")
                            } else {
                                format!("{v}x")
                            });
                            widgets::probe(ui, || format!("preset:{label}"), br, Some(on));
                            if r.clicked() {
                                actions.push(Action::Speed(*v));
                            }
                        }
                    }
                    Popover::Volume => {
                        ui.painter().text(
                            pos2(inner.left() + 4.0, inner.top() + 13.0),
                            Align2::LEFT_CENTER,
                            "Volume",
                            tf,
                            style::TEXT,
                        );
                        let labels = ["Simple", "Mixer"];
                        let seg_w = labels
                            .iter()
                            .map(|l| text_width(ui, l, &font(12.0, Weight::Semibold)) + 24.0)
                            .sum::<f32>()
                            + 6.0;
                        let (_, c) = segmented(
                            ui,
                            pos2(inner.right() - seg_w, inner.top()),
                            Id::unique("volume-mode"),
                            &labels,
                            mixed as usize,
                            true,
                            12.0,
                        );
                        if let Some(i) = c {
                            actions.push(Action::Set("volumeMixed".into(), Json::Bool(i == 1)));
                        }
                        let mut y = inner.top() + 34.0;
                        // The master in both modes; in Mixer its parts (relative to it) and the sound delay.
                        let v = bsr_shell::settings_apply::volume_levels(s);
                        let mut volume_row = |ui: &mut egui::Ui,
                                              id: &str,
                                              label: &str,
                                              value: f64,
                                              min: f64,
                                              max: f64,
                                              step: f64,
                                              text: String|
                         -> Option<f64> {
                            let rr = Rect::from_min_size(
                                pos2(inner.left(), y),
                                vec2(inner.width(), 36.0),
                            );
                            y += 36.0;
                            ui.painter().text(
                                pos2(rr.left() + 4.0, rr.center().y),
                                Align2::LEFT_CENTER,
                                label,
                                font(13.0, Weight::Regular),
                                style::TEXT,
                            );
                            ui.painter().text(
                                pos2(rr.right() - 4.0, rr.center().y),
                                Align2::RIGHT_CENTER,
                                text,
                                font(12.0, Weight::Regular),
                                style::DIM,
                            );
                            let slider = Rect::from_min_size(
                                pos2(rr.right() - 4.0 - 42.0 - 10.0 - 140.0, rr.center().y - 12.0),
                                vec2(140.0, 24.0),
                            );
                            range(ui, slider, Id::unique(id), value, min, max, step)
                        };
                        let pct = |v: f64| format!("{}%", (v * 100.0).round());
                        if let Some(x) = volume_row(
                            ui,
                            "master",
                            "Master",
                            v.master,
                            0.0,
                            1.0,
                            0.005,
                            pct(v.master),
                        ) {
                            actions.push(Action::Volume("volume", x));
                        }
                        if mixed {
                            if let Some(x) = volume_row(
                                ui,
                                "music",
                                "Music",
                                v.music,
                                0.0,
                                1.0,
                                0.005,
                                pct(v.music),
                            ) {
                                actions.push(Action::Volume("musicMix", x));
                            }
                            // Locked while a map's request holds it.
                            let held =
                                s.holder("hitSoundMix") == Some(bsr_shell::settings::Holder::Map);
                            if let Some(x) = volume_row(
                                ui,
                                "hits",
                                if held {
                                    "Hit sounds (map)"
                                } else {
                                    "Hit sounds"
                                },
                                v.hits,
                                0.0,
                                1.0,
                                0.005,
                                pct(v.hits),
                            ) {
                                if !held {
                                    actions.push(Action::Volume("hitSoundMix", x));
                                }
                            }
                            let delay = finite(s.num("soundDelay"));
                            if let Some(v) = volume_row(
                                ui,
                                "delay",
                                "Sound delay",
                                delay,
                                -1.0,
                                1.0,
                                0.01,
                                format!("{delay:.2}s"),
                            ) {
                                actions.push(Action::Set("soundDelay".into(), Json::Num(v)));
                            }
                        }
                    }
                }
            });
    }

    /// The map's characteristics and difficulties, above the bar at the chip's left.
    fn picker(&mut self, ui: &mut egui::Ui, screen: Rect, view: &View, actions: &mut Vec<Action>) {
        let w = 360f32.min(screen.width() - 16.0);
        let tf = font(13.0, Weight::Semibold);
        let df = font(12.0, Weight::Semibold);
        // The layout first (the rows wrap).
        let mut rows: Vec<(String, Vec<(String, String, Option<String>, bool)>)> = Vec::new();
        for set in &view.sets {
            let ds = set
                .difficulties
                .iter()
                .map(|d| {
                    let on = view.pick.as_ref().is_some_and(|p| {
                        p.characteristic == set.characteristic && p.difficulty == d.difficulty
                    });
                    (
                        d.difficulty.clone(),
                        difficulty_name(&d.difficulty),
                        d.label.clone(),
                        on,
                    )
                })
                .collect();
            rows.push((set.characteristic.clone(), ds));
        }
        let mut h = 10.0 + 20.0 + 6.0;
        let mut placed = Vec::new();
        // Each characteristic's header y.
        let mut headers = Vec::with_capacity(rows.len());
        for (ci, (_, ds)) in rows.iter().enumerate() {
            h += if ci > 0 { 8.0 } else { 0.0 };
            headers.push(h);
            h += 16.0 + 4.0;
            let mut x = 12.0;
            let mut line_h = 0.0f32;
            for (di, (_, name, label, _)) in ds.iter().enumerate() {
                let bw = text_width(ui, name, &df).max(label.as_deref().map_or(0.0, |l| {
                    text_width(ui, l, &font(10.0, Weight::Regular)).min(140.0)
                })) + 20.0
                    + 2.0;
                let bh = if label.is_some() { 40.0 } else { 28.0 };
                if x + bw > w - 12.0 && x > 12.0 {
                    x = 12.0;
                    h += line_h + 6.0;
                    line_h = 0.0;
                }
                placed.push((ci, di, x, h, bw, bh));
                x += bw + 6.0;
                line_h = line_h.max(bh);
            }
            h += line_h;
        }
        h += 12.0;
        let bar_top = screen.bottom() - style::BAR_H;
        let rect = Rect::from_min_size(
            pos2(
                (screen.left() + style::GUTTER + 100.0)
                    .min(screen.right() - w - 8.0)
                    .max(8.0),
                bar_top - 8.0 - h,
            ),
            vec2(w, h),
        );
        self.places.picker.push(rect);
        egui::Area::new(Id::unique("picker"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::CLICK);
                glass(ui, rect, style::RADIUS_S, style::PANEL);
                let title = ui.painter().text(
                    rect.min + vec2(12.0, 10.0),
                    Align2::LEFT_TOP,
                    "Difficulty",
                    tf.clone(),
                    style::TEXT,
                );
                if let Some(p) = view.pick.as_ref().filter(|p| !p.requested) {
                    ui.painter().text(
                        pos2(title.right() + 4.0, title.bottom()),
                        Align2::LEFT_BOTTOM,
                        format!("(the hardest of {})", p.characteristic),
                        font(11.0, Weight::Regular),
                        style::DIM,
                    );
                }
                for (ci, (ch, _)) in rows.iter().enumerate() {
                    ui.painter().text(
                        rect.min + vec2(12.0, headers[ci]),
                        Align2::LEFT_TOP,
                        ch.to_uppercase(),
                        font(11.0, Weight::Regular),
                        style::DIM,
                    );
                    for &(_, di, x, yy, bw, bh) in placed.iter().filter(|p| p.0 == ci) {
                        let (diff, name, label, on) = &rows[ci].1[di];
                        let br = Rect::from_min_size(rect.min + vec2(x, yy), vec2(bw, bh));
                        let color = difficulty_color(diff);
                        let resp =
                            ui.interact(br, Id::unique("pick").with(ci).with(di), Sense::CLICK);
                        let fill = if *on {
                            color
                        } else {
                            color.gamma_multiply(if resp.hovered() { 0.32 } else { 0.18 })
                        };
                        ui.painter().rect_filled(br, 8.0, fill);
                        ui.painter().rect_stroke(
                            br,
                            8.0,
                            Stroke::new(1.0, color.gamma_multiply(0.7)),
                            StrokeKind::Inside,
                        );
                        ui.painter().text(
                            br.left_top() + vec2(10.0, 5.0),
                            Align2::LEFT_TOP,
                            name,
                            df.clone(),
                            style::TEXT,
                        );
                        if let Some(l) = label {
                            let lf = font(10.0, Weight::Regular);
                            ui.painter().text(
                                br.left_top() + vec2(10.0, 22.0),
                                Align2::LEFT_TOP,
                                ellipsize(ui, l, &lf, 140.0),
                                lf,
                                style::DIM,
                            );
                        }
                        if resp.clicked() {
                            self.picker_open = false;
                            if !*on {
                                actions.push(Action::Difficulty {
                                    mode: rows[ci].0.clone(),
                                    difficulty: diff.clone(),
                                });
                            }
                        }
                    }
                }
            });
    }

    /// #settingsContainer. At most 640 px wide it spans the gutters, its tabs a scrolling strip over the pane.
    fn settings_panel(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        let phone = screen.width() <= 640.0;
        let w = if phone {
            screen.width() - 2.0 * style::GUTTER
        } else {
            620f32.min(screen.width() - 2.0 * style::GUTTER)
        };
        let h = if phone {
            560f32.min(screen.height() - style::BAR_H - 32.0).max(200.0)
        } else {
            580f32.min(screen.height() - style::BAR_H - 40.0).max(200.0)
        };
        let rect = Rect::from_min_size(
            pos2(
                screen.right() - style::GUTTER - w,
                screen.bottom() - style::BAR_H - 12.0 - h,
            ),
            vec2(w, h),
        );
        if view.map_view.is_none() && self.tab == Tab::MapView {
            self.tab = Tab::Camera;
        }
        // The Cinema / Chroma tab only shows on such maps: on another map the panel leaves it for Graphics and opens it
        // again on the next such map (until another tab is chosen).
        for (tab, on) in [
            (Tab::Page("cinema"), view.cinema_map),
            (Tab::Page("chroma"), view.chroma_map),
        ] {
            if !on && self.tab == tab {
                self.tab = Tab::Page("graphics");
                self.tab_pending = Some(tab);
            } else if on && self.tab_pending == Some(tab) {
                self.tab = tab;
                self.tab_pending = None;
            }
        }
        self.places.panels.push(rect);
        // Not Id::unique("settings"): that is the bar's button, and one id in two layers in a frame trips egui's debug
        // assert (release builds give the button the panel's rect).
        egui::Area::new(Id::unique("settings-panel"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                focus::begin_panel();
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::CLICK);
                glass(ui, rect, style::RADIUS, style::PANEL);
                ui.painter().text(
                    pos2(rect.left() + 18.0, rect.top() + 26.0),
                    Align2::LEFT_CENTER,
                    "Settings",
                    font(15.0, Weight::Bold),
                    style::TEXT,
                );
                widgets::probe(ui, || "panel:settings".to_owned(), rect, None);
                let close = Rect::from_min_size(
                    pos2(rect.right() - 10.0 - 32.0, rect.top() + 10.0),
                    vec2(32.0, 32.0),
                );
                let cr = ui.interact(close, Id::unique("settings-close"), Sense::CLICK);
                ui.painter().rect_filled(
                    close,
                    9.0,
                    if cr.hovered() {
                        style::HOVER
                    } else {
                        Color32::TRANSPARENT
                    },
                );
                self.icons.paint(
                    ui,
                    "xmark",
                    Rect::from_center_size(close.center(), vec2(16.0, 16.0)),
                    style::TEXT,
                );
                if cr.clicked() {
                    self.settings_open = false;
                }
                let banner_h = match view.map_settings.clone() {
                    Some(ms) => self.map_settings_banner(ui, rect, rect.top() + 52.0, &ms, actions),
                    None => 0.0,
                };
                let ty0 = rect.top() + 52.0 + banner_h + 4.0;
                let shown_tabs: Vec<(Tab, &'static panes::Pane)> = tabs()
                    .into_iter()
                    .filter(|(t, _)| {
                        (*t != Tab::MapView || view.map_view.is_some())
                            && (*t != Tab::Page("cinema") || view.cinema_map)
                            && (*t != Tab::Page("chroma") || view.chroma_map)
                    })
                    .collect();
                if phone {
                    let strip = Rect::from_min_max(
                        pos2(rect.left() + 10.0, ty0),
                        pos2(rect.right() - 10.0, ty0 + 36.0),
                    );
                    widgets::probe(ui, || "tabs:clip".to_owned(), strip, None);
                    let mut strip_ui = ui.new_child(egui::UiBuilder::new().max_rect(strip));
                    egui::ScrollArea::horizontal()
                        .id_salt("settings-tabs-strip")
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(&mut strip_ui, |ui| {
                            let mut tx = ui.cursor().left();
                            let top = ui.cursor().top();
                            let f = font(13.0, Weight::Semibold);
                            for (tab, p) in &shown_tabs {
                                let tw = 10.0 + 16.0 + 6.0 + text_width(ui, p.label, &f) + 10.0;
                                let tr = Rect::from_min_size(pos2(tx, top), vec2(tw, 32.0));
                                tx += tw + 4.0;
                                let resp =
                                    ui.interact(tr, Id::unique("tab").with(p.label), Sense::CLICK);
                                let on = self.tab == *tab;
                                widgets::probe(ui, || format!("tab:{}", p.id), tr, Some(on));
                                ui.painter().rect_filled(
                                    tr,
                                    10.0,
                                    if on {
                                        rgba(255, 255, 255, 0.1)
                                    } else if resp.hovered() {
                                        rgba(255, 255, 255, 0.06)
                                    } else {
                                        Color32::TRANSPARENT
                                    },
                                );
                                if on {
                                    ui.painter().with_clip_rect(tr).rect_filled(
                                        Rect::from_min_max(
                                            pos2(tr.left(), tr.bottom() - 2.0),
                                            tr.max,
                                        ),
                                        0.0,
                                        style::ACCENT,
                                    );
                                }
                                let fg = if on {
                                    Color32::WHITE
                                } else if resp.hovered() {
                                    style::TEXT
                                } else {
                                    style::DIM
                                };
                                self.icons.paint(
                                    ui,
                                    p.icon,
                                    Rect::from_min_size(
                                        pos2(tr.left() + 10.0, tr.center().y - 8.0),
                                        vec2(16.0, 16.0),
                                    ),
                                    fg,
                                );
                                ui.painter().text(
                                    pos2(tr.left() + 32.0, tr.center().y),
                                    Align2::LEFT_CENTER,
                                    p.label,
                                    f.clone(),
                                    fg,
                                );
                                if resp.clicked() {
                                    self.tab = *tab;
                                    self.tab_chosen = true;
                                    self.tab_pending = None;
                                    self.select_open = None;
                                }
                            }
                            ui.allocate_space(vec2(tx - ui.cursor().left(), 32.0));
                        });
                } else {
                    // The tabs' spacing closes up in a short panel (34 px rows down to 22), past that the column scrolls.
                    let column = Rect::from_min_max(
                        pos2(rect.left() + 8.0, ty0),
                        pos2(rect.left() + 142.0, rect.bottom() - 12.0),
                    );
                    let pitch =
                        (column.height() / shown_tabs.len().max(1) as f32).clamp(24.0, 36.0);
                    widgets::probe(ui, || "tabs:clip".to_owned(), column, None);
                    let mut tabs_ui = ui.new_child(egui::UiBuilder::new().max_rect(column));
                    egui::ScrollArea::vertical()
                        .id_salt("settings-tabs")
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(&mut tabs_ui, |ui| {
                            let mut ty = ui.cursor().top();
                            let count = shown_tabs.len();
                            for (tab, p) in shown_tabs {
                                let (label, icon) = (p.label, p.icon);
                                let tr = Rect::from_min_size(
                                    pos2(column.left(), ty),
                                    vec2(134.0, pitch - 2.0),
                                );
                                ty += pitch;
                                let resp =
                                    ui.interact(tr, Id::unique("tab").with(label), Sense::CLICK);
                                let on = self.tab == tab;
                                widgets::probe(ui, || format!("tab:{}", p.id), tr, Some(on));
                                let bg = if on {
                                    rgba(255, 255, 255, 0.1)
                                } else if resp.hovered() {
                                    rgba(255, 255, 255, 0.06)
                                } else {
                                    Color32::TRANSPARENT
                                };
                                ui.painter().rect_filled(tr, 10.0, bg);
                                if on {
                                    ui.painter().with_clip_rect(tr).rect_filled(
                                        Rect::from_min_size(tr.min, vec2(3.0, tr.height())),
                                        0.0,
                                        style::ACCENT,
                                    );
                                }
                                let fg = if on {
                                    Color32::WHITE
                                } else if resp.hovered() {
                                    style::TEXT
                                } else {
                                    style::DIM
                                };
                                self.icons.paint(
                                    ui,
                                    icon,
                                    Rect::from_min_size(
                                        pos2(tr.left() + 10.0, tr.center().y - 8.0),
                                        vec2(16.0, 16.0),
                                    ),
                                    fg,
                                );
                                ui.painter().text(
                                    pos2(tr.left() + 36.0, tr.center().y),
                                    Align2::LEFT_CENTER,
                                    label,
                                    font(13.0, Weight::Semibold),
                                    fg,
                                );
                                let keys = focus::item(ui, resp.id, tr, 10.0, resp.clicked());
                                if resp.clicked() || keys.activate() {
                                    self.tab = tab;
                                    self.tab_chosen = true;
                                    self.tab_pending = None;
                                    self.select_open = None;
                                }
                            }
                            ui.allocate_space(vec2(134.0, pitch * count as f32));
                        });
                }
                let pane = if phone {
                    Rect::from_min_max(
                        pos2(rect.left() + 8.0, ty0 + 40.0),
                        pos2(rect.right() - 8.0, rect.bottom() - 16.0),
                    )
                } else {
                    Rect::from_min_max(
                        pos2(rect.left() + 154.0, rect.top() + 52.0 + banner_h),
                        pos2(rect.right() - 12.0, rect.bottom() - 16.0),
                    )
                };
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(pane));
                egui::ScrollArea::vertical()
                    .id_salt("settings-pane")
                    .auto_shrink([false, false])
                    .show(&mut child, |ui| {
                        self.pane(ui, view, s, actions);
                    });
                // A section's Reset, with Undo, for 8 s.
                if self
                    .panel_toast
                    .as_ref()
                    .is_some_and(|t| t.2.elapsed().as_secs_f32() > 8.0)
                {
                    self.panel_toast = None;
                }
                if let Some((text, before, _)) = self.panel_toast.clone() {
                    let f = font(12.0, Weight::Regular);
                    let tw = text_width(ui, &text, &f).min(rect.width() - 120.0);
                    let bw = text_width(ui, "Undo", &f) + 24.0;
                    let w = tw + bw + 30.0;
                    let tr = Rect::from_min_size(
                        pos2(rect.center().x - w / 2.0, rect.bottom() - 14.0 - 40.0),
                        vec2(w, 40.0),
                    );
                    let p = ui.painter().clone().with_layer_id(egui::LayerId::new(
                        egui::Order::Tooltip,
                        Id::unique("panel-toast"),
                    ));
                    p.rect_filled(tr, 12.0, Color32::from_rgb(0x22, 0x22, 0x2c));
                    p.rect_stroke(
                        tr,
                        12.0,
                        Stroke::new(1.0, style::BORDER),
                        StrokeKind::Inside,
                    );
                    p.text(
                        pos2(tr.left() + 12.0, tr.center().y),
                        Align2::LEFT_CENTER,
                        ellipsize(ui, &text, &f, tw),
                        f.clone(),
                        style::TEXT,
                    );
                    let br = Rect::from_min_size(
                        pos2(tr.right() - 8.0 - bw, tr.center().y - 14.0),
                        vec2(bw, 28.0),
                    );
                    let resp = ui.interact(br, Id::unique("panel-toast-undo"), Sense::CLICK);
                    p.rect_filled(
                        br,
                        14.0,
                        if resp.hovered() {
                            rgba(255, 255, 255, 0.16)
                        } else {
                            rgba(255, 255, 255, 0.08)
                        },
                    );
                    p.text(br.center(), Align2::CENTER_CENTER, "Undo", f, style::TEXT);
                    widgets::probe(ui, || "toast:undo".to_owned(), br, None);
                    widgets::probe(
                        ui,
                        || format!("toast:{}", text.chars().take(60).collect::<String>()),
                        tr,
                        None,
                    );
                    if resp.clicked() {
                        for (k, v) in before {
                            actions.push(Action::Set(k, v));
                        }
                        self.panel_toast = None;
                    }
                }
                focus::end_panel();
                if focus::tabbed() {
                    self.select_open = None;
                }
            });
    }

    fn pane(&mut self, ui: &mut egui::Ui, view: &View, s: &Settings, actions: &mut Vec<Action>) {
        widgets::probe(ui, || "pane".to_owned(), ui.clip_rect(), None);
        let width = ui.available_width();
        let mut y = ui.cursor().top() + 4.0;
        let left = ui.cursor().left();
        let h3 = |ui: &egui::Ui, y: &mut f32, title: &str| {
            *y += 10.0;
            section(ui, pos2(left + 10.0, *y), title);
            *y += 22.0;
        };
        let row_rect = |y: &mut f32| {
            let r = Rect::from_min_size(pos2(left, *y), vec2(width, ROW_H));
            *y += ROW_H + 2.0;
            r
        };
        let control = |r: Rect, w: f32| {
            Rect::from_min_size(
                pos2(r.right() - 10.0 - w, r.center().y - 12.0),
                vec2(w, 24.0),
            )
        };
        // The rows a map's settings request or Vivify content holds: tagged, their control locked.
        let ms = view.map_settings.clone();
        let tab_id: &'static str = match self.tab {
            Tab::MapView => "mapview",
            Tab::Camera => "camera",
            Tab::Audio => "audio",
            Tab::Files => "files",
            Tab::Page(id) => id,
        };
        self.pane_ms = ms.clone();
        self.pane_tab = tab_id;
        let held = |ui: &egui::Ui, key: &str, label: Rect| -> bool {
            let tag = banner::row_tag(ms.as_deref(), s, key, tab_id);
            if let Some(t) = &tag {
                banner::paint_tag(ui, label, t, Id::unique("map-tag").with(key));
            }
            tag.is_some_and(|t| t.2)
        };
        let toggle = |ui: &egui::Ui,
                      y: &mut f32,
                      key: &str,
                      label: &str,
                      tip: &str,
                      actions: &mut Vec<Action>| {
            let r = row_rect(y);
            let lr = row(ui, r, label);
            let locked = held(ui, key, lr);
            if !locked {
                row_reset(ui, lr, &[key], s, actions);
            }
            let on = s.truthy(key);
            let resp = ui
                .interact(r, Id::unique("row").with(key), Sense::CLICK)
                .on_hover_text(tip);
            // The switch senses clicks on top of the row: either one toggles.
            let sw =
                switch(ui, control(r, 38.0), Id::unique("switch").with(key), on).on_hover_text(tip);
            widgets::probe(ui, || format!("switch:{key}"), control(r, 38.0), Some(on));
            widgets::probe(ui, || format!("label:{key}"), lr, Some(on));
            let keys = focus::item(
                ui,
                sw.id,
                Rect::from_center_size(control(r, 38.0).center(), vec2(38.0, 22.0)).expand(1.0),
                12.0,
                resp.clicked() || sw.clicked(),
            );
            if locked {
                banner::dim(ui, control(r, 38.0));
            } else if resp.clicked() || sw.clicked() || keys.space() {
                actions.push(Action::Set(key.into(), Json::Bool(!on)));
            }
        };
        let slider = |ui: &egui::Ui,
                      y: &mut f32,
                      key: &str,
                      label: &str,
                      tip: &str,
                      min: f64,
                      max: f64,
                      step: f64,
                      actions: &mut Vec<Action>| {
            let r = row_rect(y);
            // The row's title, sensed under its controls.
            if !tip.is_empty() {
                let _ = ui
                    .interact(r, Id::unique("range-row").with(key), Sense::hover())
                    .on_hover_text(tip);
            }
            let (lr, sw) = range_row(ui, r, label);
            let locked = held(ui, key, lr);
            if !locked {
                row_reset(ui, lr, &[key], s, actions);
            }
            let v = s.num(key);
            let text = format!(
                "{}{}",
                s.get(key).map_or_else(String::new, |j| j.to_js_string()),
                bsr_shell::settings::unit(key)
            );
            ui.painter().text(
                pos2(r.right() - 10.0, r.center().y),
                Align2::RIGHT_CENTER,
                text,
                font(12.0, Weight::Regular),
                style::DIM,
            );
            let sr = Rect::from_min_size(
                pos2(r.right() - 10.0 - 42.0 - 12.0 - sw, r.center().y - 12.0),
                vec2(sw, 24.0),
            );
            widgets::probe(ui, || format!("range:{key}"), sr, None);
            let nv = range(
                ui,
                sr,
                Id::unique("range").with(key),
                if v.is_finite() { v } else { min },
                min,
                max,
                step,
            );
            if locked {
                banner::dim(ui, sr);
            } else if let Some(nv) = nv {
                actions.push(Action::Set(key.into(), Json::str(&format!("{nv}"))));
            }
        };
        match self.tab {
            Tab::Files => {
                let f = font(13.0, Weight::Regular);
                let button = |ui: &egui::Ui,
                              icons: &mut Icons,
                              x: f32,
                              y: f32,
                              icon: &'static str,
                              label: &str,
                              id: &str,
                              tip: &str|
                 -> (f32, bool) {
                    let bw = 12.0 + 14.0 + 7.0 + text_width(ui, label, &f) + 14.0;
                    let br = Rect::from_min_size(pos2(x, y), vec2(bw, 30.0));
                    let r = pill(ui, br, Id::unique("files").with(id), "", false, 13.0)
                        .on_hover_text(tip);
                    icons.paint(
                        ui,
                        icon,
                        Rect::from_min_size(
                            pos2(br.left() + 12.0, br.center().y - 7.0),
                            vec2(14.0, 14.0),
                        ),
                        style::TEXT,
                    );
                    ui.painter().text(
                        pos2(br.left() + 12.0 + 14.0 + 7.0, br.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        f.clone(),
                        style::TEXT,
                    );
                    widgets::probe(ui, || format!("files:{id}"), br, None);
                    (bw, widgets::activated(&r))
                };
                h3(ui, &mut y, "Replays");
                if button(
                    ui,
                    &mut self.icons,
                    left + 10.0,
                    y,
                    "folder-open",
                    "Open replay files",
                    "open",
                    "Open a .bsor replay and its map .zip, or drop them here.",
                )
                .1
                {
                    actions.push(Action::FileDialog(crate::platform::FileDialog::OpenReplays));
                }
                y += 38.0;
                self.files_links(ui, &mut y, left, width, view, actions);
                h3(ui, &mut y, "Local maps");
                let (bw, pick) = button(
                    ui,
                    &mut self.icons,
                    left + 10.0,
                    y,
                    "folder-open",
                    "Select CustomLevels folder",
                    "pick",
                    "Choose your Beat Saber or maps folder; My maps lists it.",
                );
                if pick {
                    actions.push(Action::PickMapsFolder);
                }
                if button(
                    ui,
                    &mut self.icons,
                    left + 10.0 + bw + 6.0,
                    y,
                    "xmark",
                    "Clear selection",
                    "clear",
                    "Forget the chosen folder; the game's own is used again.",
                )
                .1
                {
                    actions.push(Action::ClearMapsFolder);
                }
                y += 36.0;
                let status = match (&view.my_maps.folder, view.my_maps.from) {
                    (Some(f), "game") => format!("The game's maps: {f}"),
                    (Some(f), _) => format!("Selected: {f}"),
                    (None, _) => "No CustomLevels folder selected.".to_owned(),
                };
                y += hint(
                    ui,
                    pos2(left + 10.0, y),
                    width - 20.0,
                    &status,
                    style::FAINT,
                ) + 6.0;
                h3(ui, &mut y, "Playlists");
                self.files_playlists(ui, &mut y, left, width, view, actions);
                h3(ui, &mut y, "Disk cache");
                let caps: [(u64, &str); 5] = [
                    (512, "512 MB"),
                    (1024, "1 GB"),
                    (2048, "2 GB"),
                    (4096, "4 GB"),
                    (8192, "8 GB"),
                ];
                let r = Rect::from_min_size(pos2(left, y), vec2(width, 36.0));
                row(ui, r, "Keep at most");
                let labels: Vec<&str> = caps.iter().map(|c| c.1).collect();
                let chosen = caps
                    .iter()
                    .position(|c| c.0 == view.cache_cap_mb)
                    .unwrap_or(2);
                let seg_w = labels
                    .iter()
                    .map(|l| text_width(ui, l, &font(12.0, Weight::Semibold)) + 24.0)
                    .sum::<f32>()
                    + 6.0;
                let (_, c) = segmented(
                    ui,
                    pos2(r.right() - 10.0 - seg_w, r.center().y - 14.0),
                    Id::unique("cache-cap"),
                    &labels,
                    chosen,
                    false,
                    12.0,
                );
                if let Some(i) = c {
                    actions.push(Action::CacheCap(caps[i].0));
                }
                y += 38.0;
                y += hint(ui, pos2(left + 10.0, y), width - 20.0, "Downloads stay on disk to load faster; past this size the longest unused go first.", style::FAINT) + 6.0;
                h3(ui, &mut y, "Settings");
                let (bw, export) = button(
                    ui,
                    &mut self.icons,
                    left + 10.0,
                    y,
                    "file-export",
                    "Export",
                    "export",
                    "Export settings to a file.",
                );
                if export {
                    actions.push(Action::FileDialog(
                        crate::platform::FileDialog::ExportSettings,
                    ));
                }
                if button(
                    ui,
                    &mut self.icons,
                    left + 10.0 + bw + 6.0,
                    y,
                    "file-import",
                    "Import",
                    "import",
                    "Import settings from a file.",
                )
                .1
                {
                    actions.push(Action::FileDialog(
                        crate::platform::FileDialog::ImportSettings,
                    ));
                }
                y += 38.0;
            }
            Tab::MapView | Tab::Camera | Tab::Audio | Tab::Page(_) => {
                // The page's rows for this tab (panes.rs); the hand-built tabs place their own widgets among them.
                let id = tab_id;
                let items: &'static [panes::Item] = match self.tab {
                    Tab::Page(_) => {
                        let Some((_, pane)) = tabs().into_iter().find(|(t, _)| *t == self.tab)
                        else {
                            return;
                        };
                        &pane.items
                    }
                    _ => panes::hand_built(id),
                };
                // Whether a tab a hint links to shows.
                let shown = |tab: &str| {
                    (tab != "cinema" || view.cinema_map)
                        && (tab != "chroma" || view.chroma_map)
                        && tabs().iter().any(|(_, p)| p.id == tab)
                };
                // The Replay data rows only for a replay with their data; their section goes with them.
                let replay_data_hidden = |controls: &[panes::Control]| {
                    controls.iter().any(|c| match c {
                        panes::Control::Check("showEyeTracking")
                        | panes::Control::Range {
                            key: "eyeTrackingSmoothing",
                            ..
                        } => !view.eye_tracking,
                        panes::Control::Check("showTreecks") => !view.tricks,
                        _ => false,
                    })
                };
                // The page splits the Sabers tab into inner tabs: its rows, and the ReeSabers section.
                let mut items = items;
                if id == "sabers" {
                    if let Some(v) = view.ree.clone() {
                        if self.ree.inner_tabs(ui, &mut y, left, &v) {
                            self.ree.tab(
                                ui,
                                &mut self.icons,
                                &mut self.hsv.open_select,
                                &mut y,
                                left,
                                width,
                                &v,
                                actions,
                            );
                            items = &[];
                        }
                    }
                }
                let mut skip = false;
                for (ii, item) in items.iter().enumerate() {
                    match item {
                        panes::Item::Header(t) => {
                            let section: Vec<&panes::Item> = items[ii + 1..]
                                .iter()
                                .take_while(|i| !matches!(i, panes::Item::Header(_)))
                                .collect();
                            skip = !section.iter().any(|i| match i {
                                panes::Item::Row { controls, .. } => !replay_data_hidden(controls),
                                panes::Item::Special(_) => true,
                                panes::Item::Hint {
                                    mod_tab: Some(m), ..
                                } => shown(m),
                                // A hand-built tab's sections of hints (Map view's Seeking).
                                panes::Item::Hint { .. } => !matches!(self.tab, Tab::Page(_)),
                                _ => false,
                            });
                            if skip {
                                continue;
                            }
                            let hy = y;
                            h3(ui, &mut y, t);
                            if self.scroll_section == Some(*t) {
                                self.scroll_section = None;
                                ui.scroll_to_rect(
                                    Rect::from_min_max(pos2(left, hy), pos2(left + width, y)),
                                    Some(egui::Align::TOP),
                                );
                            }
                            // .phoneOnly: the Speed row where the bar has no speed button.
                            if id == "playback"
                                && *t == "Playback"
                                && ui.ctx().content_rect().width() <= 640.0
                            {
                                let r = row_rect(&mut y);
                                let (_, sw) = range_row(ui, r, "Speed");
                                ui.painter().text(
                                    pos2(r.right() - 10.0, r.center().y),
                                    Align2::RIGHT_CENTER,
                                    format!("{}x", round_to_step(view.speed, 0.0001)),
                                    font(12.0, Weight::Regular),
                                    style::DIM,
                                );
                                let sr = Rect::from_min_size(
                                    pos2(r.right() - 10.0 - 42.0 - 12.0 - sw, r.center().y - 12.0),
                                    vec2(sw, 24.0),
                                );
                                widgets::probe(ui, || "range:phoneSpeed".to_owned(), sr, None);
                                if let Some(nv) = range(
                                    ui,
                                    sr,
                                    Id::unique("range-phone-speed"),
                                    view.speed,
                                    0.0,
                                    2.0,
                                    0.01,
                                ) {
                                    actions.push(Action::Speed(nv));
                                }
                            }
                            if id == "chroma" && *t == "Chroma" && !view.chroma_status.is_empty() {
                                y += widgets::hint(
                                    ui,
                                    pos2(left + 10.0, y + 2.0),
                                    width - 20.0,
                                    &view.chroma_status,
                                    style::FAINT,
                                ) + 8.0;
                                let st = Rect::from_min_size(
                                    pos2(left + 10.0, y - 16.0),
                                    vec2(width - 20.0, 14.0),
                                );
                                widgets::probe(
                                    ui,
                                    || {
                                        format!(
                                            "chroma:status:{}",
                                            view.chroma_status.chars().take(60).collect::<String>()
                                        )
                                    },
                                    st,
                                    None,
                                );
                            }
                            // The section's Reset while a row it doesn't hold for a map differs from its default. Selects
                            // apply last: a preset select re-applies what it stands for.
                            let mut keys: Vec<(bool, String)> = section
                                .iter()
                                .flat_map(|i| match i {
                                    panes::Item::Row { controls, .. } => controls
                                        .iter()
                                        .flat_map(|c| {
                                            control_keys(c).into_iter().map(move |k| {
                                                (matches!(c, panes::Control::Select { .. }), k)
                                            })
                                        })
                                        .collect::<Vec<_>>(),
                                    panes::Item::Special(n) => panes::special_keys(n)
                                        .iter()
                                        .map(|k| (false, (*k).to_owned()))
                                        .collect(),
                                    _ => Vec::new(),
                                })
                                .collect();
                            keys.sort_by_key(|(select, _)| *select);
                            let keys: Vec<String> = keys.into_iter().map(|(_, k)| k).collect();
                            let todo: Vec<String> = keys
                                .into_iter()
                                .filter(|k| {
                                    reset_changed(s, k)
                                        && !banner::row_tag(
                                            self.pane_ms.as_deref(),
                                            s,
                                            k,
                                            self.pane_tab,
                                        )
                                        .is_some_and(|t| t.2)
                                })
                                .collect();
                            if !todo.is_empty() {
                                let f = font(10.5, Weight::Regular);
                                let w = text_width(ui, "Reset", &f) + 16.0;
                                let rr = Rect::from_min_size(
                                    pos2(left + width - 10.0 - w, hy + 10.0),
                                    vec2(w, 18.0),
                                );
                                let resp = ui
                                    .interact(
                                        rr,
                                        Id::unique("section-reset").with(*t),
                                        Sense::CLICK,
                                    )
                                    .on_hover_text(format!("Reset \"{t}\" to its defaults"));
                                ui.painter().rect_filled(
                                    rr,
                                    6.0,
                                    if resp.hovered() {
                                        rgba(232, 49, 125, 0.3)
                                    } else {
                                        rgba(255, 255, 255, 0.07)
                                    },
                                );
                                ui.painter().text(
                                    rr.center(),
                                    Align2::CENTER_CENTER,
                                    "Reset",
                                    f,
                                    if resp.hovered() {
                                        Color32::WHITE
                                    } else {
                                        style::DIM
                                    },
                                );
                                widgets::probe(ui, || format!("sectionReset:{t}"), rr, None);
                                let keys = focus::item(ui, resp.id, rr, 6.0, resp.clicked());
                                if resp.clicked() || keys.activate() {
                                    let before: Vec<(String, Json)> = todo
                                        .iter()
                                        .map(|k| {
                                            (k.clone(), s.get(k).cloned().unwrap_or(Json::Null))
                                        })
                                        .collect();
                                    for k in &todo {
                                        actions.push(Action::Set(k.clone(), reset_value(k)));
                                    }
                                    let n = todo.len();
                                    self.panel_toast = Some((
                                        format!(
                                            "\"{t}\" back to its defaults ({n} setting{}).",
                                            if n > 1 { "s" } else { "" }
                                        ),
                                        before,
                                        Instant::now(),
                                    ));
                                }
                            }
                        }
                        _ if skip => {}
                        panes::Item::Special(name) => {
                            self.special(ui, &mut y, name, left, width, view, s, actions)
                        }
                        panes::Item::Hint {
                            segs,
                            mod_tab,
                            only,
                        } => {
                            if mod_tab.is_some_and(|m| !shown(m)) {
                                continue;
                            }
                            if only.is_some_and(|o| !o.shows(view.preview, view.notes == "zen")) {
                                continue;
                            }
                            y += 4.0;
                            let (h, goto) =
                                self.page_hint(ui, pos2(left + 10.0, y), width - 20.0, segs);
                            y += h + 6.0;
                            if let Some(tab) = goto.filter(|t| shown(t)) {
                                if let Some((t, _)) = tabs().into_iter().find(|(_, p)| p.id == tab)
                                {
                                    self.tab = t;
                                    self.tab_chosen = true;
                                }
                            }
                        }
                        panes::Item::Row {
                            label,
                            tip,
                            jump,
                            when,
                            only,
                            controls,
                        } => {
                            // The jump rows only for their jump type; the distance row also under Recorded.
                            if jump.is_some_and(|j| {
                                !(s.is("noteJumpType", j)
                                    || (j == "distance" && s.is("noteJumpType", "replay")))
                            }) {
                                continue;
                            }
                            if only.is_some_and(|o| !o.shows(view.preview, view.notes == "zen")) {
                                continue;
                            }
                            if when.is_some_and(|w| !w.shows(&|k| s.truthy(k), &|k, v| s.is(k, v)))
                                || replay_data_hidden(controls)
                            {
                                continue;
                            }
                            // The Override and Preset rows show at 0.4 and take no input while Override default colors
                            // is off.
                            let details_off = !s.truthy("colorOverride")
                                && controls.iter().any(|c| {
                                    matches!(
                                        c,
                                        panes::Control::Select {
                                            key: "colorOverrideType" | "colorPreset",
                                            ..
                                        }
                                    )
                                });
                            let opacity_before = ui.opacity();
                            let actions_before = actions.len();
                            if details_off {
                                ui.set_opacity(opacity_before * 0.4);
                            }
                            for (k, c) in controls.iter().enumerate() {
                                let label: &str = if k == 0 { label } else { "  Colour" };
                                match c {
                                    panes::Control::Check(key) => {
                                        toggle(ui, &mut y, key, label, tip, actions)
                                    }
                                    panes::Control::Range {
                                        key,
                                        min,
                                        max,
                                        step,
                                    } => slider(
                                        ui, &mut y, key, label, tip, *min, *max, *step, actions,
                                    ),
                                    panes::Control::Select {
                                        key: "colorPreset", ..
                                    } => self.color_preset(
                                        ui, &mut y, left, width, s, label, tip, actions,
                                    ),
                                    panes::Control::Select { key, options } => self.select(
                                        ui, &mut y, left, width, s, key, label, tip, options,
                                        actions,
                                    ),
                                    panes::Control::Jd => {
                                        // Marks: the map's default (a click uses it), the NJS events' effective JD in red.
                                        let r = row_rect(&mut y);
                                        if !tip.is_empty() {
                                            let _ = ui
                                                .interact(
                                                    r,
                                                    Id::unique("range-row").with("jd"),
                                                    Sense::hover(),
                                                )
                                                .on_hover_text(*tip);
                                        }
                                        let (_, sw) = range_row(ui, r, label);
                                        let jd = view.jd.clone().unwrap_or_default();
                                        ui.painter().text(
                                            pos2(r.right() - 10.0, r.center().y),
                                            Align2::RIGHT_CENTER,
                                            if view.jd.is_some() {
                                                jd.label.as_str()
                                            } else {
                                                "-"
                                            },
                                            font(12.0, Weight::Regular),
                                            style::DIM,
                                        );
                                        let sr = Rect::from_min_size(
                                            pos2(
                                                r.right() - 10.0 - 42.0 - 12.0 - sw,
                                                r.center().y - 15.0,
                                            ),
                                            vec2(sw, 22.0),
                                        );
                                        widgets::probe(ui, || "range:jd".to_owned(), sr, None);
                                        let (min, max) = (5.0, 50.0);
                                        if let Some(v) = range(
                                            ui,
                                            sr,
                                            Id::unique("jd"),
                                            jd.value.clamp(min, max),
                                            min,
                                            max,
                                            0.2,
                                        ) {
                                            if view.jd.is_some() {
                                                actions.push(Action::JdInput(v));
                                            }
                                        }
                                        // 8 px in from the slider's ends, under it.
                                        let mark_x = |v: f64| {
                                            sr.left()
                                                + 8.0
                                                + (sr.width() - 16.0)
                                                    * ((v - min) / (max - min)).clamp(0.0, 1.0)
                                                        as f32
                                        };
                                        let my = sr.bottom() - 2.0;
                                        if let Some(d) = jd.default {
                                            let x = mark_x(d);
                                            ui.painter().line_segment(
                                                [pos2(x, my), pos2(x, my + 5.0)],
                                                Stroke::new(1.0, style::FAINT),
                                            );
                                            let pf = font(10.0, Weight::Regular);
                                            let text = bsr_shell::json::js_to_fixed(d, 2);
                                            let tw = text_width(ui, &text, &pf);
                                            let pr = Rect::from_min_size(
                                                pos2(x - tw / 2.0, my + 4.0),
                                                vec2(tw, 12.0),
                                            );
                                            let pr_resp = ui.interact(pr, Id::unique("jd-default"), Sense::CLICK).on_hover_text("The map's default jump distance (click to use it)");
                                            ui.painter().text(
                                                pr.center(),
                                                Align2::CENTER_CENTER,
                                                &text,
                                                pf,
                                                if pr_resp.hovered() {
                                                    style::ACCENT
                                                } else {
                                                    style::DIM
                                                },
                                            );
                                            widgets::probe(
                                                ui,
                                                || "jd:default".to_owned(),
                                                pr,
                                                None,
                                            );
                                            if pr_resp.clicked() {
                                                actions.push(Action::JdDefault);
                                            }
                                        }
                                        if let Some(v) = jd.vnjs {
                                            let x = mark_x(v);
                                            let red = Color32::from_rgb(0xff, 0x6b, 0x6b);
                                            ui.painter().line_segment(
                                                [pos2(x, my), pos2(x, my + 5.0)],
                                                Stroke::new(1.0, red),
                                            );
                                            ui.painter().text(
                                                pos2(x, sr.top() - 2.0),
                                                Align2::CENTER_BOTTOM,
                                                bsr_shell::json::js_to_fixed(v, 2),
                                                font(10.0, Weight::Regular),
                                                red,
                                            );
                                        }
                                    }
                                    panes::Control::Color(key) => {
                                        let r = row_rect(&mut y);
                                        let lr = row(ui, r, label);
                                        let locked = held(ui, key, lr);
                                        if !locked {
                                            row_reset(ui, lr, &[key], s, actions);
                                        }
                                        let hex =
                                            s.get(key).map(Json::to_js_string).unwrap_or_default();
                                        let h = hex.trim_start_matches('#');
                                        let byte = |i: usize| {
                                            h.get(i..i + 2)
                                                .and_then(|b| u8::from_str_radix(b, 16).ok())
                                                .unwrap_or(0)
                                        };
                                        let mut rgb = [byte(0), byte(2), byte(4)];
                                        let cr = control(r, 44.0);
                                        widgets::probe(ui, || format!("color:{key}"), cr, None);
                                        let changed = if locked {
                                            ui.painter().rect_filled(
                                                cr.shrink2(vec2(4.0, 2.0)),
                                                4.0,
                                                Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                                            );
                                            banner::dim(ui, cr);
                                            false
                                        } else {
                                            widgets::colour_input(ui, cr, &mut rgb)
                                        };
                                        if changed {
                                            actions.push(Action::Set(
                                                (*key).into(),
                                                Json::str(&format!(
                                                    "#{:02x}{:02x}{:02x}",
                                                    rgb[0], rgb[1], rgb[2]
                                                )),
                                            ));
                                        }
                                        if !tip.is_empty() {
                                            let _ = ui
                                                .interact(
                                                    r,
                                                    Id::unique("color-row").with(key),
                                                    Sense::hover(),
                                                )
                                                .on_hover_text(*tip);
                                        }
                                    }
                                    panes::Control::HlPaint { key, options } => self.hl_paint(
                                        ui, &mut y, left, width, s, key, label, tip, options,
                                        actions,
                                    ),
                                }
                            }
                            if details_off {
                                ui.set_opacity(opacity_before);
                                actions.truncate(actions_before);
                                if self
                                    .select_open
                                    .as_deref()
                                    .is_some_and(|k| k == "colorOverrideType" || k == "colorPreset")
                                {
                                    self.select_open = None;
                                }
                            }
                            if id == "cinema"
                                && controls
                                    .iter()
                                    .any(|c| matches!(c, panes::Control::Check("cinemaVideos")))
                            {
                                self.cinema_extras(ui, &mut y, left, width, view, actions);
                            }
                        }
                    }
                }
                if id == "hitscores" {
                    self.hsv
                        .tab(ui, &mut self.icons, &mut y, left, width, view, s, actions);
                }
                // The app's own display rows (the browser paces the page).
                if id == "graphics" {
                    h3(ui, &mut y, "Display (this app)");
                    let r = row_rect(&mut y);
                    let lr = row(ui, r, "VSync");
                    let tip = "On syncs frames to the display; Off draws more frames.";
                    let resp = ui
                        .interact(r, Id::unique("row").with("appVsync"), Sense::CLICK)
                        .on_hover_text(tip);
                    let sw = switch(
                        ui,
                        control(r, 38.0),
                        Id::unique("switch").with("appVsync"),
                        view.vsync,
                    )
                    .on_hover_text(tip);
                    widgets::probe(
                        ui,
                        || "switch:appVsync".to_owned(),
                        control(r, 38.0),
                        Some(view.vsync),
                    );
                    widgets::probe(ui, || "label:appVsync".to_owned(), lr, Some(view.vsync));
                    let keys = focus::item(
                        ui,
                        sw.id,
                        Rect::from_center_size(control(r, 38.0).center(), vec2(38.0, 22.0))
                            .expand(1.0),
                        12.0,
                        resp.clicked() || sw.clicked(),
                    );
                    if resp.clicked() || sw.clicked() || keys.space() {
                        actions.push(Action::Vsync(!view.vsync));
                    }
                    if !view.present.is_empty() {
                        y += hint(
                            ui,
                            pos2(left + 10.0, y),
                            width - 20.0,
                            &view.present,
                            style::FAINT,
                        ) + 6.0;
                    }
                }
            }
        }
        let used = y - ui.cursor().top() + 12.0;
        ui.allocate_space(vec2(width, used.max(0.0)));
    }

    /// The Cinema tab's status line and video offset, under its Video row.
    fn cinema_extras(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        left: f32,
        width: f32,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let c = view.cinema.clone().unwrap_or_default();
        if !c.status.is_empty() {
            *y += widgets::hint(
                ui,
                pos2(left + 10.0, *y + 2.0),
                width - 20.0,
                &c.status,
                style::FAINT,
            ) + 8.0;
            let st = Rect::from_min_size(pos2(left + 10.0, *y - 16.0), vec2(width - 20.0, 14.0));
            widgets::probe(
                ui,
                || {
                    format!(
                        "cinema:status:{}",
                        c.status.chars().take(60).collect::<String>()
                    )
                },
                st,
                None,
            );
        }
        let r = Rect::from_min_size(pos2(left, *y), vec2(width, 36.0));
        *y += 38.0;
        row(ui, r, "Video offset");
        ui.painter().text(
            pos2(r.right() - 10.0, r.center().y),
            Align2::RIGHT_CENTER,
            &c.offset,
            font(12.0, Weight::Regular),
            style::DIM,
        );
        widgets::probe(ui, || format!("cinema:offset:{}", c.offset), r, None);
        let steps = [
            ("−1 s", -1000.0),
            ("−100", -100.0),
            ("−20", -20.0),
            ("Reset", 0.0),
            ("+20", 20.0),
            ("+100", 100.0),
            ("+1 s", 1000.0),
        ];
        let labels: Vec<&str> = steps.iter().map(|s| s.0).collect();
        let (seg, clicked) = widgets::segmented_wrap(
            ui,
            pos2(left + 10.0, *y),
            Id::unique("cinema-offset"),
            &labels,
            usize::MAX,
            false,
            12.0,
            width - 20.0,
        );
        if let Some(i) = clicked {
            actions.push(Action::CinemaOffset(steps[i].1));
        }
        *y = seg.bottom() + 8.0;
    }

    /// A pane's hint (index.html's `<p class="hint">`), laid out word by word for its tab links. Returns the height and
    /// the tab of the link clicked.
    fn page_hint(
        &mut self,
        ui: &egui::Ui,
        at: egui::Pos2,
        width: f32,
        segs: &[panes::HintSeg],
    ) -> (f32, Option<&'static str>) {
        let line = (11.0f32 * 1.35).round();
        let (mut x, mut y) = (at.x, at.y);
        let mut clicked = None;
        let space = text_width(ui, " ", &font(11.0, Weight::Regular));
        for (si, seg) in segs.iter().enumerate() {
            let f = font(
                11.0,
                if seg.bold {
                    Weight::Bold
                } else {
                    Weight::Regular
                },
            );
            let mut words: Vec<&str> = seg.text.split(' ').collect();
            // A part's leading / trailing space is the gap to its neighbour.
            if seg.text.starts_with(' ') {
                x += space;
            }
            words.retain(|w| !w.is_empty());
            for (wi, w) in words.iter().enumerate() {
                let ww = text_width(ui, w, &f);
                if x > at.x && x + ww > at.x + width {
                    x = at.x;
                    y += line;
                }
                let r = Rect::from_min_size(pos2(x, y), vec2(ww, line));
                if let Some(tab) = seg.goto {
                    let resp = ui.interact(
                        r.expand(1.0),
                        Id::unique(("hint-link", si, wi, tab)),
                        Sense::CLICK,
                    );
                    let hover = resp.hovered();
                    ui.painter().text(
                        pos2(x, y + line / 2.0),
                        Align2::LEFT_CENTER,
                        *w,
                        f.clone(),
                        if hover { Color32::WHITE } else { style::TEXT },
                    );
                    let uy = y + line / 2.0 + 6.5;
                    ui.painter().hline(
                        x..=x + ww,
                        uy,
                        Stroke::new(
                            1.0,
                            if hover {
                                style::ACCENT
                            } else {
                                rgba(255, 255, 255, 0.35)
                            },
                        ),
                    );
                    widgets::probe(ui, || format!("hintlink:{tab}"), r, None);
                    // The first word stands for the link in the panel's keyboard focus.
                    let keys = if wi == 0 {
                        focus::item(ui, resp.id, r.expand(1.0), 3.0, resp.clicked())
                    } else {
                        focus::Keys::default()
                    };
                    if resp.clicked() || keys.activate() {
                        clicked = Some(tab);
                    }
                } else {
                    ui.painter().text(
                        pos2(x, y + line / 2.0),
                        Align2::LEFT_CENTER,
                        *w,
                        f.clone(),
                        style::FAINT,
                    );
                }
                x += ww;
                if wi + 1 < words.len() || seg.text.ends_with(' ') {
                    x += space;
                }
            }
        }
        (y + line - at.y, clicked)
    }

    /// A hand-built tab's own widgets (panes::Item::Special) at their place among the page's rows.
    #[allow(clippy::too_many_arguments)]
    fn special(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        name: &str,
        left: f32,
        width: f32,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        let row_rect = |y: &mut f32| {
            let r = Rect::from_min_size(pos2(left, *y), vec2(width, ROW_H));
            *y += ROW_H + 2.0;
            r
        };
        match name {
            "mapview-notes" => {
                // The map preview's row only.
                if !view.preview {
                    return;
                }
                const CHOICES: [(&str, &str, &str); 3] = [
                    ("cut", "Auto-cut", "Every note cut perfectly on its beat"),
                    ("pass", "Pass-through", "The notes fly past untouched, as misses do"),
                    ("zen", "Zen Mode", "The game's Zen Mode: no notes, bombs, chains, arcs or walls; the light show alone"),
                ];
                let r = row_rect(y);
                let _ = ui
                    .interact(r, Id::unique("notes-row"), Sense::hover())
                    .on_hover_text("Cut every note, let them fly past, or hide them (Zen Mode).");
                row(ui, r, "Notes");
                let f = font(13.0, Weight::Semibold);
                let widths: Vec<f32> = CHOICES
                    .iter()
                    .map(|c| text_width(ui, c.1, &f) + 24.0)
                    .collect();
                let seg_w = widths.iter().sum::<f32>() + 6.0;
                // A pane too narrow for the label and the group puts the group on a line of its own.
                let fits = 10.0
                    + text_width(ui, "Notes", &font(13.0, Weight::Regular))
                    + 12.0
                    + seg_w
                    + 10.0
                    <= r.width();
                let line = if fits { r } else { row_rect(y) };
                let at = if fits {
                    pos2(r.right() - 10.0 - seg_w, r.center().y - 16.0)
                } else {
                    pos2(line.left() + 10.0, line.center().y - 16.0)
                };
                // Each button's title: a hover response under it.
                let mut x = at.x + 3.0;
                for (k, c) in CHOICES.iter().enumerate() {
                    let br =
                        Rect::from_min_size(pos2(x, line.center().y - 14.0), vec2(widths[k], 28.0));
                    let _ = ui
                        .interact(br, Id::unique("notes-tip").with(k), Sense::hover())
                        .on_hover_text(c.2);
                    widgets::probe(ui, || format!("notes:{}", c.0), br, Some(view.notes == c.0));
                    x += widths[k];
                }
                let chosen = CHOICES.iter().position(|c| c.0 == view.notes).unwrap_or(0);
                let labels: Vec<&str> = CHOICES.iter().map(|c| c.1).collect();
                // On its own line the group wraps when even that is too narrow (a 320 pt window).
                let (seg, c) = widgets::segmented_wrap(
                    ui,
                    at,
                    Id::unique("notes"),
                    &labels,
                    chosen,
                    true,
                    13.0,
                    if fits {
                        f32::INFINITY
                    } else {
                        line.width() - 20.0
                    },
                );
                *y = y.max(seg.bottom() + 4.0);
                if let Some(i) = c {
                    actions.push(Action::Notes(CHOICES[i].0));
                }
            }
            "mapview-folder" => {
                let watch = if view.local {
                    "This map's folder is watched."
                } else {
                    "Open one of your own maps to reload it here on each save."
                };
                *y += hint(ui, pos2(left + 10.0, *y), width - 20.0, watch, style::FAINT) + 6.0;
                // The start page's Maps tab on the viewer's maps.
                let f = font(13.0, Weight::Regular);
                let bw = text_width(ui, "My maps…", &f) + 28.0;
                if widgets::activated(&pill(
                    ui,
                    Rect::from_min_size(pos2(left + 10.0, *y), vec2(bw, 30.0)),
                    Id::unique("my-maps-button"),
                    "My maps…",
                    false,
                    13.0,
                )) {
                    self.settings_open = false;
                    self.open_box = true;
                    self.open_maps = true;
                    actions.push(Action::MapsLocal(true));
                }
                *y += 38.0;
            }
            "camera-modes" => {
                // In the map preview the second mode is the player's eyes.
                let second = if view.preview {
                    "Player"
                } else {
                    "First person"
                };
                let (seg, c) = segmented(
                    ui,
                    pos2(left + 10.0, *y),
                    Id::unique("camera-mode"),
                    &["Free camera", second],
                    view.pov as usize,
                    false,
                    13.0,
                );
                if let Some(i) = c {
                    actions.push(Action::Pov(i == 1));
                }
                *y = seg.bottom() + 8.0;
                if view.preview {
                    *y += hint(ui, pos2(left + 10.0, *y), width - 20.0, "In the map preview, Player sees through the player's eyes, 1.7 m up. The First person settings below are for replays.", style::FAINT) + 6.0;
                }
                let f = font(13.0, Weight::Regular);
                let mut x = left + 10.0;
                for (label, which) in [
                    ("< Left", "left"),
                    ("Center", "center"),
                    ("Right >", "right"),
                ] {
                    let bw = text_width(ui, label, &f) + 28.0;
                    if widgets::activated(&pill(
                        ui,
                        Rect::from_min_size(pos2(x, *y), vec2(bw, 30.0)),
                        Id::unique("preset").with(which),
                        label,
                        false,
                        13.0,
                    )) {
                        actions.push(Action::CameraPreset(which));
                    }
                    x += bw + 6.0;
                }
                *y += 36.0;
                x = left + 10.0;
                for (label, a) in [
                    ("Save", Action::CameraSave),
                    ("Restore", Action::CameraRestore),
                ] {
                    let bw = text_width(ui, label, &f) + 28.0;
                    if widgets::activated(&pill(
                        ui,
                        Rect::from_min_size(pos2(x, *y), vec2(bw, 30.0)),
                        Id::unique("camera").with(label),
                        label,
                        false,
                        13.0,
                    )) {
                        actions.push(a);
                    }
                    x += bw + 6.0;
                }
                *y += 38.0;
            }
            "audio-volume" => {
                // The volume popover's mode, then every volume row whatever the mode, each with its ↺.
                let r = row_rect(y);
                let lr = row(ui, r, "Volume popover");
                row_reset(ui, lr, &["volumeMixed"], s, actions);
                let labels = ["Simple", "Mixer"];
                let seg_w = labels
                    .iter()
                    .map(|l| text_width(ui, l, &font(13.0, Weight::Semibold)) + 24.0)
                    .sum::<f32>()
                    + 6.0;
                let (_, c) = segmented(
                    ui,
                    pos2(r.right() - 10.0 - seg_w, r.center().y - 16.0),
                    Id::unique("volume-mode-tab"),
                    &labels,
                    s.truthy("volumeMixed") as usize,
                    false,
                    13.0,
                );
                if let Some(i) = c {
                    actions.push(Action::Set("volumeMixed".into(), Json::Bool(i == 1)));
                }
                let v = bsr_shell::settings_apply::volume_levels(s);
                for (key, label, value) in [
                    ("volume", "Master", v.master),
                    ("musicMix", "Music", v.music),
                    ("hitSoundMix", "Hit sounds", v.hits),
                ] {
                    let r = row_rect(y);
                    let (lr, sw) = range_row(ui, r, label);
                    // A map's request may hold the hit sounds' part (_sfxVolume).
                    let locked = self.held(ui, s, key, lr);
                    if !locked {
                        row_reset(ui, lr, &[key], s, actions);
                    }
                    ui.painter().text(
                        pos2(r.right() - 10.0, r.center().y),
                        Align2::RIGHT_CENTER,
                        format!("{}%", (value * 100.0).round()),
                        font(12.0, Weight::Regular),
                        style::DIM,
                    );
                    let sr = Rect::from_min_size(
                        pos2(r.right() - 10.0 - 42.0 - 12.0 - sw, r.center().y - 12.0),
                        vec2(sw, 24.0),
                    );
                    widgets::probe(ui, || format!("range:{key}"), sr, None);
                    let moved = range(
                        ui,
                        sr,
                        Id::unique("audio").with(key),
                        value,
                        0.0,
                        1.0,
                        0.005,
                    );
                    if locked {
                        banner::dim(ui, sr);
                    } else if let Some(x) = moved {
                        actions.push(Action::Volume(key, x));
                    }
                }
                let r = row_rect(y);
                let (lr, sw) = range_row(ui, r, "Sound delay");
                row_reset(ui, lr, &["soundDelay"], s, actions);
                let delay = finite(s.num("soundDelay"));
                ui.painter().text(
                    pos2(r.right() - 10.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    format!("{delay:.2}s"),
                    font(12.0, Weight::Regular),
                    style::DIM,
                );
                let sr = Rect::from_min_size(
                    pos2(r.right() - 10.0 - 42.0 - 12.0 - sw, r.center().y - 12.0),
                    vec2(sw, 24.0),
                );
                if let Some(v) = range(ui, sr, Id::unique("audio-delay"), delay, -1.0, 1.0, 0.01) {
                    actions.push(Action::Set("soundDelay".into(), Json::Num(v)));
                }
            }
            "audio-custom-sound" if s.is("hitSoundChoice", "custom") => {
                let r = row_rect(y);
                row(ui, r, "Custom sound");
                let stored = s
                    .get("hitSound")
                    .and_then(Json::as_str)
                    .is_some_and(|b| !b.is_empty());
                let name = s
                    .get("hitsoundName")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_owned();
                let mut label = if stored && !name.is_empty() {
                    name
                } else {
                    "Choose file".to_owned()
                };
                let f = font(13.0, Weight::Regular);
                let room = width * 0.6 - 28.0;
                if text_width(ui, &label, &f) > room {
                    while !label.is_empty() && text_width(ui, &format!("{label}…"), &f) > room {
                        label.pop();
                    }
                    label.push('…');
                }
                let bw = text_width(ui, &label, &f) + 28.0;
                let br = Rect::from_min_size(
                    pos2(r.right() - 10.0 - bw, r.center().y - 15.0),
                    vec2(bw, 30.0),
                );
                let clicked = widgets::activated(
                    &pill(ui, br, Id::unique("hit-sound-file"), &label, false, 13.0)
                        .on_hover_text("A sound file (.mp3, .wav, .ogg) with its hit at 0.185 s."),
                );
                widgets::probe(ui, || "button:hitSoundFile".into(), br, None);
                if clicked {
                    actions.push(Action::FileDialog(crate::platform::FileDialog::HitSound));
                }
            }
            // The scheme colours; off (0.4, no input) while Override default colors is off, the lights' cells at 0.35 for
            // Notes only.
            "colors-scheme" => {
                let cells = panes::scheme_cells();
                let (grid, cell) = cell_grid(cells.len(), left, width, *y);
                let lf = font(11.0, Weight::Regular);
                let on = s.truthy("colorOverride");
                let notes_only = s.is("colorOverrideType", "notes");
                let before = actions.len();
                ui.scope_builder(egui::UiBuilder::new().max_rect(grid.expand(4.0)), |ui| {
                    if !on {
                        // egui's disabled Ui is x0.5; x0.8 more makes the page's 0.4.
                        ui.disable();
                        ui.multiply_opacity(0.8);
                    }
                    for (k, (key, label, title, lights)) in cells.iter().enumerate() {
                        let r = cell(k);
                        ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                            if *lights && notes_only {
                                ui.multiply_opacity(0.35);
                            }
                            ui.painter().rect_filled(r, 12.0, rgba(255, 255, 255, 0.05));
                            let _ = ui
                                .interact(r, Id::unique("scheme-cell").with(*key), Sense::hover())
                                .on_hover_text(*title);
                            widgets::probe(ui, || format!("scheme:{key}"), r, Some(on));
                            let hex = s.get(key).map(Json::to_js_string).unwrap_or_default();
                            let h = hex.trim_start_matches('#');
                            let byte = |i: usize| {
                                h.get(i..i + 2)
                                    .and_then(|b| u8::from_str_radix(b, 16).ok())
                                    .unwrap_or(0)
                            };
                            let mut rgb = [byte(0), byte(2), byte(4)];
                            let cr = Rect::from_center_size(
                                pos2(r.center().x, r.top() + 8.0 + 15.0),
                                vec2(44.0, 30.0),
                            );
                            let locked =
                                banner::row_tag(self.pane_ms.as_deref(), s, key, self.pane_tab)
                                    .is_some_and(|t| t.2);
                            let changed = if locked {
                                ui.painter().rect_filled(
                                    cr.shrink2(vec2(4.0, 2.0)),
                                    4.0,
                                    Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                                );
                                banner::dim(ui, cr);
                                false
                            } else {
                                widgets::colour_input(ui, cr, &mut rgb)
                            };
                            if changed {
                                actions.push(Action::Set(
                                    (*key).into(),
                                    Json::str(&format!(
                                        "#{:02x}{:02x}{:02x}",
                                        rgb[0], rgb[1], rgb[2]
                                    )),
                                ));
                            }
                            ui.painter().text(
                                pos2(r.center().x, r.top() + 8.0 + 30.0 + 4.0 + 7.0),
                                Align2::CENTER_CENTER,
                                *label,
                                lf.clone(),
                                style::DIM,
                            );
                        });
                    }
                });
                // The keyboard's changes are dropped too.
                if !on {
                    actions.truncate(before);
                }
                *y = grid.bottom() + 6.0;
            }
            // The replay player's profile colours (an unset one shows its default dimmed), then the note.
            "colors-profile" => {
                use bsr_shell::settings_apply::{profile_unset_shows, PROFILE_KEYS};
                let cells = panes::profile_cells();
                let (grid, cell) = cell_grid(cells.len(), left, width, *y);
                let lf = font(11.0, Weight::Regular);
                let applies = view.profile_applies;
                ui.scope_builder(egui::UiBuilder::new().max_rect(grid.expand(4.0)), |ui| {
                    if !applies {
                        ui.multiply_opacity(0.55);
                    }
                    for (k, (key, label, title)) in cells.iter().enumerate() {
                        let Some(i) = PROFILE_KEYS.iter().position(|p| p == key) else {
                            continue;
                        };
                        let r = cell(k);
                        let set = view.profile_colors[i].clone();
                        ui.painter().rect_filled(r, 12.0, rgba(255, 255, 255, 0.05));
                        let _ = ui
                            .interact(r, Id::unique("profile-cell").with(*key), Sense::hover())
                            .on_hover_text(*title);
                        widgets::probe(ui, || format!("profile:{key}"), r, Some(set.is_some()));
                        let hex = set
                            .clone()
                            .unwrap_or_else(|| profile_unset_shows(i).to_owned());
                        let byte = |j: usize| {
                            u8::from_str_radix(hex.get(1 + j..3 + j).unwrap_or("00"), 16)
                                .unwrap_or(0)
                        };
                        let mut rgb = [byte(0), byte(2), byte(4)];
                        let cr = Rect::from_center_size(
                            pos2(r.center().x, r.top() + 8.0 + 15.0),
                            vec2(44.0, 30.0),
                        );
                        widgets::probe(ui, || format!("profile:swatch:{key}"), cr, None);
                        let changed = ui
                            .scope_builder(egui::UiBuilder::new().max_rect(cr), |ui| {
                                if set.is_none() {
                                    ui.multiply_opacity(0.35);
                                }
                                widgets::colour_button_keyed(ui, &mut rgb)
                            })
                            .inner;
                        if changed {
                            actions.push(Action::ProfileColor(
                                i,
                                Some(format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])),
                            ));
                        }
                        let ly = r.top() + 8.0 + 30.0 + 4.0 + 7.0;
                        let suffix = if set.is_none() { " (not set)" } else { "" };
                        let lw = text_width(ui, label, &lf);
                        let sw = text_width(ui, suffix, &lf);
                        let lx = r.center().x - (lw + sw) / 2.0;
                        ui.painter().text(
                            pos2(lx, ly),
                            Align2::LEFT_CENTER,
                            *label,
                            lf.clone(),
                            style::DIM,
                        );
                        if !suffix.is_empty() {
                            ui.painter().text(
                                pos2(lx + lw, ly),
                                Align2::LEFT_CENTER,
                                suffix,
                                lf.clone(),
                                style::FAINT,
                            );
                        }
                        if set.is_some() {
                            let xr = Rect::from_min_size(
                                pos2(r.right() - 4.0 - 18.0, r.top() + 2.0),
                                vec2(18.0, 18.0),
                            );
                            let xresp = ui
                                .interact(xr, Id::unique("profile-clear").with(*key), Sense::CLICK)
                                .on_hover_text("Not set");
                            ui.painter().circle_filled(
                                xr.center(),
                                9.0,
                                if xresp.hovered() {
                                    rgba(255, 255, 255, 0.24)
                                } else {
                                    rgba(255, 255, 255, 0.12)
                                },
                            );
                            ui.painter().text(
                                xr.center(),
                                Align2::CENTER_CENTER,
                                "×",
                                font(12.0, Weight::Regular),
                                if xresp.hovered() {
                                    Color32::WHITE
                                } else {
                                    style::DIM
                                },
                            );
                            widgets::probe(ui, || format!("profile:clear:{key}"), xr, None);
                            let keys = focus::item(ui, xresp.id, xr, 9.0, xresp.clicked());
                            if xresp.clicked() || keys.activate() {
                                actions.push(Action::ProfileColor(i, None));
                            }
                        }
                    }
                });
                *y = grid.bottom() + 6.0;
                if !view.profile_note.is_empty() {
                    let h = hint(
                        ui,
                        pos2(left + 10.0, *y + 2.0),
                        width - 20.0,
                        &view.profile_note,
                        style::FAINT,
                    );
                    widgets::probe(
                        ui,
                        || format!("profile:note:{}", view.profile_note),
                        Rect::from_min_size(pos2(left + 10.0, *y + 2.0), vec2(width - 20.0, h)),
                        Some(applies),
                    );
                    *y += h + 8.0;
                }
            }
            "colors-reset" => {
                if !bsr_shell::settings_apply::colors_changed(s, &view.profile_colors) {
                    return;
                }
                let f = font(12.5, Weight::Regular);
                let label = "Reset colors";
                let bw = 12.0 + 13.0 + 6.0 + text_width(ui, label, &f) + 12.0;
                let br = Rect::from_min_size(pos2(left + 10.0, *y + 10.0), vec2(bw, 29.0));
                let resp = pill(ui, br, Id::unique("reset-colors"), "", false, 12.5)
                    .on_hover_text("Set every color back to its default.");
                self.icons.paint(
                    ui,
                    "rotate-right",
                    Rect::from_min_size(
                        pos2(br.left() + 12.0, br.center().y - 6.5),
                        vec2(13.0, 13.0),
                    ),
                    style::TEXT,
                );
                ui.painter().text(
                    pos2(br.left() + 12.0 + 13.0 + 6.0, br.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    f,
                    style::TEXT,
                );
                widgets::probe(ui, || "button:resetColors".into(), br, None);
                if widgets::activated(&resp) {
                    actions.push(Action::ResetColors);
                }
                *y = br.bottom() + 10.0;
            }
            // The environment's parts by group (a group's switch is on while any part shows); envParts keeps the hidden
            // keys per pack.
            "environment-parts" => {
                let Some(pack) = view.env_pack.clone().filter(|_| !view.env_parts.is_empty())
                else {
                    *y += hint(
                        ui,
                        pos2(left + 10.0, *y),
                        width - 20.0,
                        "The loaded environment’s parts show here.",
                        style::FAINT,
                    ) + 6.0;
                    return;
                };
                let map = match s.get("envParts") {
                    Some(Json::Obj(o)) => o.clone(),
                    _ => Vec::new(),
                };
                let mut hidden: Vec<String> = map
                    .iter()
                    .find(|(k, _)| *k == pack)
                    .and_then(|(_, v)| {
                        if let Json::Arr(a) = v {
                            Some(a.iter().map(Json::to_js_string).collect())
                        } else {
                            None
                        }
                    })
                    .unwrap_or_default();
                let mut changed = false;
                let control = |r: Rect, w: f32| {
                    Rect::from_min_size(
                        pos2(r.right() - 10.0 - w, r.center().y - 12.0),
                        vec2(w, 24.0),
                    )
                };
                let f = font(12.0, Weight::Regular);
                let mut x = left + 10.0;
                for (label, hide) in [("Show all", false), ("Hide all", true)] {
                    let bw = text_width(ui, label, &f) + 20.0;
                    let br = Rect::from_min_size(pos2(x, *y), vec2(bw, 26.0));
                    if widgets::activated(&pill(
                        ui,
                        br,
                        Id::unique("env-parts-all").with(label),
                        label,
                        false,
                        12.0,
                    )) {
                        hidden.retain(|k| hide && !view.env_parts.iter().any(|p| p.0 == *k));
                        if hide {
                            hidden.extend(view.env_parts.iter().map(|p| p.0.clone()));
                        }
                        changed = true;
                    }
                    x = br.right() + 6.0;
                }
                *y += 32.0;
                for (group, title) in [
                    ("lights", "Lights"),
                    ("objects", "Objects"),
                    ("atmosphere", "Atmosphere"),
                ] {
                    let parts: Vec<&(String, String, String)> =
                        view.env_parts.iter().filter(|p| p.2 == group).collect();
                    if parts.is_empty() {
                        continue;
                    }
                    let shown = parts.iter().filter(|p| !hidden.contains(&p.0)).count();
                    let r = row_rect(y);
                    let label = if shown > 0 && shown < parts.len() {
                        format!("{title} (some hidden)")
                    } else {
                        title.to_owned()
                    };
                    row(ui, r, &label);
                    let resp = ui.interact(r, Id::unique("env-group").with(group), Sense::CLICK);
                    let sw = switch(
                        ui,
                        control(r, 38.0),
                        Id::unique("env-group-switch").with(group),
                        shown > 0,
                    );
                    widgets::probe(
                        ui,
                        || format!("switch:envGroup:{group}"),
                        control(r, 38.0),
                        Some(shown > 0),
                    );
                    if resp.clicked() || sw.clicked() {
                        hidden.retain(|k| !parts.iter().any(|p| p.0 == *k));
                        if shown > 0 {
                            hidden.extend(parts.iter().map(|p| p.0.clone()));
                        }
                        changed = true;
                    }
                    for p in parts {
                        let on = !hidden.contains(&p.0);
                        let r = row_rect(y);
                        row(
                            ui,
                            Rect::from_min_max(pos2(r.left() + 14.0, r.top()), r.max),
                            &p.1,
                        );
                        let resp = ui.interact(r, Id::unique("env-part").with(&p.0), Sense::CLICK);
                        let sw = switch(
                            ui,
                            control(r, 38.0),
                            Id::unique("env-part-switch").with(&p.0),
                            on,
                        );
                        widgets::probe(
                            ui,
                            || format!("switch:envPart:{}", p.0),
                            control(r, 38.0),
                            Some(on),
                        );
                        if resp.clicked() || sw.clicked() {
                            if on {
                                hidden.push(p.0.clone());
                            } else {
                                hidden.retain(|k| *k != p.0);
                            }
                            changed = true;
                        }
                    }
                }
                if changed {
                    hidden.sort();
                    hidden.dedup();
                    // As the page's object: the pack's entry in place, a new one last, none while every part shows.
                    let mut map = map;
                    let list = Json::Arr(hidden.iter().map(|k| Json::str(k)).collect());
                    match map.iter().position(|(k, _)| *k == pack) {
                        Some(i) if hidden.is_empty() => {
                            map.remove(i);
                        }
                        Some(i) => map[i].1 = list,
                        None if !hidden.is_empty() => map.push((pack, list)),
                        None => {}
                    }
                    actions.push(Action::Set("envParts".into(), Json::Obj(map)));
                }
            }
            _ => {}
        }
    }

    /// The colour Preset row: ‹, the select (Custom, then the presets), ›; the steppers skip Custom and wrap.
    #[allow(clippy::too_many_arguments)]
    fn color_preset(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        left: f32,
        width: f32,
        s: &Settings,
        label: &str,
        tip: &str,
        actions: &mut Vec<Action>,
    ) {
        let key = "colorPreset";
        let options = crate::app::color_preset_options();
        let r = Rect::from_min_size(pos2(left, *y), vec2(width, 36.0));
        *y += 38.0;
        if !tip.is_empty() {
            let _ = ui
                .interact(r, Id::unique("select-row").with(key), Sense::hover())
                .on_hover_text(tip);
        }
        let lr = row(ui, r, label);
        row_reset(ui, lr, &[key], s, actions);
        let f = font(12.5, Weight::Regular);
        let w = (options
            .iter()
            .map(|o| text_width(ui, o.1, &f))
            .fold(0.0, f32::max)
            + 8.0
            + 26.0)
            .min(170.0);
        let step = vec2(24.0, 26.0);
        let next_r =
            Rect::from_min_size(pos2(r.right() - 10.0 - step.x, r.center().y - 13.0), step);
        let br = Rect::from_min_size(
            pos2(next_r.left() - 4.0 - w, r.center().y - 13.0),
            vec2(w, 26.0),
        );
        let prev_r = Rect::from_min_size(pos2(br.left() - 4.0 - step.x, r.center().y - 13.0), step);
        self.select_box(ui, br, s, key, options, false, actions);
        let current = s.get(key).map(|j| j.to_js_string()).unwrap_or_default();
        let steps: Vec<&str> = options
            .iter()
            .map(|o| o.0)
            .filter(|v| *v != "custom")
            .collect();
        for (sr, dir, text, name) in [
            (prev_r, -1i32, "\u{2039}", "prev"),
            (next_r, 1, "\u{203a}", "next"),
        ] {
            let resp = ui
                .interact(sr, Id::unique("preset-step").with(dir), Sense::CLICK)
                .on_hover_text(if dir < 0 {
                    "Previous scheme"
                } else {
                    "Next scheme"
                });
            ui.painter().rect_filled(
                sr,
                8.0,
                if resp.hovered() {
                    rgba(255, 255, 255, 0.1)
                } else {
                    rgba(255, 255, 255, 0.05)
                },
            );
            ui.painter().text(
                sr.center(),
                Align2::CENTER_CENTER,
                text,
                font(15.0, Weight::Semibold),
                if resp.hovered() {
                    Color32::WHITE
                } else {
                    style::DIM
                },
            );
            widgets::probe(ui, || format!("step:{key}:{name}"), sr, None);
            let keys = focus::item(ui, resp.id, sr, 8.0, resp.clicked());
            if (resp.clicked() || keys.activate()) && !steps.is_empty() {
                let n = steps.len() as i32;
                let next = match steps.iter().position(|v| *v == current) {
                    None => {
                        if dir > 0 {
                            0
                        } else {
                            n - 1
                        }
                    }
                    Some(i) => (i as i32 + dir).rem_euclid(n),
                };
                actions.push(Action::Set(key.into(), Json::str(steps[next as usize])));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn select(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        left: f32,
        width: f32,
        s: &Settings,
        key: &'static str,
        label: &str,
        tip: &str,
        options: &[(&str, &str)],
        actions: &mut Vec<Action>,
    ) {
        let r = Rect::from_min_size(pos2(left, *y), vec2(width, 36.0));
        *y += 38.0;
        if !tip.is_empty() {
            let _ = ui
                .interact(r, Id::unique("select-row").with(key), Sense::hover())
                .on_hover_text(tip);
        }
        let lr = row(ui, r, label);
        let locked = self.held(ui, s, key, lr);
        if !locked {
            row_reset(ui, lr, &[key], s, actions);
        }
        let f = font(12.5, Weight::Regular);
        let w = (options
            .iter()
            .map(|o| text_width(ui, o.1, &f))
            .fold(0.0, f32::max)
            + 8.0
            + 26.0)
            .min(190.0);
        let br = Rect::from_min_size(
            pos2(r.right() - 10.0 - w, r.center().y - 13.0),
            vec2(w, 26.0),
        );
        self.select_box(ui, br, s, key, options, locked, actions);
    }

    /// Tags a row a map's request or Vivify content holds; whether its control is locked.
    fn held(&self, ui: &egui::Ui, s: &Settings, key: &str, label: Rect) -> bool {
        let tag = banner::row_tag(self.pane_ms.as_deref(), s, key, self.pane_tab);
        if let Some(t) = &tag {
            banner::paint_tag(ui, label, t, Id::unique("map-tag").with(key));
        }
        tag.is_some_and(|t| t.2)
    }

    /// The select's box alone at `br` (the highlight rows put a colour or a swatch after it).
    #[allow(clippy::too_many_arguments)]
    fn select_box(
        &mut self,
        ui: &egui::Ui,
        br: Rect,
        s: &Settings,
        key: &'static str,
        options: &[(&str, &str)],
        locked: bool,
        actions: &mut Vec<Action>,
    ) {
        let current = s.get(key).map(|j| j.to_js_string()).unwrap_or_default();
        let shown = options
            .iter()
            .find(|o| o.0 == current)
            .map_or(current.as_str(), |o| o.1);
        let f = font(12.5, Weight::Regular);
        let open = self.select_open == Some(key);
        let resp = ui.interact(br, Id::unique("select").with(key), Sense::CLICK);
        ui.painter().rect_filled(
            br,
            9.0,
            if resp.hovered() || open {
                rgba(255, 255, 255, 0.07)
            } else {
                rgba(0, 0, 0, 0.35)
            },
        );
        ui.painter().rect_stroke(
            br,
            9.0,
            Stroke::new(
                1.0,
                if open {
                    rgba(232, 49, 125, 0.6)
                } else if resp.hovered() {
                    rgba(255, 255, 255, 0.16)
                } else {
                    style::BORDER
                },
            ),
            StrokeKind::Inside,
        );
        ui.painter().text(
            pos2(br.left() + 8.0, br.center().y),
            Align2::LEFT_CENTER,
            shown,
            f.clone(),
            style::TEXT,
        );
        let cx = br.right() - 14.0;
        let cy = br.center().y;
        let chevron = [
            pos2(cx - 3.0, cy - 1.5),
            pos2(cx, cy + 1.5),
            pos2(cx + 3.0, cy - 1.5),
        ];
        ui.painter().line_segment(
            [chevron[0], chevron[1]],
            Stroke::new(1.6, rgba(255, 255, 255, 0.64)),
        );
        ui.painter().line_segment(
            [chevron[1], chevron[2]],
            Stroke::new(1.6, rgba(255, 255, 255, 0.64)),
        );
        widgets::probe(ui, || format!("select:{key}"), br, None);
        let keys = focus::item(ui, resp.id, br, 9.0, resp.clicked());
        if locked {
            banner::dim(ui, br);
            if open {
                self.select_open = None;
            }
            return;
        }
        if resp.clicked() {
            self.select_open = if open { None } else { Some(key) };
        }
        let idx = options.iter().position(|o| o.0 == current);
        let n = options.len();
        let mut moved = false;
        if n > 0 && !keys.0.is_empty() {
            use focus::Key as K;
            if !open {
                for k in &keys.0 {
                    match k {
                        // The list opens on the chosen option.
                        K::Space | K::Enter | K::Open => {
                            self.select_open = Some(key);
                            focus::set_active(Some(idx.unwrap_or(0)));
                        }
                        // Closed: one option per press, no wrap.
                        K::Down | K::Up => {
                            let i = match idx {
                                None => 0,
                                Some(i) if *k == K::Down => (i + 1).min(n - 1),
                                Some(i) => i.saturating_sub(1),
                            };
                            if Some(i) != idx {
                                actions.push(Action::Set(key.into(), Json::str(options[i].0)));
                            }
                        }
                        _ => {}
                    }
                }
            } else {
                let texts: Vec<&str> = options.iter().map(|o| o.1).collect();
                let mut active = focus::active().or(idx).unwrap_or(0).min(n - 1);
                for k in &keys.0 {
                    match k {
                        K::Up | K::Down | K::PageUp | K::PageDown | K::Home | K::End => {
                            active = focus::list_move(active, n, k);
                            moved = true;
                        }
                        // The highlighted option chosen; the list closes, the select keeps the focus.
                        K::Enter | K::Space => {
                            self.select_open = None;
                            focus::set_active(None);
                            if options[active].0 != current {
                                actions.push(Action::Set(key.into(), Json::str(options[active].0)));
                            }
                            return;
                        }
                        K::Char(c) => {
                            let typed = focus::type_ahead(*c);
                            if let Some(i) = focus::find_typed(&texts, active, &typed) {
                                active = i;
                                moved = true;
                            }
                        }
                        _ => {}
                    }
                }
                focus::set_active(Some(active));
            }
        }
        let open = self.select_open == Some(key);
        let active = if open && focus::focused() == Some(resp.id) {
            focus::active()
        } else {
            None
        };
        if open {
            let lh = 26.0;
            // A long list scrolls in at most 320 pt, the chosen one in view.
            let full = lh * options.len() as f32;
            let list = Rect::from_min_size(
                pos2(br.left(), br.bottom() + 4.0),
                vec2(br.width().max(140.0), full.min(320.0) + 8.0),
            );
            self.places.select.extend([br, list]);
            self.places.panels.extend([br, list]);
            egui::Area::new(Id::unique("select-list").with(key))
                .fixed_pos(list.min)
                .order(egui::Order::Tooltip)
                .interactable(true)
                .show(ui.ctx(), |ui| {
                    let (list, _) = ui.allocate_exact_size(list.size(), Sense::CLICK);
                    glass(ui, list, 9.0, Color32::from_rgb(0x1b, 0x1b, 0x22));
                    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(list.shrink(4.0)));
                    let chosen = options.iter().position(|o| o.0 == current);
                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt(("select-scroll", key))
                        .max_height(list.height() - 8.0)
                        .auto_shrink([false, false]);
                    if full > 320.0
                        && ui.ctx().memory(|m| {
                            m.data
                                .get_temp::<bool>(Id::unique("select-scrolled").with(key))
                                .is_none()
                        })
                    {
                        ui.ctx().memory_mut(|m| {
                            m.data
                                .insert_temp(Id::unique("select-scrolled").with(key), true)
                        });
                        scroll = scroll.vertical_scroll_offset(
                            (chosen.unwrap_or(0) as f32 * lh - 140.0).max(0.0),
                        );
                    }
                    scroll.show(&mut inner, |ui| {
                        let (list, _) =
                            ui.allocate_exact_size(vec2(list.width() - 8.0, full), Sense::hover());
                        let list = list.expand2(vec2(4.0, 0.0)).translate(vec2(0.0, -4.0));
                        for (i, (value, text)) in options.iter().enumerate() {
                            let or = Rect::from_min_size(
                                pos2(list.left() + 4.0, list.top() + 4.0 + i as f32 * lh),
                                vec2(list.width() - 8.0, lh),
                            );
                            let o = ui.interact(
                                or,
                                Id::unique("option").with(key).with(i),
                                Sense::CLICK,
                            );
                            let on = *value == current;
                            // The keyboard's highlight, scrolled into view as it moves.
                            let keyed = active == Some(i);
                            if keyed && moved {
                                ui.scroll_to_rect(or, None);
                            }
                            ui.painter().rect_filled(
                                or,
                                6.0,
                                if o.hovered() || keyed {
                                    rgba(255, 255, 255, 0.1)
                                } else if on {
                                    style::ACCENT_SOFT
                                } else {
                                    Color32::TRANSPARENT
                                },
                            );
                            if keyed {
                                widgets::probe(
                                    ui,
                                    || format!("optionActive:{key}:{value}"),
                                    or,
                                    Some(on),
                                );
                            }
                            ui.painter().text(
                                pos2(or.left() + 8.0, or.center().y),
                                Align2::LEFT_CENTER,
                                *text,
                                f.clone(),
                                Color32::WHITE,
                            );
                            widgets::probe(ui, || format!("option:{key}:{value}"), or, Some(on));
                            if o.clicked() {
                                self.select_open = None;
                                if !on {
                                    actions.push(Action::Set(key.into(), Json::str(value)));
                                }
                            }
                        }
                    });
                });
        } else {
            ui.ctx().memory_mut(|m| {
                m.data
                    .remove::<bool>(Id::unique("select-scrolled").with(key))
            });
        }
    }

    /// A highlight row: the label (faint while its category is not marked), the mode select, then the colour or the
    /// gradient's swatch (a click opens the editor under the row).
    #[allow(clippy::too_many_arguments)]
    fn hl_paint(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        left: f32,
        width: f32,
        s: &Settings,
        key: &'static str,
        label: &str,
        tip: &str,
        options: &[(&'static str, &'static str)],
        actions: &mut Vec<Action>,
    ) {
        use bsr_shell::settings_apply::{
            gradient_css_stops, parse_stops, preset_of, GRADIENT_PRESETS, MAX_STOPS,
            MIN_GRADIENT_STOPS,
        };
        let r = Rect::from_min_size(pos2(left, *y), vec2(width, 36.0));
        *y += 38.0;
        let cat = key
            .trim_start_matches("hlOutline")
            .trim_start_matches("hlDecal")
            .trim_start_matches("hlTint");
        let marked = if cat == "115" {
            s.truthy("highlight115s")
        } else {
            s.truthy("highlightErrors")
        };
        if ui.rect_contains_pointer(r) {
            ui.painter().rect_filled(r, 10.0, rgba(255, 255, 255, 0.04));
        }
        let lr = ui.painter().text(
            pos2(r.left() + 10.0, r.center().y),
            Align2::LEFT_CENTER,
            label,
            font(13.0, Weight::Regular),
            if marked { style::TEXT } else { style::FAINT },
        );
        let locked = self.held(ui, s, key, lr);
        if !tip.is_empty() {
            let _ = ui
                .interact(r, Id::unique("hl-row").with(key), Sense::hover())
                .on_hover_text(tip);
        }
        let mode = s.get(key).map(Json::to_js_string).unwrap_or_default();
        let cr = Rect::from_min_size(
            pos2(r.right() - 10.0 - 44.0, r.center().y - 12.0),
            vec2(44.0, 24.0),
        );
        let f = font(12.5, Weight::Regular);
        let w = (options
            .iter()
            .map(|o| text_width(ui, o.1, &f))
            .fold(0.0, f32::max)
            + 8.0
            + 26.0)
            .min(112.0);
        let br = Rect::from_min_size(
            pos2(cr.left() - 6.0 - w, r.center().y - 13.0),
            vec2(w, 26.0),
        );
        self.select_box(ui, br, s, key, options, locked, actions);
        let color_key = format!("{key}Color");
        let gradient_key = format!("{key}Gradient");
        let stops = parse_stops(s.get(&gradient_key));
        // A cyclic gradient: the last stop runs back into the first.
        let paint_gradient = |ui: &egui::Ui, rect: Rect, stops: &[String]| {
            let css = gradient_css_stops(stops);
            let col = |h: &str| {
                let b =
                    |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
                Color32::from_rgb(b(1), b(3), b(5))
            };
            let mut m = egui::Mesh::default();
            for pair in css.windows(2) {
                let xs = [&pair[0].1, &pair[1].1]
                    .map(|p| rect.left() + rect.width() * p.parse::<f32>().unwrap_or(0.0) / 100.0);
                let (x0, x1) = (xs[0], xs[1]);
                let (c0, c1) = (col(&pair[0].0), col(&pair[1].0));
                let i = m.vertices.len() as u32;
                for (p, c) in [
                    (pos2(x0, rect.top()), c0),
                    (pos2(x1, rect.top()), c1),
                    (pos2(x0, rect.bottom()), c0),
                    (pos2(x1, rect.bottom()), c1),
                ] {
                    m.vertices.push(egui::epaint::Vertex {
                        pos: p,
                        uv: egui::epaint::WHITE_UV,
                        color: c,
                    });
                }
                m.indices
                    .extend_from_slice(&[i, i + 1, i + 2, i + 2, i + 1, i + 3]);
            }
            ui.painter().with_clip_rect(rect).add(egui::Shape::mesh(m));
        };
        match mode.as_str() {
            "color" => {
                let hex = s
                    .get(&color_key)
                    .map(Json::to_js_string)
                    .unwrap_or_default();
                let h = hex.trim_start_matches('#');
                let byte = |i: usize| {
                    h.get(i..i + 2)
                        .and_then(|b| u8::from_str_radix(b, 16).ok())
                        .unwrap_or(0)
                };
                let mut rgb = [byte(0), byte(2), byte(4)];
                widgets::probe(ui, || format!("hl:color:{key}"), cr, None);
                if locked {
                    ui.painter().rect_filled(
                        cr.shrink2(vec2(4.0, 2.0)),
                        4.0,
                        Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                    );
                } else if widgets::colour_input(ui, cr, &mut rgb) {
                    actions.push(Action::Set(
                        color_key,
                        Json::str(&format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])),
                    ));
                }
            }
            "gradient" => {
                let sw = Rect::from_center_size(cr.center(), vec2(34.0, 24.0));
                let resp = ui
                    .interact(sw, Id::unique("hl-swatch").with(key), Sense::CLICK)
                    .on_hover_text(format!(
                        "{} (click to edit)",
                        bsr_shell::settings_apply::gradient_name(s.get(&gradient_key))
                    ));
                paint_gradient(ui, sw, &stops);
                ui.painter().rect_stroke(
                    sw,
                    7.0,
                    Stroke::new(1.0, rgba(255, 255, 255, 0.25)),
                    StrokeKind::Inside,
                );
                let open = self.gradient_open == Some(key);
                if open {
                    ui.painter().rect_stroke(
                        sw.expand(2.0),
                        8.0,
                        Stroke::new(2.0, style::ACCENT),
                        StrokeKind::Outside,
                    );
                }
                widgets::probe(ui, || format!("hl:swatch:{key}"), sw, Some(open));
                if resp.clicked() && !locked {
                    self.gradient_open = if open { None } else { Some(key) };
                }
            }
            _ => {}
        }
        if self.gradient_open == Some(key) && mode != "gradient" {
            self.gradient_open = None;
        }
        if self.gradient_open != Some(key) {
            return;
        }
        // The gradient editor under the row.
        let ed = Rect::from_min_size(pos2(left + 10.0, *y), vec2(width - 20.0, 112.0));
        ui.painter()
            .rect_filled(ed, 10.0, rgba(255, 255, 255, 0.05));
        widgets::probe(ui, || format!("hl:editor:{key}"), ed, None);
        let set_stops = |actions: &mut Vec<Action>, st: &[String]| {
            actions.push(Action::Set(gradient_key.clone(), Json::Str(st.join(","))))
        };
        let mut names: Vec<String> = GRADIENT_PRESETS.iter().map(|p| p.1.to_owned()).collect();
        names.push("Custom".into());
        let preset = preset_of(&stops);
        let cur = GRADIENT_PRESETS
            .iter()
            .position(|p| p.0 == preset)
            .unwrap_or(GRADIENT_PRESETS.len());
        let pr = Rect::from_min_size(pos2(ed.left() + 10.0, ed.top() + 8.0), vec2(120.0, 26.0));
        if let Some(k) = hsv::dropdown(
            &mut self.hsv.open_select,
            ui,
            pr,
            &format!("hl-preset:{key}"),
            &names,
            Some(cur),
            true,
        ) {
            if let Some(p) = GRADIENT_PRESETS.get(k) {
                set_stops(
                    actions,
                    &p.2.split(',').map(str::to_owned).collect::<Vec<_>>(),
                );
            }
        }
        let mut bx = ed.right() - 10.0 - 3.0 * 30.0 - 8.0;
        for (sym, what, enabled) in [
            ("−", "remove", stops.len() > MIN_GRADIENT_STOPS),
            ("+", "add", stops.len() < MAX_STOPS),
            ("✓", "done", true),
        ] {
            let b = Rect::from_min_size(pos2(bx, ed.top() + 8.0), vec2(28.0, 26.0));
            let resp = ui.interact(b, Id::unique("hl-step").with(key).with(what), Sense::CLICK);
            ui.painter().rect_filled(
                b,
                8.0,
                if resp.hovered() && enabled {
                    rgba(255, 255, 255, 0.16)
                } else {
                    rgba(255, 255, 255, 0.08)
                },
            );
            ui.painter().text(
                b.center(),
                Align2::CENTER_CENTER,
                sym,
                font(14.0, Weight::Semibold),
                if enabled {
                    style::TEXT
                } else {
                    rgba(255, 255, 255, 0.35)
                },
            );
            widgets::probe(ui, || format!("hl:{what}"), b, None);
            if resp.clicked() && enabled {
                match what {
                    "remove" => set_stops(actions, &stops[..stops.len() - 1]),
                    "add" => {
                        let mut n = stops.clone();
                        n.push(stops[stops.len() - 1].clone());
                        set_stops(actions, &n);
                    }
                    _ => self.gradient_open = None,
                }
            }
            bx += 32.0;
        }
        let mut sx = ed.left() + 10.0;
        for (k, hex) in stops.iter().enumerate() {
            let c = Rect::from_min_size(pos2(sx, ed.top() + 44.0), vec2(40.0, 26.0));
            let byte =
                |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
            let mut rgb = [byte(1), byte(3), byte(5)];
            widgets::probe(ui, || format!("hl:stop:{k}"), c, None);
            if widgets::colour_input(ui, c, &mut rgb) {
                let mut n = stops.clone();
                n[k] = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
                set_stops(actions, &n);
            }
            sx += 46.0;
        }
        let pv = Rect::from_min_size(
            pos2(ed.left() + 10.0, ed.top() + 82.0),
            vec2(ed.width() - 20.0, 10.0),
        );
        paint_gradient(ui, pv, &stops);
        ui.painter().rect_stroke(
            pv,
            5.0,
            Stroke::new(1.0, rgba(255, 255, 255, 0.15)),
            StrokeKind::Inside,
        );
        *y = ed.bottom() + 8.0;
    }

    /// The open box (the start page's card): Replays / Maps, the field, Open, the folder button, the hint.
    fn open_box_ui(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let ctx = ui.ctx().clone();
        // The backdrop takes the pointer (the scene under it stays still); a click on it closes the box over a load.
        let full = ctx.viewport_rect();
        egui::Area::new(Id::unique("open-back"))
            .fixed_pos(full.min)
            .order(egui::Order::Middle)
            .show(&ctx, |ui| {
                let (rect, r) = ui.allocate_exact_size(full.size(), Sense::CLICK);
                if view.has_load {
                    ui.painter().rect_filled(rect, 0.0, rgba(5, 5, 10, 0.55));
                } else {
                    let painter = ui.painter().clone();
                    self.start_bg(&painter, rect, &view.env_bg);
                }
                if r.clicked() && view.has_load {
                    self.open_box = false;
                }
            });
        self.popover = None;
        self.settings_open = false;
        self.picker_open = false;
        let w = 760f32.min(screen.width() - 2.0 * style::GUTTER);
        // The head wraps: the tabs take a row of their own when the title and the version leave them no room.
        let narrow = screen.width() <= 640.0;
        let (pad_x, pad_top, pad_bottom) = if narrow {
            (12.0, 14.0, 10.0)
        } else {
            (18.0, 18.0, 14.0)
        };
        let tf = font(if narrow { 17.0 } else { 20.0 }, Weight::Bold);
        let vf = font(11.0, Weight::Regular);
        let version = crate::applog::version();
        let labels = ["Replays", "Maps"];
        let seg_w = labels
            .iter()
            .map(|l| text_width(ui, l, &font(13.0, Weight::Semibold)) + 24.0)
            .sum::<f32>()
            + 6.0;
        let title_w = 6.0
            + 10.0
            + text_width(ui, "BeatLeader Replays", &tf)
            + 8.0
            + text_width(ui, &version, &vf);
        let wrap_head = title_w + 12.0 + seg_w > w - 2.0 * pad_x;
        // The title line's centre, the tabs' top (inside the padding), the head's height.
        let (title_y, tabs_y, head_h) = if wrap_head {
            (13.0, 38.0, 74.0)
        } else {
            (17.0, 1.0, 34.0)
        };
        let maps = self.open_maps;
        let hint_of = |text: &str, open_error: bool| -> (String, bool) {
            if text.is_empty() {
                return (
                    (if maps { HINT_MAPS } else { HINT_REPLAYS }).to_owned(),
                    false,
                );
            }
            match describe(text, maps) {
                Ok(d) => (d, false),
                Err(e) if open_error => (e, true),
                Err(_) => (
                    (if maps { HINT_MAPS } else { HINT_REPLAYS }).to_owned(),
                    false,
                ),
            }
        };
        // From the text before this frame's typing: a change of the hint's lines shows a frame later.
        let hint_h = ui
            .painter()
            .layout(
                hint_of(self.open_text.trim(), self.open_error).0,
                font(11.0, Weight::Regular),
                style::DIM,
                w - 2.0 * pad_x,
            )
            .size()
            .y;
        let hint_space = 34f32.max(hint_h + 6.0);
        let top = if narrow {
            16.0
        } else {
            24f32.max(screen.height() * 0.08)
        };
        // The box rises when the on-screen keyboard would cover its field (a phone in landscape).
        #[cfg(target_os = "ios")]
        let top = {
            let kb = crate::platform::ios::keyboard_height();
            let field_bottom = pad_top + head_h + 14.0 + 42.0 + 8.0;
            if kb > 0.0 {
                top.min(
                    (ui.ctx().viewport_rect().bottom() - kb - field_bottom - screen.top()).max(0.0),
                )
            } else {
                top
            }
        };
        let mut list_top = f32::NAN;
        egui::Area::new(Id::unique("open"))
            .fixed_pos(pos2(screen.center().x - w / 2.0, screen.top() + top))
            .order(egui::Order::Foreground)
            .show(&ctx, |ui| {
                let h = pad_top + head_h + 14.0 + 42.0 + 10.0 + hint_space + pad_bottom;
                let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::CLICK);
                glass(ui, rect, style::RADIUS, style::PANEL);
                let inner = Rect::from_min_max(
                    rect.min + vec2(pad_x, pad_top),
                    rect.max - vec2(pad_x, pad_bottom),
                );
                let mark = Rect::from_min_size(
                    pos2(inner.left(), inner.top() + title_y - 11.0),
                    vec2(6.0, 22.0),
                );
                ui.painter().rect_filled(mark, 3.0, style::ACCENT);
                let title = ui.painter().text(
                    pos2(mark.right() + 10.0, inner.top() + title_y),
                    Align2::LEFT_CENTER,
                    "BeatLeader Replays",
                    tf,
                    style::TEXT,
                );
                ui.painter().text(
                    pos2(title.right() + 8.0, title.bottom() - 3.0),
                    Align2::LEFT_BOTTOM,
                    version,
                    vf,
                    style::FAINT,
                );
                let tabs_x = if wrap_head {
                    inner.left()
                } else {
                    inner.right() - seg_w
                };
                let (tabs_rect, c) = segmented(
                    ui,
                    pos2(tabs_x, inner.top() + tabs_y),
                    Id::unique("open-tabs"),
                    &labels,
                    maps as usize,
                    true,
                    13.0,
                );
                widgets::probe(ui, || "openTabs".to_owned(), tabs_rect, Some(maps));
                if let Some(i) = c {
                    self.open_maps = i == 1;
                    self.open_error = false;
                    self.focus_field = true;
                }
                let fy = inner.top() + head_h + 14.0;
                let folder = Rect::from_min_size(pos2(inner.right() - 42.0, fy), vec2(42.0, 42.0));
                let of = font(13.0, Weight::Semibold);
                let ow = text_width(ui, "Open", &of) + if narrow { 28.0 } else { 36.0 };
                let open = Rect::from_min_size(pos2(folder.left() - 8.0 - ow, fy), vec2(ow, 42.0));
                let field =
                    Rect::from_min_max(pos2(inner.left(), fy), pos2(open.left() - 8.0, fy + 42.0));
                let edit_id = Id::unique("open-field");
                let focused = ctx.memory(|m| m.has_focus(edit_id));
                ui.painter().rect_filled(field, 12.0, rgba(0, 0, 0, 0.35));
                if focused {
                    ui.painter().rect_stroke(
                        field.expand(3.0),
                        15.0,
                        Stroke::new(3.0, rgba(232, 49, 125, 0.25)),
                        StrokeKind::Inside,
                    );
                }
                ui.painter().rect_stroke(
                    field,
                    12.0,
                    Stroke::new(
                        1.0,
                        if focused {
                            style::ACCENT
                        } else {
                            rgba(255, 255, 255, 0.14)
                        },
                    ),
                    StrokeKind::Inside,
                );
                let placeholder = if maps {
                    "bsr code, map page, zip link or folder"
                } else {
                    "Score id or link"
                };
                let edit = egui::TextEdit::singleline(&mut self.open_text)
                    .id(edit_id)
                    .frame(egui::Frame::NONE)
                    .font(font(15.0, Weight::Regular))
                    .text_color(style::TEXT)
                    .hint_text(
                        egui::RichText::new(placeholder)
                            .color(style::FAINT)
                            .font(font(15.0, Weight::Regular)),
                    )
                    .desired_width(field.width() - 28.0)
                    .align(Align2::LEFT_CENTER);
                let er = ui.put(field.shrink2(vec2(14.0, 0.0)), edit);
                // Not on iOS: the focus would raise the on-screen keyboard over half the start page.
                if self.focus_field && !cfg!(target_os = "ios") {
                    er.request_focus();
                }
                self.focus_field = false;
                if er.changed() {
                    self.open_error = false;
                }
                let submit = er.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter));
                let orr = ui.interact(open, Id::unique("open-button"), Sense::CLICK);
                widgets::probe(ui, || "field:open".into(), field, Some(focused));
                widgets::probe(ui, || "button:open".into(), open, None);
                let fill = if orr.is_pointer_button_down_on() {
                    style::ACCENT_PRESS
                } else if orr.hovered() {
                    style::ACCENT_HOVER
                } else {
                    style::ACCENT
                };
                ui.painter().rect_filled(open, 12.0, fill);
                ui.painter().text(
                    open.center(),
                    Align2::CENTER_CENTER,
                    "Open",
                    of,
                    Color32::WHITE,
                );
                // The file dialog with the tab's types; a map's folder is picked by its Info.dat.
                let tip = if maps {
                    "Open a map .zip, or a map's folder (its Info.dat)"
                } else {
                    "Open a file (.bsor, a map .zip, .bplist), or a map's folder (its Info.dat)"
                };
                let fr = ui
                    .interact(folder, Id::unique("open-folder"), Sense::CLICK)
                    .on_hover_text(tip);
                ui.painter().rect_filled(
                    folder,
                    12.0,
                    if fr.hovered() {
                        rgba(255, 255, 255, 0.12)
                    } else {
                        rgba(255, 255, 255, 0.06)
                    },
                );
                ui.painter().rect_stroke(
                    folder,
                    12.0,
                    Stroke::new(1.0, rgba(255, 255, 255, 0.14)),
                    StrokeKind::Inside,
                );
                self.icons.paint(
                    ui,
                    "folder-open",
                    Rect::from_center_size(folder.center(), vec2(18.0, 18.0)),
                    style::TEXT,
                );
                widgets::probe(ui, || "button:startFile".into(), folder, None);
                if fr.clicked() {
                    actions.push(Action::FileDialog(if maps {
                        crate::platform::FileDialog::StartMaps
                    } else {
                        crate::platform::FileDialog::StartReplays
                    }));
                    self.file_open_serial = Some(view.serial);
                }
                let text = self.open_text.trim().to_owned();
                let (hint_text, error) = hint_of(&text, self.open_error);
                hint(
                    ui,
                    pos2(inner.left() + 2.0, fy + 42.0 + 10.0),
                    inner.width(),
                    &hint_text,
                    if error {
                        Color32::from_rgb(0xff, 0x8a, 0x8a)
                    } else {
                        style::DIM
                    },
                );
                list_top = rect.bottom() + 14.0;
                if (submit || orr.clicked()) && !text.is_empty() {
                    match describe(&text, maps) {
                        Ok(_) => {
                            actions.push(Action::Open {
                                text: text.clone(),
                                maps,
                            });
                            self.open_box = false;
                            self.open_error = false;
                        }
                        Err(_) => self.open_error = true,
                    }
                } else if submit || orr.clicked() {
                    self.focus_field = true;
                }
            });
        // The one-time file-association card at the start page's foot.
        let card = view.assoc.ask && !view.has_load && self.open_box;
        let bottom = screen.bottom() - 16.0 - if card { links::CARD_H + 10.0 } else { 0.0 };
        if list_top.is_finite() && self.open_box {
            self.start_list(
                &ctx,
                screen.center().x - w / 2.0,
                list_top,
                w,
                bottom,
                view,
                actions,
            );
        }
        if card {
            let r = Rect::from_min_size(
                pos2(
                    screen.center().x - w / 2.0,
                    screen.bottom() - 16.0 - links::CARD_H,
                ),
                vec2(w, links::CARD_H),
            );
            self.consent_card(&ctx, r, actions);
        }
    }
}

/// A GIF's first 200 frames as 128 px thumbnails with their end times (s; a delay under 20 ms plays as 100 ms, as
/// browsers do); empty for a still.
fn gif_frames(ctx: &egui::Context, bytes: &[u8]) -> Vec<(egui::TextureHandle, f64)> {
    use image::AnimationDecoder;
    let Ok(dec) = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut end = 0.0;
    for (k, f) in dec.into_frames().take(200).enumerate() {
        let Ok(f) = f else { break };
        let (n, d) = f.delay().numer_denom_ms();
        let ms = if d == 0 {
            100.0
        } else {
            f64::from(n) / f64::from(d)
        };
        end += if ms < 20.0 { 0.1 } else { ms / 1000.0 };
        let img = image::DynamicImage::ImageRgba8(f.into_buffer())
            .thumbnail(128, 128)
            .to_rgba8();
        let tex = ctx.load_texture(
            format!("avatar-frame-{k}"),
            egui::ColorImage::from_rgba_unmultiplied(
                [img.width() as usize, img.height() as usize],
                img.as_raw(),
            ),
            egui::TextureOptions::LINEAR,
        );
        out.push((tex, end));
    }
    if out.len() < 2 {
        out.clear();
    }
    out
}

fn finite(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

/// The colour cells' grid (cells at least 96 px wide, 6 apart) below `y`: its rect and each cell's.
fn cell_grid(n: usize, left: f32, width: f32, y: f32) -> (Rect, impl Fn(usize) -> Rect) {
    let inner = width - 20.0;
    let cols = (((inner + 6.0) / (96.0 + 6.0)).floor() as usize).max(1);
    let cw = (inner - 6.0 * (cols - 1) as f32) / cols as f32;
    let ch = 8.0 + 30.0 + 4.0 + 14.0 + 8.0;
    let rows = n.div_ceil(cols);
    let grid = Rect::from_min_size(
        pos2(left + 10.0, y + 6.0),
        vec2(inner, rows as f32 * (ch + 6.0) - 6.0),
    );
    (grid, move |k: usize| {
        Rect::from_min_size(
            pos2(
                grid.left() + (k % cols) as f32 * (cw + 6.0),
                grid.top() + (k / cols) as f32 * (ch + 6.0),
            ),
            vec2(cw, ch),
        )
    })
}

/// The settings' defaults (the object switches' too) the panel's resets go back to.
fn defaults_obj() -> &'static bsr_shell::settings::Obj {
    static D: std::sync::OnceLock<bsr_shell::settings::Obj> = std::sync::OnceLock::new();
    D.get_or_init(|| bsr_shell::settings::panel_defaults(true))
}

/// A value as compared: ranges store their input's string, the defaults numbers; colours in any case.
fn reset_norm(v: Option<&Json>) -> String {
    match v {
        None => "undefined".into(),
        Some(Json::Str(s)) => {
            let hex =
                s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit());
            if hex {
                s.to_lowercase()
            } else if let Some(n) = s.trim().parse::<f64>().ok().filter(|n| n.is_finite()) {
                bsr_shell::json::js_number(n)
            } else {
                s.clone()
            }
        }
        Some(j @ (Json::Obj(_) | Json::Arr(_))) => j.stringify(),
        Some(j) => j.to_js_string(),
    }
}

/// Whether the value a change of the row changes (the page layer's when it holds the key, else the user's) differs from
/// the default; false for a key without a default.
fn reset_changed(s: &Settings, key: &str) -> bool {
    let Some(d) = bsr_shell::json::obj_get(defaults_obj(), key) else {
        return false;
    };
    let v = if s.holder(key) == Some(bsr_shell::settings::Holder::Page) {
        s.get(key)
    } else {
        s.user_value(key)
    };
    reset_norm(v) != reset_norm(Some(d))
}

/// A key's default as the reset writes it (a range's as its input's string, as the slider stores it).
fn reset_value(key: &str) -> Json {
    let d = bsr_shell::json::obj_get(defaults_obj(), key)
        .cloned()
        .unwrap_or(Json::Null);
    let range = panes::panes(&|k: &str| bsr_shell::json::obj_get(defaults_obj(), k).is_some())
        .iter()
        .flat_map(|p| p.items.iter())
        .any(|i| matches!(i, panes::Item::Row { controls, .. } if controls.iter().any(|c| matches!(c, panes::Control::Range { key: k, .. } if *k == key))));
    match (&d, range) {
        (Json::Num(n), true) => Json::Str(bsr_shell::json::js_number(*n)),
        _ => d,
    }
}

/// The keys a row's controls set (the hidden gradient input of a highlight row too).
fn control_keys(c: &panes::Control) -> Vec<String> {
    match c {
        panes::Control::Check(k) | panes::Control::Color(k) => vec![(*k).to_owned()],
        panes::Control::Range { key, .. } | panes::Control::Select { key, .. } => {
            vec![(*key).to_owned()]
        }
        panes::Control::HlPaint { key, .. } => vec![
            (*key).to_owned(),
            format!("{key}Color"),
            format!("{key}Gradient"),
        ],
        panes::Control::Jd => Vec::new(),
    }
    .into_iter()
    .filter(|k| bsr_shell::json::obj_get(defaults_obj(), k).is_some())
    .collect()
}

/// A changed row's ↺ after its label: a click sets each changed key back to its default.
fn row_reset(ui: &egui::Ui, label: Rect, keys: &[&str], s: &Settings, actions: &mut Vec<Action>) {
    let changed: Vec<&str> = keys
        .iter()
        .copied()
        .filter(|k| reset_changed(s, k))
        .collect();
    if changed.is_empty() {
        return;
    }
    let r = Rect::from_min_size(
        pos2(label.right() + 2.0, label.center().y - 10.0),
        vec2(20.0, 20.0),
    );
    let defaults: Vec<String> = changed
        .iter()
        .map(|k| reset_value(k).to_js_string())
        .collect();
    let resp = ui
        .interact(r, Id::unique(("row-reset", changed[0])), Sense::CLICK)
        .on_hover_text(format!("Reset to default ({})", defaults.join(", ")));
    if resp.hovered() {
        ui.painter().rect_filled(r, 6.0, rgba(232, 49, 125, 0.3));
    }
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        "\u{21ba}",
        font(13.0, Weight::Regular),
        if resp.hovered() {
            Color32::WHITE
        } else {
            style::FAINT
        },
    );
    widgets::probe(ui, || format!("reset:{}", changed[0]), r, None);
    let keys = focus::item(ui, resp.id, r, 6.0, resp.clicked());
    if resp.clicked() || keys.activate() {
        for k in changed {
            actions.push(Action::Set(k.to_owned(), reset_value(k)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_seconds_as_timeline_js() {
        assert_eq!(format_seconds(0.0), "0:00");
        assert_eq!(format_seconds(65.9), "1:05");
        assert_eq!(format_seconds(3725.0), "1:02:05");
        assert_eq!(format_seconds(f64::NAN), "0:00");
    }

    #[test]
    fn describes_the_forms() {
        assert_eq!(
            describe("35116810", false).unwrap(),
            "BeatLeader score 35116810 — Enter to open"
        );
        assert!(describe("3f2a1", true)
            .unwrap()
            .starts_with("BeatSaver map 3f2a1"));
        assert!(describe("not a thing at all", true).is_err());
    }
}
