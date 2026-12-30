use bsr_shell_core::json::Json;
use bsr_shell_core::query::Params;
use bsr_shell_core::volume::{stored_volume, VolumeKey};
use bsr_shell_play::custom_models::beatmods;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{App, CACHE_CAP_KEY, UI_ZOOM_KEY, VSYNC_KEY};
use crate::load::{PreviewMap, Source};
use crate::platform::FileDialog;
use crate::ui::{Action, Icon, PosePart};

impl App {
    /// False: the window's action (Fullscreen).
    pub fn apply(&mut self, action: Action) -> bool {
        use Action as A;
        match action {
            A::CinemaOffset(delta) => self.cinema_offset(delta),
            A::CinemaTotalOffset(ms) => self.cinema_total_offset(ms),
            A::SideViewFullscreen(view) => self.toggle_side_view_fullscreen(view),
            A::TogglePlay => self.toggle_play(),
            A::Home => self.go_home(),
            A::Vsync(on) => self.set_vsync(on),
            A::Seek(t) => self.seek(t),
            A::SeekBeat(beat) => self.seek_beat(beat),
            A::Speed(rate) => self.set_speed(rate),
            A::Volume(key, value) => self.set_volume(key, value),
            A::Set(key, value) => self.set(&key, value),
            A::TrailType(value) => self.pick_trail_type(&value),
            A::Open { text, maps } => self.open_text(&text, maps),
            A::PassThrough(on) => self.set_pass_through(on),
            A::Notes(choice) => self.set_notes(choice),
            A::Difficulty { mode, difficulty } => self.open_difficulty(mode, difficulty),
            A::Pov(on) => {
                let calls = self.cameras.set_pov(&mut self.settings, on, false);
                self.dispatch(calls);
            }
            A::ToggleFollow360 => {
                if self.player.is_rotation_mode() {
                    if self.cameras.active() {
                        let calls = self.cameras.set_pov(&mut self.settings, false, false);
                        self.dispatch(calls);
                        self.follow_360 = true;
                    } else {
                        self.follow_360 = !self.follow_360;
                    }
                    self.player.set_follow_360(self.follow_360);
                    self.notify(
                        if self.follow_360 {
                            "360° Follow Camera"
                        } else {
                            "Free Camera"
                        },
                        Some(if self.follow_360 {
                            Icon::RotateRight
                        } else {
                            Icon::Video
                        }),
                    );
                }
            }
            A::CameraPreset(which) => {
                let calls = self.cameras.preset(&mut self.settings, which);
                self.dispatch(calls);
            }
            A::CameraSave => {
                self.cameras.save(&mut self.settings);
                self.dispatch(Vec::new());
            }
            A::CameraRestore => self.restore_camera(),
            A::FreeCameraPose(part, value) => match part {
                PosePart::X => self.cameras.position[0] = value,
                PosePart::Y => self.cameras.position[1] = value,
                PosePart::Z => self.cameras.position[2] = value,
                PosePart::Pitch => self.cameras.pitch = value,
                PosePart::Yaw => self.cameras.yaw = value,
            },
            A::Fullscreen => return false,
            A::LoadList(which) => self.load_start_list(which.min(1)),
            A::Precision(precision) => self.set_precision(precision),
            A::PrecisionSlot(slot) => self.set_precision_slot(slot),
            A::Leaderboard(page) => {
                self.leaderboard_page = page.max(1);
                self.leaderboard_want(self.leaderboard_page);
            }
            A::OpenScore(id) => self.open_map_score(id),
            A::BackToPreview => self.back_to_preview(),
            A::Prefetch(id) => self.prefetch(id),
            A::OpenUrl(url) => {
                let allowed = open_site_url(&url);
                self.event("openUrl", json!({"url": url, "allowed": allowed}));
            }
            A::Cards(song) => self.cards_wanted = Some(song || self.cards_wanted == Some(true)),
            A::Skip => self.skip_now(),
            A::MapSettingsApply(on) => self.map_settings_apply(on),
            A::FileDialog(kind) => self.open_file_dialog(kind),
            A::HsvSelect(id) => self.hsv_select(&id),
            A::HsvAdd {
                name,
                json,
                message,
            } => {
                self.hsv_add(&name, json, None);
                if let Some(message) = message {
                    self.hsv_message(&message, false);
                }
            }
            A::HsvEdit { id, json } => self.hsv_edit(&id, json),
            A::HsvRename { id, name } => self.hsv_rename(&id, &name),
            A::HsvDelete(id) => self.hsv_delete(&id),
            A::HsvUndo => self.hsv_undo(),
            A::HsvMessage { text, error } => self.hsv_message(&text, error),
            A::HsvImportText { text, name } => {
                self.hsv_import_text(&text, &name);
            }
            A::HsvImportUrl(link) => self.hsv_import_url(&link),
            A::HsvImportShared => self.hsv_import_shared(),
            A::HsvExport => self.hsv_export(),
            A::HsvStats => self.hsv_stats_step(),
            A::PlaylistOpen(text) => match bsr_shell_core::query::parse_playlist_id(&text) {
                Some(id) => self.playlist_open(&id),
                None => self.notify("Not a BeatLeader playlist id or link", Some(Icon::ListUl)),
            },
            A::PlaylistOpenFile { path, own } => self.playlist_open_file(&path, own),
            A::PlaylistPlay(index, key) => {
                self.playlist.autoplaying = false;
                self.playlist_play(index, key);
            }
            A::PlaylistStep(direction) => {
                self.playlist.autoplaying = false;
                self.playlist_go(direction);
            }
            A::PlaylistClose => self.playlist_close(),
            A::PlaylistAdd { file, new, target } => self.playlist_add(file, new, &target),
            A::PlaylistAddFolder { file, new, dir } => self.playlist_add_folder(file, new, &dir),
            A::PlaylistRemove(index) => self.playlist_remove(index),
            A::PlaylistEdit(edit) => self.playlist_edit(edit),
            A::Picker(action) => self.playlist_picker_action(action),
            A::CacheCap(mb) => self.set_cache_cap(mb),
            A::ClearMapsFolder => self.clear_maps_folder(),
            A::ProfileColor(index, value) => self.profile_color(index, value),
            A::ResetColors => self.reset_colors(),
            A::Account(action) => self.account_action(action),
            A::Render(action) => self.render_action(action),
            A::Clip(action) => self.clip_action(action),
            A::HsvServer(action) => self.hsv_server_action(action),
            // main.rs relaunches.
            A::ReloadNoVivify | A::ReloadNoCustomModels | A::Reload => {}
            A::MapsRefresh => self.refresh_my_maps(),
            A::JumpDistanceInput(value) => self.jump_distance_input(value),
            A::JumpDistanceDefault => self.jump_distance_default(),
            A::UiZoom(zoom) => self.set_ui_zoom(zoom),
            A::MapsLocal(on) => self.set_maps_local(on),
            A::MapsWip(on) => self.set_maps_wip(on),
            A::WantMyMaps => self.want_my_maps(false),
            A::PickMapsFolder => self.pick_maps_folder(),
            A::MapCover(path) => self.want_cover(path),
            A::Random(action) => self.random_action(action),
            A::CopyLink { time, camera } => self.copy_link(time, camera),
            A::CopyAppLink => self.copy_app_link(),
            A::Assoc(action) => self.assoc_action(action),
            A::Ree(action) => self.reesabers_action(action),
            A::Custom(action) => self.custom_action(action),
            A::OpenMap(dir) => {
                self.open_query(Source::preview(PreviewMap::Folder(dir)), &Params::default())
            }
            A::LiveGo => self.go_live(),
            A::LiveChat => self.live_chat_toggle(),
            A::Live(action) => self.live_action(action),
            A::OpenChatLink(url) => {
                if url.starts_with("https://") || url.starts_with("http://") {
                    crate::platform::open_url(&url);
                }
            }
        }
        true
    }

