use winit::keyboard::KeyCode;

use super::Shell;
use crate::app::App;
use crate::platform::TRAITS;
use crate::ui::{self, Icon};

impl Shell {
    pub(super) fn shortcut_modifier(&self) -> bool {
        self.modifiers.control_key() || (TRAITS.command_key_is_super && self.modifiers.super_key())
    }

    pub(super) fn key(&mut self, code: KeyCode, pressed: bool) {
        let shift = self.modifiers.shift_key();
        let ctrl = self.shortcut_modifier();
        if pressed && code == KeyCode::KeyF && !shift && !ctrl {
            self.toggle_fullscreen();
            return;
        }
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
        if pressed && code == KeyCode::KeyH && !ctrl {
            if let (Some(ui), Some(app)) = (&mut self.ui, &mut self.app) {
                ui.manual_hidden = !ui.manual_hidden;
                app.notify(
                    if ui.manual_hidden {
                        "Controls: Hidden"
                    } else {
                        "Controls: Visible"
                    },
                    Some(if ui.manual_hidden {
                        Icon::EyeSlash
                    } else {
                        Icon::Eye
                    }),
                );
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
        let speed = app.base_speed();
        let alt = self.modifiers.alt_key();
        match code {
            // The map view's previous / next bookmark, by key code on any layout.
            KeyCode::BracketLeft | KeyCode::BracketRight if !ctrl && !alt => {
                app.bookmark_step(if code == KeyCode::BracketRight { 1 } else { -1 })
            }
            KeyCode::Space | KeyCode::KeyK => app.toggle_play(),
            KeyCode::KeyN if shift && !ctrl => {
                app.apply(ui::Action::PlaylistStep(1));
            }
            KeyCode::KeyP if shift && !ctrl => {
                app.apply(ui::Action::PlaylistStep(-1));
            }
            KeyCode::Comma | KeyCode::Period => app.beat_step(code == KeyCode::Period, shift),
            KeyCode::ArrowUp | KeyCode::ArrowDown => {
                app.volume_step(code == KeyCode::ArrowUp, shift)
            }
            KeyCode::KeyM if !ctrl => app.toggle_mute(),
            KeyCode::KeyC if !ctrl && !alt => app.live_chat_toggle(),
            KeyCode::KeyO if !ctrl => app.toggle_loop(),
            KeyCode::KeyU if !ctrl => app.toggle_slow_mo(),
            KeyCode::KeyI if !ctrl => app.skip_intro_key(),
            KeyCode::ArrowLeft | KeyCode::ArrowRight | KeyCode::KeyJ | KeyCode::KeyL => {
                let seconds = app.settings.num(if shift {
                    "skipSecondsShift"
                } else {
                    "skipSeconds"
                });
                let step = (speed * if seconds > 0.0 { seconds } else { 0.0 }).max(0.01);
                let time = app.current_time();
                app.seek(if code == KeyCode::ArrowLeft || code == KeyCode::KeyJ {
                    time - step
                } else {
                    time + step
                });
            }
            KeyCode::Minus | KeyCode::Equal if !ctrl => {
                let change = if shift { 0.01 } else { 0.1 };
                let next = if code == KeyCode::Equal {
                    (speed + change).min(2.0)
                } else {
                    (speed - change).max(0.0)
                };
                app.set_speed(next);
                app.notify(
                    &format!(
                        "Speed: {}%",
                        bsr_shell_core::number::js_to_fixed(next * 100.0, 0)
                    ),
                    Some(Icon::GaugeSimple),
                );
            }
            _ => {}
        }
    }

    pub(super) fn toggle_fullscreen(&mut self) {
        if let Some(window) = &self.window {
            let on = window.fullscreen().is_none();
            window.set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
        }
    }
}
