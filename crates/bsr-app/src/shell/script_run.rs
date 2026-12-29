use std::sync::atomic::Ordering;

use winit::event::{ElementState, MouseButton, Touch, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;

use super::script::{
    DeviceAction, DialogButton, PointerStep, ScriptPointer, ScriptStep, UiAction, WindowChange,
};
use super::Shell;
use crate::platform;
use crate::ui::{self, CustomScript};

const GESTURE_STEPS_PER_SECOND: f64 = 30.0;

impl Shell {
    fn take_due_step(&mut self, wall: f64) -> Option<ScriptStep> {
        let step = self
            .script
            .get(self.script_at)
            .filter(|s| s.at <= wall)?
            .clone();
        self.script_at += 1;
        Some(step)
    }

    fn log_step(wall: f64, text: &str) {
        println!(
            "{}",
            serde_json::json!({"event": "uiScript", "at": wall, "action": text})
        );
    }

    pub(super) fn run_crashed_script(&mut self, el: &ActiveEventLoop) {
        let wall = self.opened.elapsed().as_secs_f64();
        while let Some(step) = self.take_due_step(wall) {
            match step.action {
                UiAction::UiShot(path) => self.ui_shot = Some(path),
                UiAction::Exit => quit!(self, el),
                _ => {}
            }
        }
    }

    pub(super) fn run_ui_script(&mut self, el: &ActiveEventLoop, ui_runs: bool) {
        let wall = self.opened.elapsed().as_secs_f64();
        while let Some(step) = self.take_due_step(wall) {
            let pointer = match step.action {
                UiAction::Wheel(Some([x, y, _])) => Some((x, y, true)),
                UiAction::Click(Some([x, y])) | UiAction::Release(Some([x, y])) => {
                    Some((x, y, false))
                }
                _ => None,
            };
            if let Some((x, y, system_cursor)) = pointer {
                if !self.pointer_ready(el, x, y, system_cursor, ui_runs) {
                    self.script_at -= 1;
                    return;
                }
            }
            match step.action {
                UiAction::Key(code) => {
                    Shell::log_step(wall, &step.text);
                    if let Some(code) = code {
                        self.key(code, true);
                        self.key(code, false);
                    }
                    continue;
                }
                UiAction::Device(action) => {
                    let follow_ups = self.run_device_action(el, wall, action);
                    Shell::log_step(wall, &step.text);
                    self.insert_follow_ups(follow_ups);
                    continue;
                }
                UiAction::Wheel(wheel) => {
                    Shell::log_step(wall, &step.text);
                    if let Some([x, y, lines]) = wheel {
                        self.inject_wheel(el, x, y, lines);
                    }
                    continue;
                }
                UiAction::MoveCursor(at) => {
                    Shell::log_step(wall, &step.text);
                    if let Some([x, y]) = at {
                        self.move_cursor(el, f64::from(x), f64::from(y));
                    }
                    continue;
                }
                UiAction::Click(at) | UiAction::Release(at) => {
                    Shell::log_step(wall, &step.text);
                    if let Some([x, y]) = at {
                        let pressed = matches!(step.action, UiAction::Click(_));
                        self.mouse_button(el, x, y, pressed);
                        if pressed {
                            self.insert_follow_ups(vec![(wall + 0.1, format!("release:{x},{y}"))]);
                        }
                    }
                    continue;
                }
                _ => {}
            }
            let (Some(app), Some(ui)) = (&mut self.app, &mut self.ui) else {
                return;
            };
            Shell::log_step(wall, &step.text);
            match step.action {
                UiAction::ContextMenu(at) => {
                    if let Some([x, y]) = at {
                        ui.context_menu = Some(egui::pos2(x, y));
                    }
                }
                UiAction::CopyLink {
                    with_time,
                    with_camera,
                } => {
                    app.copy_link(with_time, with_camera);
                    ui.context_menu = None;
                }
                UiAction::CopyAppLink => {
                    app.copy_app_link();
                    ui.context_menu = None;
                }
                UiAction::Link(link) => {
                    if app.open_link(&link, "uiScript") && app.has_load() {
                        ui.open_box = false;
                    }
                }
                UiAction::DropHover(on) => ui.drop_hover = on,
                UiAction::Random(what) => app.random_action(what),
                UiAction::OpenBox => ui.open_box = true,
                UiAction::CloseBox => ui.open_box = false,
                UiAction::MapsTab(maps) => ui.open_maps = maps,
                UiAction::OpenText(text) => ui.open_text = text,
                UiAction::Submit => {
                    let open = ui::Action::Open {
                        text: ui.open_text.trim().to_owned(),
                        maps: ui.open_maps,
                    };
                    ui.open_box = false;
                    app.apply(open);
                }
                UiAction::Settings { open, tab } => {
                    ui.settings_open = open;
                    ui.tab = tab;
                }
                UiAction::Popover(popover) => ui.popover = popover,
                UiAction::PickerOpen(open) => ui.picker_open = open,
                UiAction::TogglePlay => app.toggle_play(),
                UiAction::Seek(time) => app.seek(time),
                UiAction::PassThrough(on) => {
                    app.apply(ui::Action::PassThrough(on));
                }
                UiAction::Notes(choice) => app.set_notes(choice),
                UiAction::Section(section) => {
                    if let Some((tab, heading)) = section {
                        ui.show_section(tab, &heading);
                    }
                }
                UiAction::Pov(on) => {
                    app.apply(ui::Action::Pov(on));
                }
                UiAction::Set(setting) => {
                    if let Some((key, value)) = setting {
                        app.set(&key, value);
                    }
                }
                UiAction::TrailType(value) => {
                    app.apply(ui::Action::TrailType(value));
                }
                UiAction::UiShot(path) => self.ui_shot = Some(path),
                UiAction::ReeSabers(script) => {
                    if let Some(script) = script {
                        ui.ree_script(script);
                    }
                }
                UiAction::Custom(script) => match script {
                    Some(CustomScript::Action(action)) => {
                        app.apply(ui::Action::Custom(action));
                    }
                    Some(CustomScript::View(view)) => ui.custom_script(view),
                    None => eprintln!(
                        "ui-script: unknown custom step {}",
                        step.text.split_once(':').map_or("", |(_, arg)| arg)
                    ),
                },
                UiAction::LeaderboardOpen(open) => ui.leaderboard_open = open,
                UiAction::Score(id) => {
                    app.apply(ui::Action::OpenScore(id));
                }
                UiAction::BackToPreview => {
                    app.apply(ui::Action::BackToPreview);
                }
                UiAction::MapViewStep(step) => {
                    if let Some((box_index, direction)) = step {
                        app.map_view_step(box_index, direction);
                    }
                }
                UiAction::Bookmark(direction) => app.bookmark_step(direction),
                UiAction::Precision(precision) => {
                    if let Some(precision) = precision {
                        app.set_precision(precision);
                    }
                }
                UiAction::Prefetch(id) => app.prefetch(id),
                UiAction::GlassBench => ui::glass::BENCH.store(true, Ordering::Relaxed),
                UiAction::Dialog(button) => match button {
                    DialogButton::File(kind) => {
                        app.apply(ui::Action::FileDialog(kind));
                    }
                    DialogButton::MapsFolder => {
                        app.apply(ui::Action::PickMapsFolder);
                    }
                    DialogButton::HsvExport => {
                        app.apply(ui::Action::HsvExport);
                    }
                    DialogButton::Unknown(name) => eprintln!("ui-script: unknown dialog {name}"),
                },
                UiAction::SeekBeforeSlow => app.seek_before_slow(),
                UiAction::LeaderboardPick(n) => app.leaderboard_pick(n),
                UiAction::MapsLocal(on) => {
                    app.apply(ui::Action::MapsLocal(on));
                }
                UiAction::MapsWip(on) => {
                    app.apply(ui::Action::MapsWip(on));
                }
                UiAction::MapsFilter(filter) => ui.maps_filter = filter,
                UiAction::PlaylistPicker => ui.open_add_to_playlist(app.add_target_current()),
                UiAction::PlaylistStep(direction) => {
                    app.apply(ui::Action::PlaylistStep(direction));
                }
                UiAction::PlaylistInfo => ui.open_playlist_info(),
                UiAction::MyMap(n) => {
                    if app.open_my_map(n) {
                        ui.open_box = false;
                    }
                }
                UiAction::Live(live) => match live {
                    Some(live) => ui.live_script(live),
                    None => eprintln!("ui-script: unknown live step {}", step.text),
                },
                UiAction::X11Keys(spec) => {
                    if let Some(window) = &self.window {
                        let sent = platform::inject_x11_keys(window, &spec);
                        println!(
                            "{}",
                            serde_json::json!({"event": "xkey", "spec": spec, "ok": sent.is_ok(), "error": sent.err()})
                        );
                    }
                }
                UiAction::Window(change) => {
                    if let Some(window) = &self.window {
                        match change {
                            WindowChange::Minimize => window.set_minimized(true),
                            WindowChange::Restore => window.set_minimized(false),
                            WindowChange::Hide => window.set_visible(false),
                            WindowChange::Show => window.set_visible(true),
                            WindowChange::Unknown(arg) => eprintln!("ui-script: window:{arg}?"),
                        }
                    }
                }
                UiAction::Exit => quit!(self, el),
                UiAction::Unknown => eprintln!("ui-script: unknown action {}", step.text),
                UiAction::Key(_)
                | UiAction::Wheel(_)
                | UiAction::Click(_)
                | UiAction::Release(_)
                | UiAction::MoveCursor(_)
                | UiAction::Device(_) => {}
            }
        }
    }

    fn ui_passes(&self) -> Option<u64> {
        self.ui
            .as_ref()
            .filter(|ui| !ui.hidden)
            .map(|ui| ui.ctx.cumulative_pass_nr())
    }

    fn pointer_ready(
        &mut self,
        el: &ActiveEventLoop,
        x: f64,
        y: f64,
        system_cursor: bool,
        ui_runs: bool,
    ) -> bool {
        let passes = self.ui_passes().filter(|_| ui_runs);
        match self.script_pointer.step([x, y], passes) {
            PointerStep::Act => true,
            PointerStep::Wait => false,
            PointerStep::MoveFirst => {
                if system_cursor {
                    self.move_cursor(el, x, y);
                } else {
                    self.inject_cursor(el, x, y);
                }
                false
            }
        }
    }

    fn insert_follow_ups(&mut self, follow_ups: Vec<(f64, String)>) {
        for (at, text) in follow_ups {
            let index = self.script[self.script_at..]
                .iter()
                .position(|s| s.at > at)
                .map_or(self.script.len(), |i| i + self.script_at);
            self.script.insert(index, ScriptStep::parse(at, text));
        }
    }

    fn run_device_action(
        &mut self,
        el: &ActiveEventLoop,
        wall: f64,
        action: DeviceAction,
    ) -> Vec<(f64, String)> {
        let mut later = Vec::new();
        match action {
            DeviceAction::Touch { phase, finger } => {
                if let Some((id, x, y)) = finger {
                    self.inject_touch(el, phase, id, x, y);
                }
            }
            DeviceAction::Tap { x, y } => {
                self.inject_touch(el, TouchPhase::Started, 1, x, y);
                later.push((wall + 0.1, format!("touch:end,1,{x},{y}")));
            }
            DeviceAction::Drag { from, to, seconds } => {
                let steps = (seconds * GESTURE_STEPS_PER_SECOND).ceil().max(1.0) as usize;
                self.inject_touch(el, TouchPhase::Started, 2, from.0, from.1);
                for k in 1..=steps {
                    let f = k as f64 / steps as f64;
                    let (x, y) = (from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f);
                    later.push((wall + seconds * f, format!("touch:move,2,{x},{y}")));
                }
                later.push((
                    wall + seconds + 0.05,
                    format!("touch:end,2,{},{}", to.0, to.1),
                ));
            }
            DeviceAction::Pinch {
                center: (cx, cy),
                from,
                to,
                seconds,
            } => {
                let steps = (seconds * GESTURE_STEPS_PER_SECOND).ceil().max(1.0) as usize;
                self.inject_touch(el, TouchPhase::Started, 3, cx - from / 2.0, cy);
                self.inject_touch(el, TouchPhase::Started, 4, cx + from / 2.0, cy);
                for k in 1..=steps {
                    let distance = from + (to - from) * k as f64 / steps as f64;
                    let at = wall + seconds * k as f64 / steps as f64;
                    later.push((at, format!("touch:move,3,{},{cy}", cx - distance / 2.0)));
                    later.push((at, format!("touch:move,4,{},{cy}", cx + distance / 2.0)));
                }
                later.push((
                    wall + seconds + 0.05,
                    format!("touch:end,3,{},{cy}", cx - to / 2.0),
                ));
                later.push((
                    wall + seconds + 0.05,
                    format!("touch:end,4,{},{cy}", cx + to / 2.0),
                ));
            }
            DeviceAction::Type(text) => {
                if let Some(window) = &self.window {
                    platform::type_text(window, &text);
                }
            }
            DeviceAction::Orient(which) => platform::request_orientation(&which),
            DeviceAction::DismissPicker => platform::dismiss_picker(),
            DeviceAction::MemoryWarning => platform::post_memory_warning(),
            DeviceAction::OpenOwnLink(link) => platform::open_own_link(&link),
        }
        later
    }

    /// `x`, `y` in points: the pointer goes there first.
    fn move_cursor(&mut self, el: &ActiveEventLoop, x: f64, y: f64) {
        if let Some(window) = &self.window {
            let _ = window.set_cursor_position(winit::dpi::LogicalPosition::new(x, y));
        }
        self.inject_cursor(el, x, y);
    }

    fn inject_cursor(&mut self, el: &ActiveEventLoop, x: f64, y: f64) {
        self.inject_window_event(
            el,
            WindowEvent::CursorMoved {
                device_id: winit::event::DeviceId::dummy(),
                position: winit::dpi::PhysicalPosition::new(x * self.scale, y * self.scale),
            },
        );
        self.script_pointer = ScriptPointer::moved([x, y], self.ui_passes());
    }

    fn mouse_button(&mut self, el: &ActiveEventLoop, x: f64, y: f64, pressed: bool) {
        self.inject_cursor(el, x, y);
        self.inject_window_event(
            el,
            WindowEvent::MouseInput {
                device_id: winit::event::DeviceId::dummy(),
                state: if pressed {
                    ElementState::Pressed
                } else {
                    ElementState::Released
                },
                button: MouseButton::Left,
            },
        );
    }

    fn inject_wheel(&mut self, el: &ActiveEventLoop, x: f64, y: f64, lines: f64) {
        self.move_cursor(el, x, y);
        self.inject_window_event(
            el,
            WindowEvent::MouseWheel {
                device_id: winit::event::DeviceId::dummy(),
                delta: winit::event::MouseScrollDelta::LineDelta(0.0, lines as f32),
                phase: TouchPhase::Moved,
            },
        );
    }

    fn inject_window_event(&mut self, el: &ActiveEventLoop, event: WindowEvent) {
        let Some(window) = self.window.clone() else {
            return;
        };
        <Self as winit::application::ApplicationHandler>::window_event(
            self,
            el,
            window.id(),
            event,
        );
    }

    /// `x`, `y` in points.
    fn inject_touch(&mut self, el: &ActiveEventLoop, phase: TouchPhase, id: u64, x: f64, y: f64) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let touch = Touch {
            device_id: winit::event::DeviceId::dummy(),
            phase,
            location: winit::dpi::PhysicalPosition::new(x * self.scale, y * self.scale),
            force: None,
            id,
        };
        <Self as winit::application::ApplicationHandler>::window_event(
            self,
            el,
            window.id(),
            WindowEvent::Touch(touch),
        );
    }
}
