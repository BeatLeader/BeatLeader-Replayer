mod action;
mod bar;
pub mod cards;
mod clip;
mod difficulty;
mod dismiss;
mod envbg;
pub mod extras;
mod focus;
mod format;
mod frame;
pub mod glass;
mod hsv;
mod hsvpreview;
mod icons;
pub(crate) mod input;
pub mod links;
mod live;
mod loadtext;
pub mod mapview;
mod overlays;
mod pictures;
mod playlist;
mod playlist_head;
mod playlist_picker;
mod playlist_vote;
mod reesabers;
mod settings;
mod start;
pub mod style;
pub mod timeline;
mod view;
mod widgets;

use std::time::Instant;

use egui::Rect;

pub use action::{Action, AddTarget, NotesChoice, RandomAction};
pub use bar::Popover;
pub use difficulty::difficulty_name;
use dismiss::Places;
pub use frame::{UiFrame, UiPainter};
pub use icons::Icon;
use icons::Icons;
pub(crate) use live::LiveScript;
pub use reesabers::ReeScript;
pub use settings::banner::MapSettingsView;
pub(crate) use settings::CustomScript;
pub use settings::{PosePart, Tab};
pub use view::{CinemaView, SkipKind, SongInfo, StartItem, StartList, View};

pub struct Ui {
    pub ctx: egui::Context,
    state: egui_winit::State,
    painter: Option<UiPainter>,
    icons: Icons,
    output: Option<UiFrame>,
    pub hidden: bool,
    pub popover: Option<Popover>,
    pub settings_open: bool,
    pub tab: Tab,
    tab_chosen: bool,
    tab_to_reopen: Option<Tab>,
    settings_search: String,
    searched: String,
    search_hits: Option<std::sync::Arc<settings::Hits>>,
    tab_before_search: Option<Tab>,
    pub picker_open: bool,
    picker_serial: u32,
    pub open_box: bool,
    pub open_maps: bool,
    pub open_text: String,
    open_error: bool,
    focus_field: bool,
    last_activity: Instant,
    cover: Option<(u32, Option<egui::TextureHandle>)>,
    avatar: Option<(usize, Option<egui::TextureHandle>)>,
    avatar_anim: Vec<(egui::TextureHandle, f64)>,
    avatar_start: Instant,
    select_open: Option<&'static str>,
    /// The Rendering tab's open dropdown.
    render_select_open: Option<String>,
    places: Places,
    previous_places: Places,
    press_at: Option<egui::Pos2>,
    modifiers: winit::keyboard::ModifiersState,
    timeline_hover: Option<f64>,
    pub timeline_press: Option<f64>,
    timeline_press_before: Option<f64>,
    /// (time_seconds, preview_rect_pts, viewport_rect_pts) for Player::set_timeline_preview.
    pub timeline_preview: Option<(f64, Rect, Rect)>,
    markers: Vec<(egui::TextureHandle, egui::TextureHandle)>,
    start_covers: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    spectrum_tex: Option<(usize, egui::TextureHandle)>,
    precision_edit: Option<(usize, usize, String)>,
    beat_edit: Option<String>,
    pub leaderboard_open: bool,
    leaderboard_page: u32,
    leaderboard_anchor: Rect,
    leaderboard_hover: Option<(String, Instant, bool)>,
    leaderboard_key: String,
    avatars: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    flags: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    pub maps_filter: String,
    maps_shown: usize,
    pub context_menu: Option<egui::Pos2>,
    scroll_section: Option<String>,
    pub help_open: bool,
    pub drop_hover: bool,
    pub crash: Option<String>,
    pub manual_hidden: bool,
    pub probe: Option<widgets::Probe>,
    chip_rects: [Rect; 2],
    card_rects: [Rect; 2],
    card_pinned: Option<usize>,
    card_open: Option<usize>,
    banner_details: bool,
    pane_ms: Option<std::sync::Arc<MapSettingsView>>,
    pane_tab: Tab,
    /// BeatLeader said who is logged in: the login's settings take changes.
    pane_logged_in: bool,
    motion_checked: Option<(Instant, bool)>,
    env_tex: Vec<(u64, egui::TextureHandle, Option<egui::TextureHandle>)>,
    load_text: loadtext::LoadText,
    bar_seen: bool,
    zoom_known: Option<f32>,
    hsv: hsv::HsvUi,
    pub reesabers: reesabers::ReeUi,
    custom: settings::CustomUi,
    sub_tabs: [settings::SubTabs; 2],
    gradient_open: Option<&'static str>,
    playlist_picker: Option<playlist_picker::PickerTarget>,
    /// The target the app's BeatLeader part was opened for.
    playlist_picker_opened: Option<playlist_picker::PickerTarget>,
    playlist_picker_name: String,
    playlist_picker_note: String,
    playlist_picker_note_serial: u64,
    playlist_picker_title: String,
    playlist_picker_title_focus: bool,
    /// The playlist's info form: its title and description as typed.
    playlist_info: Option<(String, String)>,
    playlist_info_wanted: bool,
    playlist_vote_confirm: bool,
    playlist_link: String,
    add_base: Option<AddTarget>,
    seen_serial: u32,
    reset_toast: Option<settings::ResetToast>,
    crash_vivify: bool,
    file_open_serial: Option<u32>,
    effects: bsr_shell_play::mapview::EffectsButton,
    live_pictures: live::Pictures,
    live_chat: live::ChatUi,
    live_seen: bool,
    clip: Option<clip::ClipEdit>,
}