    /// None: Main's.
    fn toggle_side_view_fullscreen(&mut self, view: Option<usize>) {
        let call = self.applier.toggle_fullscreen(&self.settings, view);
        self.dispatch(vec![call]);
        self.event("sideViewFullscreen", json!({"view": view}));
    }

    fn set_vsync(&mut self, on: bool) {
        self.store.set(VSYNC_KEY, Json::Bool(on));
        self.event("vsync", json!({"on": on}));
    }

    /// Stored clamped, as a string.
    fn set_volume(&mut self, key: VolumeKey, value: f64) {
        self.set(key.setting(), Json::Str(stored_volume(value)));
    }

    fn open_text(&mut self, text: &str, maps: bool) {
        let mut params = Params::default();
        match crate::load::source_of_text(text, Some(maps), &mut params) {
            Ok(Some(source)) => self.open_query(source, &params),
            Ok(None) => self.event("notice", json!({"text": "Nothing to open"})),
            Err(e) => self.event("notice", json!({"text": e})),
        }
    }

    fn open_difficulty(&mut self, mode: String, difficulty: String) {
        let Some(load) = &self.load else { return };
        let Source::Preview { map, .. } = load.loader.source.clone() else {
            return;
        };
        let source = Source::Preview {
            map,
            mode: Some(mode),
            difficulty: Some(difficulty),
            pass_through: self.pass_through,
        };
        self.open_query(source, &Params::default());
    }

    fn restore_camera(&mut self) {
        self.cameras.restore(&mut self.settings);
        let calls = if self.cameras.active() {
            self.cameras.set_pov(&mut self.settings, false, false)
        } else {
            Vec::new()
        };
        self.dispatch(calls);
    }

    fn open_file_dialog(&mut self, kind: FileDialog) {
        if self.pending_file.is_none() {
            self.pending_file = Some((kind, crate::platform::file_dialog(kind, String::new())));
        }
    }

    fn set_cache_cap(&mut self, mb: u64) {
        self.store.set(CACHE_CAP_KEY, Json::Num(mb as f64));
        self.net.set_cache_cap(mb << 20, self.opts.cache_dry, None);
        self.event("cacheCap", json!({"mb": mb}));
    }

    fn set_ui_zoom(&mut self, zoom: f32) {
        let zoom = zoom as f64;
        self.store
            .set(UI_ZOOM_KEY, Json::Num((zoom * 100.0).round() / 100.0));
        self.notify(
            &format!("UI scale: {}%", (zoom * 100.0).round()),
            Some(Icon::Expand),
        );
    }
}

pub(crate) static URL_PROOF: AtomicBool = AtomicBool::new(false);

fn open_site_url(url: &str) -> bool {
    let allowed = url.starts_with("https://beatleader.com/")
        || url.starts_with("https://beatsaver.com/maps/")
        || url.starts_with(beatmods::PAGE);
    if allowed && !URL_PROOF.load(Ordering::Relaxed) {
        crate::platform::open_url(url);
    }
    allowed
}
