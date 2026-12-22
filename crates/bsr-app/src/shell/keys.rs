use bsr_shell_play::hotkeys::{self, Hotkey, Key};
use winit::keyboard::KeyCode;

use super::Shell;
use crate::app::App;
use crate::platform::TRAITS;
use crate::ui::Icon;

/// The player's hotkeys' keys (bsr-shell-play's hotkeys), by key code on any layout.
fn hotkey_key(code: KeyCode) -> Option<Key> {
    Some(match code {
        KeyCode::Space => Key::Space,
        KeyCode::KeyK => Key::K,
        KeyCode::KeyF => Key::F,
        KeyCode::KeyL => Key::L,
        KeyCode::KeyJ => Key::J,
        KeyCode::ArrowRight => Key::ArrowRight,
        KeyCode::ArrowLeft => Key::ArrowLeft,
        KeyCode::Period => Key::Period,
        KeyCode::Comma => Key::Comma,
        KeyCode::Minus => Key::Minus,
        KeyCode::Equal => Key::Equal,
        KeyCode::KeyU => Key::U,
        KeyCode::KeyO => Key::O,
        KeyCode::ArrowUp => Key::ArrowUp,
        KeyCode::ArrowDown => Key::ArrowDown,
        KeyCode::KeyM => Key::M,
        KeyCode::KeyH => Key::H,
        KeyCode::KeyI => Key::I,
        _ => return None,
    })
}

impl Shell {
    pub(super) fn shortcut_modifier(&self) -> bool {
        self.modifiers.control_key() || (TRAITS.command_key_is_super && self.modifiers.super_key())
    }

    pub(super) fn key(&mut self, code: KeyCode, pressed: bool) {
        let shift = self.modifiers.shift_key();
        let ctrl = self.shortcut_modifier();
        if pressed && (code == KeyCode::Escape || (ctrl && code == KeyCode::KeyO)) {
            let has_load = self.app.as_ref().is_some_and(App::has_load);
            if let Some(ui) = &mut self.ui {
                if code == KeyCode::Escape {
                    ui.escape(has_load);
                } else {
                    ui.open_box = true;
                }
            }
            return;
        }
        if pressed && code == KeyCode::F2 {
            if let Some(ui) = &mut self.ui {
                ui.help_open = !ui.help_open;
                if ui.help_open {
                    if let Some(app) = &mut self.app {
                        app.notify("Help Guide", Some(Icon::Keyboard));
                    }
                }
            }
            return;
        }
        let hotkey = hotkey_key(code)
            .filter(|_| pressed)
            .and_then(|key| Hotkey::of(key, shift, ctrl));
        if hotkey == Some(Hotkey::Fullscreen) {
            let in_fullscreen = self
                .window
                .as_ref()
                .is_some_and(|w| w.fullscreen().is_some());
            if let Some(app) = &mut self.app {
                let notice = hotkeys::fullscreen_notice(in_fullscreen);
                app.notify_hotkey(notice.text, notice.icon);
            }
            self.toggle_fullscreen();
            return;
        }
        if hotkey == Some(Hotkey::Controls) {
            if let (Some(ui), Some(app)) = (&mut self.ui, &mut self.app) {
                ui.manual_hidden = !ui.manual_hidden;
                let notice = hotkeys::controls_notice(ui.manual_hidden);
                app.notify_hotkey(notice.text, notice.icon);
            }
            return;
        }
        let Some(app) = &mut self.app else { return };
        let name = format!("{code:?}");
        if !pressed {
            app.cameras.key_up(&name);
            return;
        }
        let key_code = match code {
            KeyCode::KeyF => 70,
            KeyCode::KeyQ => 81,
            KeyCode::KeyR => 82,
            KeyCode::KeyE => 69,
            _ => 0,
        };
        let (calls, notice) =
            app.cameras
                .key_down(&mut app.settings, &name, key_code, shift, false, true);
        app.dispatch(calls);
        if let Some((text, icon)) = notice {
            app.notify(text, icon.parse().ok());
        }
        let alt = self.modifiers.alt_key();
        match code {
            // The map view's previous / next bookmark, by key code on any layout.
            KeyCode::BracketLeft | KeyCode::BracketRight if !ctrl && !alt => {
                app.bookmark_step(if code == KeyCode::BracketRight { 1 } else { -1 })
            }
            KeyCode::KeyX if !ctrl && !alt && !shift && !self.left_mouse_down => {
                if app.in_map_view() {
                    app.toggle_precision_slot();
                }
            }
            KeyCode::KeyN if shift && !ctrl => {
                app.apply(crate::ui::Action::PlaylistStep(1));
            }
            KeyCode::KeyP if shift && !ctrl => {
                app.apply(crate::ui::Action::PlaylistStep(-1));
            }
            KeyCode::KeyC if !ctrl && !alt => app.live_chat_toggle(),
            _ => {}
        }
        if let Some(hotkey) = hotkey {
            hotkey_action(app, hotkey);
        }
    }

    pub(super) fn toggle_fullscreen(&mut self) {
        if let Some(window) = &self.window {
            let on = window.fullscreen().is_none();
            window.set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
        }
    }
}

fn hotkey_action(app: &mut App, hotkey: Hotkey) {
    if hotkey.needs_load() && !app.loaded() {
        return;
    }
    let speed = app.base_speed();
    match hotkey {
        Hotkey::TogglePlay => app.toggle_play(),
        Hotkey::Seek { forward, fine } => {
            if !fine
                && !app.playing()
                && app
                    .settings
                    .get("arrowSeekMode")
                    .and_then(|v| v.as_str())
                    == Some("snap")
            {
                if app.in_map_view() {
                    app.map_view_step(app.precision_slot, if forward { 1 } else { -1 });
                } else {
                    let t = app.current_time();
                    let beat = app.player.time_to_beat(t as f32) as f64;
                    let step = 0.25;
                    let next = if forward {
                        ((beat + 1e-4) / step + 1.0).floor() * step
                    } else {
                        ((beat - 1e-4) / step - 1.0).ceil() * step
                    };
                    app.seek_beat(next.max(0.0));
                }
                return;
            }
            let seconds = app.settings.num(if fine {
                "skipSecondsShift"
            } else {
                "skipSeconds"
            });
            let step = hotkeys::seek_step(speed, seconds);
            let time = app.current_time();
            app.seek(if forward {
                time + step
            } else {
                (time - step).max(0.0)
            });
        }
        Hotkey::Beat { forward, fine } => app.beat_step(forward, fine),
        Hotkey::Speed { up, fine } => {
            let next = bsr_shell_play::speed::stepped(speed, up, fine);
            app.set_speed(next);
            let (text, icon) = hotkeys::speed_notice(next);
            app.notify_hotkey(&text, icon);
        }
        Hotkey::SlowMo => app.toggle_slow_mo(),
        Hotkey::Loop => app.toggle_loop(),
        Hotkey::Volume { up, fine } => app.volume_step(up, fine),
        Hotkey::Mute => app.toggle_mute(),
        Hotkey::SkipIntro => app.skip_intro_key(),
        Hotkey::Fullscreen | Hotkey::Controls => {}
    }
}