impl Ui {
    pub fn show_section(&mut self, tab: Tab, section: &str) {
        self.open_settings_at(tab, Some(section));
    }

    fn open_settings_at(&mut self, tab: Tab, section: Option<&str>) {
        self.settings_open = true;
        self.popover = None;
        self.tab = tab;
        self.tab_chosen = true;
        self.scroll_section = section.map(str::to_owned);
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
        let painter = UiPainter::new(device, format);
        Ok(Ui {
            ctx,
            state,
            painter: Some(painter),
            icons: Icons::new(),
            output: None,
            hidden: false,
            popover: None,
            settings_open: false,
            tab: Tab::Player,
            tab_chosen: false,
            tab_to_reopen: None,
            settings_search: String::new(),
            searched: String::new(),
            search_hits: None,
            tab_before_search: None,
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
            render_select_open: None,
            places: Places::default(),
            previous_places: Places::default(),
            press_at: None,
            modifiers: Default::default(),
            timeline_hover: None,
            timeline_press: None,
            timeline_press_before: None,
            timeline_preview: None,
            markers: Vec::new(),
            start_covers: std::collections::HashMap::new(),
            spectrum_tex: None,
            precision_edit: None,
            beat_edit: None,
            leaderboard_open: false,
            leaderboard_page: 1,
            leaderboard_anchor: Rect::NOTHING,
            leaderboard_hover: None,
            leaderboard_key: String::new(),
            avatars: std::collections::HashMap::new(),
            flags: std::collections::HashMap::new(),
            maps_filter: String::new(),
            maps_shown: 120,
            context_menu: None,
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
            pane_tab: Tab::Player,
            pane_logged_in: false,
            motion_checked: None,
            env_tex: Vec::new(),
            load_text: loadtext::LoadText::default(),
            bar_seen: false,
            zoom_known: None,
            hsv: hsv::HsvUi::default(),
            reesabers: reesabers::ReeUi::default(),
            custom: settings::CustomUi::default(),
            sub_tabs: Default::default(),
            gradient_open: None,
            playlist_picker: None,
            playlist_picker_opened: None,
            playlist_picker_name: String::new(),
            playlist_picker_note: String::new(),
            playlist_picker_note_serial: 0,
            playlist_picker_title: bsr_shell_library::playlist::picker::NEW_TITLE.into(),
            playlist_picker_title_focus: false,
            playlist_info: None,
            playlist_info_wanted: false,
            playlist_vote_confirm: false,
            playlist_link: String::new(),
            add_base: None,
            seen_serial: 0,
            reset_toast: None,
            crash_vivify: false,
            file_open_serial: None,
            effects: Default::default(),
            live_pictures: Default::default(),
            live_chat: Default::default(),
            live_seen: false,
            clip: None,
        })
    }
}
