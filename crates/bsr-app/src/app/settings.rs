use bsr_shell_core::json::Json;
use bsr_shell_core::settings::trails::trail_type_pick;
use bsr_shell_play::settings_apply::{brighten, Call, SCHEME_KEYS};

use super::colors::color_schemes;
use super::App;
use crate::app::setting_keys as keys;
use crate::platform::FileDialog;

fn rgb(v: [f64; 3]) -> [f32; 3] {
    v.map(|x| x as f32)
}

fn bright_variant(key: &str) -> Option<String> {
    match key {
        keys::RED_BG_COLOR | keys::BLUE_BG_COLOR => Some(key.replace("BG", "BrightBG")),
        keys::RED_EVENT_COLOR | keys::BLUE_EVENT_COLOR => Some(key.replace("Event", "BrightEvent")),
        _ => None,
    }
}

impl App {
    pub fn pick_trail_type(&mut self, value: &str) {
        let picks = trail_type_pick(&|k| self.settings.get(k).cloned(), value);
        for (key, value) in picks {
            self.set(key, value);
        }
    }

    pub fn set(&mut self, key: &str, value: Json) {
        if key == keys::HIT_SOUND_CHOICE {
            self.hit_sound_choice_changing(&value);
        }
        if key == keys::COLOR_PRESET {
            self.apply_color_preset(value.as_str().unwrap_or(""));
            return;
        }
        let bright = bright_variant(key);
        if bright.is_some() || SCHEME_KEYS.contains(&key) {
            let color = value.to_js_string();
            self.settings.write(key, value);
            if let Some(bright) = bright {
                self.settings.write(&bright, Json::str(&brighten(&color)));
            }
            if SCHEME_KEYS.contains(&key) {
                self.settings.write(keys::COLOR_PRESET, Json::str("custom"));
            }
            self.settings.sync();
        } else {
            self.settings.set(key, value);
        }
        let calls = self.key_calls(key);
        self.dispatch(calls);
        if key == keys::PLAYLIST_DIFFICULTIES || key == keys::PLAYLIST_PICK {
            self.playlist_difficulties_changed();
        }
    }

    /// Custom without a stored sound opens the file dialog; a cancel goes back to `hit_sound_previous`.
    fn hit_sound_choice_changing(&mut self, value: &Json) {
        let before = self
            .settings
            .get(keys::HIT_SOUND_CHOICE)
            .and_then(Json::as_str)
            .unwrap_or("click")
            .to_owned();
        if value.as_str() == Some("custom") {
            if before != "custom" || self.hit_sound_previous.is_none() {
                self.hit_sound_previous = Some(before);
            }
            let stored = self
                .settings
                .get(keys::HIT_SOUND)
                .and_then(Json::as_str)
                .is_some_and(|b| !b.is_empty());
            if !stored && self.pending_file.is_none() {
                let kind = FileDialog::HitSound;
                self.pending_file = Some((kind, crate::platform::file_dialog(kind, String::new())));
            }
        } else if let Some(choice) = value.as_str() {
            self.hit_sound_previous = Some(choice.to_owned());
        }
    }

    /// 'custom' or an unknown id changes nothing.
    fn apply_color_preset(&mut self, id: &str) {
        let Some(preset) = color_schemes().iter().find(|p| p.id == id) else {
            return;
        };
        for key in SCHEME_KEYS {
            if let Some(color) = preset.colors.get(key).and_then(|c| c.as_str()) {
                self.settings.write(key, Json::str(color));
            }
        }
        for (from, to) in [
            (keys::RED_EVENT_COLOR, keys::RED_BRIGHT_EVENT_COLOR),
            (keys::BLUE_EVENT_COLOR, keys::BLUE_BRIGHT_EVENT_COLOR),
        ] {
            let color = self
                .settings
                .get(from)
                .map(Json::to_js_string)
                .unwrap_or_default();
            self.settings.write(to, Json::str(&brighten(&color)));
        }
        self.settings.write(keys::COLOR_PRESET, Json::str(id));
        self.settings.sync();
        let calls = self
            .applier
            .changed(&self.settings, Some(keys::COLOR_PRESET));
        self.dispatch(calls);
    }

