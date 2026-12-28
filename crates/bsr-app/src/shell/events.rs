use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::PhysicalKey;
use winit::window::WindowId;

use super::{report, Shell};
use crate::app::App;
use crate::platform::{self, TRAITS};
use crate::ui;

/// A winit line is the page's 100 px.
const PIXELS_PER_LINE: f64 = 100.0;
/// The page's wheel seek: deltaY / 356 s times the speed, Shift / 4000.
const WHEEL_SEEK_DIVISOR: f64 = 356.0;
const FINE_WHEEL_SEEK_DIVISOR: f64 = 4000.0;

impl ApplicationHandler for Shell {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            self.set_inactive(false);
            return;
        }
        self.open_window(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if !matches!(event, WindowEvent::RedrawRequested) {
            self.view_dirty = true;
            self.ui_dirty = true;
        }
        if self.crash_box_gpu.is_some() && self.launch.ui_rects.is_some() {
            if let WindowEvent::MouseInput { state, button, .. } = &event {
                println!(
                    "{}",
                    serde_json::json!({"event": "lostWindowInput", "state": format!("{state:?}"), "button": format!("{button:?}")})
                );
            }
        }
        if matches!(
            event,
            WindowEvent::Resized(_)
                | WindowEvent::Moved(_)
                | WindowEvent::ScaleFactorChanged { .. }
                | WindowEvent::Focused(true)
        ) {
            self.panel_scale = None;
        }
        let taken = match (&mut self.ui, &self.window) {
            (Some(ui), Some(window)) => ui.on_event(window, &event),
            _ => false,
        };
        let ui_pointer = self.ui.as_ref().is_some_and(|u| u.wants_pointer());
        let ui_keys = self.ui.as_ref().is_some_and(|u| u.wants_keyboard());
        match event {
            WindowEvent::CloseRequested => quit!(self, el),
            WindowEvent::Resized(size) => {
                if let Some(config) = &mut self.config {
                    config.width = size.width.max(1);
                    config.height = size.height.max(1);
                    if let Some(presenter) = &mut self.presenter {
                        presenter.configure(config.clone());
                    } else if let (Some(gpu), Some(surface)) = (&self.crash_box_gpu, &self.surface)
                    {
                        surface.configure(&gpu.device, config);
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => self.scale = scale_factor,
            WindowEvent::Occluded(occluded) => self.set_occluded(occluded),
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::Focused(false) => {
                self.left_mouse_down = false;
                if let Some(app) = &mut self.app {
                    app.cameras.blur();
                    if app.settings.truthy("pauseOnUnfocus")
                        && (app.audio.clock.playing || app.scrub_held())
                    {
                        app.toggle_play();
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => self.keyboard_input(&event, is_synthetic, ui_keys),
            WindowEvent::CursorMoved { position, .. } => {
                // CSS px, as the page's clientX / clientY.
                self.cursor = (position.x / self.scale, position.y / self.scale);
                let view = self.css_view();
                if let Some(app) = &mut self.app {
                    app.cameras.mouse_move(self.cursor.0, self.cursor.1);
                    app.hover_restart(self.cursor.0, self.cursor.1, view.0, view.1);
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let clip = self.ui.as_ref().is_some_and(|u| u.clip_open());
                self.left_button(state, ui_pointer || taken || clip);
            }
            WindowEvent::MouseWheel { delta, .. } if !ui_pointer => self.mouse_wheel(delta),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } if !ui_pointer => {
                if let (Some(ui), true) =
                    (&mut self.ui, self.app.as_ref().is_some_and(App::has_load))
                {
                    ui.context_menu = Some(egui::pos2(self.cursor.0 as f32, self.cursor.1 as f32));
                }
            }
            WindowEvent::HoveredFile(_) => {
                if let Some(ui) = &mut self.ui {
                    ui.drop_hover = true;
                }
            }
            WindowEvent::HoveredFileCancelled => {
                if let Some(ui) = &mut self.ui {
                    ui.drop_hover = false;
                }
            }
            // One event per file: the next frame opens them together.
            WindowEvent::DroppedFile(path) => {
                if let Some(ui) = &mut self.ui {
                    ui.drop_hover = false;
                }
                self.dropped.push(path);
            }
            WindowEvent::RedrawRequested => {
                self.redraw_events += 1;
                self.redraw(el);
            }
            WindowEvent::Touch(touch) if TRAITS.touch_screen => self.touch(&touch),
            _ => {}
        }
    }

    fn suspended(&mut self, _el: &ActiveEventLoop) {
        self.set_inactive(true);
    }

    fn memory_warning(&mut self, _el: &ActiveEventLoop) {
        let before = platform::memory_footprint_mb();
        let textures = self.ui.as_mut().map_or(0, ui::Ui::memory_warning);
        println!(
            "{}",
            serde_json::json!({"event": "memoryWarning", "footprintMB": before, "uiTextures": textures, "availableMB": platform::available_memory_mb()})
        );
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if TRAITS.event_loop_never_returns && self.quit {
            if let Some(app) = &mut self.app {
                report::finish(app, &self.launch, Some(&self.shell_profile));
            }
            if let Some(e) = &self.error {
                eprintln!("bsr-app: {e}");
            }
            crate::applog::flush();
            std::process::exit(if self.error.is_some() { 1 } else { 0 });
        }
        if self.inactive {
            el.set_control_flow(ControlFlow::Wait);
            self.loop_event();
            return;
        }
        self.audio_pause();
        let minimized = self.update_minimized();
        let opened = platform::take_opened_files();
        if !opened.is_empty() {
            self.dropped.extend(opened);
        }
        self.take_requests();
        // A hidden Mac window without vsync otherwise spins at ~750 frames a second.
        if minimized || self.parked(true) {
            self.hidden_tick(el);
            let mut until = self.hidden_next;
            if !minimized && !self.occluded {
                if Instant::now() >= self.retry_at {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else {
                    until = until.min(self.retry_at);
                }
            }
            el.set_control_flow(ControlFlow::WaitUntil(until));
        } else if let Some(due) = self.frame_due {
            if Instant::now() >= due {
                self.frame_due = None;
                el.set_control_flow(ControlFlow::Poll);
                if TRAITS.draws_from_about_to_wait {
                    if self.window.is_some() && !self.quit {
                        self.pumped += 1;
                        self.redraw(el);
                    }
                } else if let Some(window) = &self.window {
                    window.request_redraw();
                }
            } else {
                el.set_control_flow(ControlFlow::WaitUntil(due));
            }
        } else {
            el.set_control_flow(ControlFlow::Poll);
            // winit 0.30's request_redraw on iOS is setNeedsDisplay, whose drawRect: comes inside Core Animation's
            // commit where a further request is dropped (one frame, then none): draw here once per run loop pass.
            if TRAITS.draws_from_about_to_wait && self.window.is_some() && !self.quit {
                self.pumped += 1;
                self.redraw(el);
            }
        }
        self.loop_event();
    }
}

impl Shell {
    fn set_occluded(&mut self, occluded: bool) {
        if occluded == self.occluded {
            return;
        }
        self.occluded = occluded;
        println!(
            "{}",
            serde_json::json!({"event": "occluded", "on": occluded, "parked": occluded && !self.no_park})
        );
        if !occluded {
            self.no_image = 0;
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }

    fn keyboard_input(&mut self, event: &KeyEvent, is_synthetic: bool, ui_keys: bool) {
        let PhysicalKey::Code(code) = event.physical_key else {
            return;
        };
        let pressed = event.state == ElementState::Pressed;
        // winit's synthetic press is a key held while the window regained focus: pressed in another window (the Esc
        // that closed a file dialog).
        if is_synthetic && pressed {
            return;
        }
        // Releases always reach the camera (a held W ends even if a field took the focus).
        let ctrl = self.shortcut_modifier();
        let ui_keys = ui_keys || self.ui.as_ref().is_some_and(|u| u.wants_key(code, ctrl));
        if !ui_keys || !pressed {
            self.key(code, pressed);
        }
    }

    fn left_button(&mut self, state: ElementState, over_ui: bool) {
        self.left_mouse_down = state == ElementState::Pressed;
        let view = self.css_view();
        let Some(app) = &mut self.app else { return };
        if state != ElementState::Pressed {
            app.cameras.mouse_up();
        } else if !over_ui {
            if app.restart_button_at(self.cursor.0, self.cursor.1, view.0, view.1) {
                app.restart();
            } else {
                app.cameras.mouse_down(0, self.cursor.0, self.cursor.1);
            }
        }
    }

    fn mouse_wheel(&mut self, delta: MouseScrollDelta) {
        let shift = self.modifiers.shift_key();
        let ctrl = self.shortcut_modifier();
        let (delta_x, delta_y) = match delta {
            MouseScrollDelta::LineDelta(x, y) => (
                -f64::from(x) * PIXELS_PER_LINE,
                -f64::from(y) * PIXELS_PER_LINE,
            ),
            MouseScrollDelta::PixelDelta(p) => (-p.x / self.scale, -p.y / self.scale),
        };
        let wheel = bsr_shell_play::mapview::Wheel {
            delta_y,
            delta_x,
            shift,
            mode: 0,
        };
        let Some(app) = &mut self.app else { return };
        if app.map_view_wheel(wheel, ctrl) {
            return;
        }
        if app.settings.truthy("wheelSeek") && !ctrl {
            let speed = app.base_speed().max(0.01);
            let divisor = if shift {
                FINE_WHEEL_SEEK_DIVISOR
            } else {
                WHEEL_SEEK_DIVISOR
            };
            let t = app.current_time();
            app.seek(t - delta_y / divisor * speed);
        }
    }

    /// X11 sends no Occluded for an unmapped window.
    fn update_minimized(&mut self) -> bool {
        let window = self.window.as_ref();
        let minimized = window.and_then(|w| w.is_minimized()).unwrap_or(false)
            || (TRAITS.unmapped_window_is_minimized
                && !self.no_park
                && window.and_then(|w| w.is_visible()) == Some(false));
        if minimized != self.minimized {
            self.minimized = minimized;
            println!(
                "{}",
                serde_json::json!({"event": "minimized", "on": minimized})
            );
            if !minimized {
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
        }
        minimized
    }
}
