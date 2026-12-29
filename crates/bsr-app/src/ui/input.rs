use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};

use crate::ui::{focus, widgets, Ui};

/// egui-winit's is_paste_command, with V's key position for non-Latin layouts.
fn paste_command(event: &winit::event::KeyEvent, modifiers: ModifiersState) -> bool {
    let v = match &event.logical_key {
        Key::Character(c) => c.eq_ignore_ascii_case("v"),
        _ => false,
    } || event.physical_key == PhysicalKey::Code(KeyCode::KeyV);
    let command = if crate::platform::TRAITS.command_key_is_super {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    event.logical_key == Key::Named(NamedKey::Paste)
        || (modifiers == command && v)
        || (crate::platform::TRAITS.shift_insert_pastes
            && modifiers == ModifiersState::SHIFT
            && event.logical_key == Key::Named(NamedKey::Insert))
}

pub(crate) fn pointer_on_ui(ctx: &egui::Context) -> bool {
    ctx.is_pointer_over_egui() || ctx.egui_is_using_pointer()
}

fn is_function_key(code: KeyCode) -> bool {
    matches!(
        code,
        KeyCode::F1
            | KeyCode::F2
            | KeyCode::F3
            | KeyCode::F4
            | KeyCode::F5
            | KeyCode::F6
            | KeyCode::F7
            | KeyCode::F8
            | KeyCode::F9
            | KeyCode::F10
            | KeyCode::F11
            | KeyCode::F12
    )
}

impl Ui {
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
            W::ModifiersChanged(m) => self.modifiers = m.state(),
            // The system clipboard is read only for a paste: asking it on every typed "v" is slow.
            W::KeyboardInput { event, .. }
                if event.state.is_pressed() && paste_command(event, self.modifiers) =>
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

    pub fn wants_pointer(&self) -> bool {
        !self.hidden && pointer_on_ui(&self.ctx)
    }

    /// Whether a point is over one of the UI's areas: a touch starting there is the UI's. Touches can't use
    /// wants_pointer: their position arrives with the start, and egui's pointer state is the last frame's.
    pub fn over_ui(&self, x: f32, y: f32) -> bool {
        !self.hidden
            && self
                .ctx
                .layer_id_at(egui::pos2(x, y))
                .is_some_and(|l| l.order != egui::Order::Background)
    }

    pub fn wants_keyboard(&self) -> bool {
        !self.hidden
            && (self.ctx.text_edit_focused()
                || self.precision_edit.is_some()
                || self.beat_edit.is_some())
    }

    pub fn wants_key(&self, code: KeyCode, ctrl: bool) -> bool {
        if self.wants_keyboard() {
            return true;
        }
        // the hotkeys stay off while "Add to playlist" is open; Escape closes it
        if !self.hidden && self.playlist_picker.is_some() {
            return code != KeyCode::Escape;
        }
        !self.hidden
            && self.settings_open
            && focus::owns_keys()
            && !ctrl
            && !is_function_key(code)
            && code != KeyCode::Escape
    }

    pub fn record_rects() {
        widgets::PROBING.store(true, Relaxed);
        focus::PROBE_KEYS.store(true, Relaxed);
    }

    pub fn escape(&mut self, has_load: bool) -> bool {
        if self.help_open {
            self.help_open = false;
            return true;
        }
        if self.context_menu.take().is_some() {
            return true;
        }
        if self.playlist_picker.take().is_some() {
            return true;
        }
        if self.card_pinned.take().is_some() {
            return true;
        }
        if self.select_open.take().is_some() {
            return true;
        }
        if self.clip_escape() {
            return true;
        }
        if self.leaderboard_open {
            self.leaderboard_open = false;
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
}