    pub(super) fn apply_changed(&mut self, changed: Vec<String>) {
        for key in changed {
            let calls = self.key_calls(&key);
            self.dispatch(calls);
        }
    }

    /// The page's listeners for a key someone else set: the applier's and the camera's.
    fn key_calls(&mut self, key: &str) -> Vec<Call> {
        let mut calls = self.applier.changed(&self.settings, Some(key));
        calls.extend(self.cameras.setting_changed(&mut self.settings, key));
        calls
    }

    pub fn dispatch(&mut self, calls: Vec<Call>) {
        for call in calls {
            self.call(call);
        }
        for key in self.cameras.take_changed() {
            let calls = self.applier.changed(&self.settings, Some(key));
            for call in calls {
                self.call(call);
            }
        }
    }

    fn call(&mut self, call: Call) {
        let p = &mut self.player;
        let f = |x: f64| x as f32;
        let u = bsr_shell_core::number::to_uint32;
        match call {
            Call::SetFpv {
                x_offset,
                y_offset,
                z_offset,
                x_rotation,
                y_rotation,
                z_rotation,
                position_smoothing,
                rotation_smoothing,
                force_upright,
                fov,
                upright_tilt,
            } => p.set_fpv(
                f(x_offset),
                f(y_offset),
                f(z_offset),
                f(x_rotation),
                f(y_rotation),
                f(z_rotation),
                f(position_smoothing),
                f(rotation_smoothing),
                force_upright,
                f(fov),
                f(upright_tilt),
            ),
            Call::SetCameraMode(m) => p.set_camera_mode(u(m)),
            Call::SetPreviewPlayer {
                fov,
                z_offset,
                x_rotation,
                height,
            } => p.set_preview_player(f(fov), f(z_offset), f(x_rotation), f(height)),
            Call::SetFreeCamera {
                x,
                y,
                z,
                yaw,
                pitch,
                fov,
            } => p.set_free_camera(f(x), f(y), f(z), f(yaw), f(pitch), f(fov)),
            Call::SnapCamera => p.snap_camera(),
            Call::SetView {
                no_jumps,
                modifier_visuals,
                smoothing_ms,
                saber_offset,
                tricks,
                highlight_errors,
                highlight_perfect,
            } => p.set_view(
                no_jumps,
                modifier_visuals,
                f(smoothing_ms),
                f(saber_offset),
                tricks,
                highlight_errors,
                highlight_perfect,
            ),
            Call::SetStartJump { kind, value } => p.set_start_jump(u(kind), f(value)),
            Call::SetJump { kind, value } => p.set_jump(u(kind), f(value)),
            Call::SetColors(j) => {
                if let Err(e) = p.set_colors(&j) {
                    eprintln!("colors: {}", e.0);
                }
            }
            Call::SetSwitches {
                debris,
                saber_width,
                saber_length,
                saber_rotation,
                cut_sparks,
                custom_trail_saber_colors,
                custom_trail_flip,
                custom_trail_clamp,
            } => p.set_switches(bsr_player::Switches {
                debris,
                saber_width: f(saber_width),
                saber_length: f(saber_length),
                saber_rotation: f(saber_rotation),
                cut_sparks,
                custom_trail_saber_colors,
                custom_trail_flip,
                custom_trail_clamp,
            }),
            Call::SetGameTrail { length, cover } => p.set_game_trail(f(length), f(cover)),
            Call::SetTrailStyle {
                kinds,
                lengths,
                good,
                bad,
                cover,
                tip,
            } => p.set_trail_style(
                kinds.map(|kind| bsr_player::HandTrail::from_code(u(kind))),
                lengths.map(f),
                &rgb(good),
                &rgb(bad),
                f(cover),
                tip,
            ),
            Call::LoadHeadsetModel => {
                let obj = include_str!("../../../../web/assets/models/quest.obj");
                p.set_headset_model(obj);
            }
            Call::SetDebugViews {
                hitboxes,
                axes,
                headset,
                gaze,
                gaze_smoothing_ms,
            } => p.set_debug_views(hitboxes, axes, f(headset), gaze, f(gaze_smoothing_ms)),
            Call::SetSongView {
                grid,
                spectrogram,
                channels,
                relief,
            } => p.set_song_view(grid, spectrogram, channels, relief),
            Call::SetGameOptions {
                hide_spawn_effect,
                arc_intensity,
                trail_intensity,
                smoke,
                screen_displacement,
                shockwaves,
                mirror,
                bloom,
                precise_particles,
            } => p.set_game_options(
                hide_spawn_effect,
                f(arc_intensity),
                f(trail_intensity),
                smoke,
                screen_displacement,
                shockwaves,
                u(mirror),
                bloom,
                precise_particles,
            ),
            Call::SetAntiAliasing(l) => p.set_anti_aliasing(u(l)),
            Call::SetEffectsFilter(x) => p.set_effects_filter(u(x)),
            Call::SetEnvParts(json) => p.set_env_parts(&json),
            Call::SetSideView {
                index,
                enabled,
                frustum,
                far,
                pan_x,
                pan_y,
            } => p.set_side_view(u(index), enabled, f(frustum), f(far), f(pan_x), f(pan_y)),
            Call::SetSideViewFullscreen(i) => {
                p.set_side_view_fullscreen(bsr_shell_core::number::to_int32(i))
            }
            Call::SetChroma {
                events_disabled,
                environment_disabled,
                note_colors_disabled,
            } => p.set_chroma(events_disabled, environment_disabled, note_colors_disabled),
            Call::SetNoteStyle {
                scale,
                outline_width,
                gradient_speed,
                outline_glow,
                paints,
            } => p.set_note_style(
                f(scale),
                f(outline_width),
                f(gradient_speed),
                outline_glow,
                &paints,
            ),
            Call::PitchCompensation { enabled, threshold } => {
                self.audio.set_pitch_compensation(enabled, threshold)
            }
            Call::Environment => self.environment_changed(),
            Call::ApplyMap(on) => {
                let changed = self.settings.apply_map(on);
                for key in changed {
                    let calls = self.key_calls(&key);
                    for call in calls {
                        self.call(call);
                    }
                }
            }
            Call::HitSoundVolume(v) => self.audio.set_hit_volume(v),
            Call::HitSoundTimes => self.refresh_hit_times(),
            Call::HitSoundBuffer => self.refresh_hit_buffer(),
            Call::SongVolume(v) => self.audio.set_song_volume(v),
            Call::MapHotReload => {}
            Call::HitScoreLook => {
                if let Some(o) = &mut self.overlay {
                    o.resolve(&self.settings, self.applier.game_view);
                }
            }
            Call::SetHiddenObjects(m) => p.set_hidden_objects(u(m)),
            Call::ZenWalls => self.zen_walls_changed(),
        }
    }

    /// The time is checked before the dirty flag: a change within 0.5 s stays dirty for a later frame.
    pub(super) fn save_settings(&mut self, now: f64, force: bool) {
        let Some(path) = self.settings_path.as_ref().filter(|_| !self.opts.no_save) else {
            return;
        };
        if (force || now - self.saved_at > 0.5) && self.settings.take_dirty() {
            self.saved_at = now;
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let part = path.with_extension("json.part");
            if std::fs::write(&part, self.settings.stored_text()).is_ok() {
                let _ = std::fs::rename(&part, path);
            }
        }
    }

    /// iOS may end a backgrounded app without telling it.
    pub fn save_settings_now(&mut self) {
        let now = self.audio.now();
        self.save_settings(now, true);
    }
}
