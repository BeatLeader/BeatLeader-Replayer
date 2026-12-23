use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

use bsr_shell_core::json::Json;
use bsr_shell_core::settings::Settings;
use egui::{Id, Rect};

use crate::ui::widgets::{self, Motion};
use crate::ui::{focus, glass, Action, Ui, View};

const ACTIVITY_SECONDS: f32 = 3.0;
const REDUCED_MOTION_RECHECK_SECONDS: f32 = 2.0;
const CONTROLS_FADE_SECONDS: f32 = 0.32;

impl Ui {
    pub fn run(
        &mut self,
        window: &winit::window::Window,
        view: &View,
        settings: &Settings,
    ) -> Vec<Action> {
        let mut raw = self.state.take_egui_input(window);
        // iPadOS 26's window controls take a windowed app's top-left corner; egui-winit reads the safe area only at a
        // resize.
        if let Some([top, left, bottom, right]) = crate::platform::corner_safe_insets() {
            raw.safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
                top,
                left,
                right,
                bottom,
            }));
        }
        let ctx = self.ctx.clone();
        let mut actions = Vec::new();
        self.route_panel_keys(&ctx, &mut raw);
        self.publish_motion(settings);
        let probing = widgets::PROBING.load(Relaxed);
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
        self.sync_zoom(&ctx, view, &mut actions);
        // egui-winit's own clipboard is in-process without its clipboard feature.
        for command in &out.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                crate::platform::set_clipboard_text(text);
            }
        }
        let platform = std::mem::take(&mut out.platform_output);
        self.state.handle_platform_output(window, platform);
        let primitives = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        // A skipped paint hands its texture updates on: egui uploads the font atlas whole only once, and egui-wgpu
        // panics on a partial update of a texture never set.
        let mut delta = out.textures_delta;
        if let Some((_, mut pending, _)) = self.output.take() {
            pending.append(delta);
            delta = pending;
        }
        self.output = Some((primitives, delta, out.pixels_per_point));
        actions
    }

    /// The settings panel moves its own keyboard focus (focus.rs): egui's Tab navigation would also enter the next text
    /// field, which then takes the arrows and Delete.
    fn route_panel_keys(&self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let panel_keys = self.settings_open && self.crash.is_none() && !self.hidden;
        let text_focused = ctx.text_edit_focused();
        focus::take_keys(&raw.events, panel_keys, text_focused);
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
    }

    fn publish_motion(&mut self, settings: &Settings) {
        if self
            .motion_checked
            .is_none_or(|(at, _)| at.elapsed().as_secs_f32() > REDUCED_MOTION_RECHECK_SECONDS)
        {
            self.motion_checked = Some((Instant::now(), crate::platform::reduced_motion()));
        }
        let system_reduces = self.motion_checked.is_some_and(|(_, reduced)| reduced);
        let motion = match settings.get("uiAnimations").and_then(Json::as_str) {
            Some("always") => Motion::Full,
            Some("never") => Motion::Off,
            _ if system_reduces => Motion::Reduced,
            _ => Motion::Full,
        };
        widgets::set_motion(motion);
    }

    fn sync_zoom(&mut self, ctx: &egui::Context, view: &View, actions: &mut Vec<Action>) {
        match self.zoom_known {
            None => {
                let zoom = if view.ui_zoom > 0.0 {
                    view.ui_zoom.clamp(0.5, 3.0)
                } else {
                    1.0
                };
                ctx.set_zoom_factor(zoom);
                self.zoom_known = Some(zoom);
            }
            Some(zoom) if (ctx.zoom_factor() - zoom).abs() > 1e-4 => {
                self.zoom_known = Some(ctx.zoom_factor());
                actions.push(Action::UiZoom(ctx.zoom_factor()));
            }
            _ => {}
        }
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
        let Some((primitives, mut delta, ppp)) = self.output.take() else {
            return;
        };
        for (id, deltas) in &delta.set {
            for d in deltas {
                self.renderer.update_texture(device, queue, *id, d);
            }
        }
        let glassy = primitives
            .iter()
            .any(|p| matches!(p.primitive, egui::epaint::Primitive::Callback(_)));
        self.prepare_glass(device, glassy, scene, size, ppp);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: ppp,
        };
        let extra = self
            .renderer
            .update_buffers(device, queue, encoder, &primitives, &screen);
        if glassy && glass::BENCH.swap(false, Relaxed) {
            self.glass_bench(device, queue, size, ppp);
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
            self.renderer.render(&mut pass, &primitives, &screen);
        }
        for id in &delta.free {
            self.renderer.free_texture(id);
        }
        // epaint's drop check asserts an empty delta in debug builds.
        delta.clear();
    }

    fn prepare_glass(
        &mut self,
        device: &wgpu::Device,
        glassy: bool,
        scene: Option<&wgpu::Texture>,
        size: [u32; 2],
        ppp: f32,
    ) {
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
    }

    fn glass_bench(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: [u32; 2],
        ppp: f32,
    ) {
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

    pub(super) fn any_panel(&self) -> bool {
        self.popover.is_some()
            || self.settings_open
            || self.picker_open
            || self.select_open.is_some()
            || self.leaderboard_open
            || self.precision_edit.is_some()
            || self.beat_edit.is_some()
            || self.context_menu.is_some()
            || self.card_open.is_some()
    }

    fn build(&mut self, ui: &mut egui::Ui, view: &View, s: &Settings, actions: &mut Vec<Action>) {
        self.timeline_preview = None;
        self.timeline_press_before = self.timeline_press.take();
        let ctx = ui.ctx().clone();
        let screen = ctx.content_rect();
        self.close_popups_pressed_outside(&ctx);
        glass::BACKDROP.with(|c| c.set(None));
        self.env_prune(&view.env_bg);
        if let Some(message) = self.crash.clone() {
            self.crash_box(ui, screen, &message, s, actions);
            return;
        }
        self.follow_load(view);
        let root = ui.painter().clone();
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
        self.update_pictures(&ctx, view);
        let fade = self.controls_fade(&ctx, view);
        self.follow_map_view(view);
        self.clip_ui(ui, view, actions);
        if view.has_load && !self.open_box {
            self.over_scene(ui, screen, fade, view, s, actions);
        }
        if let (Some(live), false) = (&view.live, self.open_box) {
            self.live_overlays(ui, screen, fade, live, actions);
        }
        if self.open_box {
            self.open_box_ui(ui, screen, view, actions);
            if self.settings_open {
                self.settings_panel(ui, screen, view, s, actions);
            }
        }
        if let Some(playlist) = &view.playlist {
            if !self.settings_open {
                let hidden = if view.has_load && !self.open_box {
                    1.0 - fade
                } else {
                    0.0
                };
                self.playlist_panel(
                    ui,
                    screen,
                    playlist,
                    s.truthy("playlistCollapsed"),
                    hidden,
                    actions,
                );
            }
        }
        if self.help_open {
            self.help(ui, screen);
        }
        self.playlist_picker_follow(actions);
        if self.playlist_picker.is_some() {
            self.playlist_picker(ui, screen, view, actions);
        }
        if self.drop_hover {
            self.drop_overlay(ui, screen);
        }
    }

    fn follow_load(&mut self, view: &View) {
        self.crash_vivify = view.vivify_map;
        if let Some(serial) = self.file_open_serial {
            if view.has_load && view.serial != serial {
                self.open_box = false;
                self.file_open_serial = None;
            }
        }
        // a live view before its first load shows its card, not the start page
        if self.live_seen != view.live.is_some() {
            self.live_seen = view.live.is_some();
            if self.live_seen {
                self.open_box = false;
            }
        }
        if !view.has_load && view.live.is_none() {
            self.open_box = true;
        }
        if view.loaded {
            self.bar_seen = true;
        }
        self.add_base = view.add_target.clone();
        if self.seen_serial != view.serial && view.has_load {
            self.seen_serial = view.serial;
            self.open_box = false;
        }
        if self.picker_serial != view.serial && view.pick.is_some() {
            self.picker_serial = view.serial;
            self.picker_open =
                view.pick.as_ref().is_some_and(|p| !p.requested) && !self.open_box && !view.stream;
        }
    }

    fn controls_fade(&mut self, ctx: &egui::Context, view: &View) -> f32 {
        let pointer_over = ctx.is_pointer_over_egui();
        let active = self.last_activity.elapsed().as_secs_f32() < ACTIVITY_SECONDS
            || pointer_over
            || self.any_panel()
            || self.clip.is_some();
        let show = view.has_load
            && !self.open_box
            && !self.manual_hidden
            && (active || !view.playing)
            && !view.stream;
        let fade = widgets::ease(widgets::anim(
            ctx,
            Id::unique("controls"),
            show,
            CONTROLS_FADE_SECONDS,
        ));
        if (!show && view.has_load && !self.open_box || view.stream)
            && ctx.input(|i| i.pointer.hover_pos()).is_some()
        {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
        if view.stream {
            self.context_menu = None;
        }
        fade
    }

    fn follow_map_view(&mut self, view: &View) {
        if view.map_key != self.leaderboard_key {
            self.leaderboard_key = view.map_key.clone();
            self.leaderboard_page = 1;
            self.leaderboard_open = false;
        }
        if view.map_view.is_none() {
            self.leaderboard_open = false;
            self.precision_edit = None;
        }
    }

    fn over_scene(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        fade: f32,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        if !view.stream {
            self.status(ui, screen, view);
        }
        if let Some(line) = &view.diag {
            self.diag_line(ui, screen, line);
        }
        if fade > 0.0 {
            self.controls(ui, screen, fade, view, s, actions);
        } else {
            self.card_pinned = None;
            self.card_open = None;
        }
        if let Some(notice) = view.notice.as_ref().filter(|_| !view.stream) {
            self.notice(ui, screen, notice);
        }
        if let Some(skip) = view.skip.filter(|_| !view.stream) {
            self.skip_button(ui, screen, skip, actions);
        }
        if let Some(random) = view.random.as_ref().filter(|_| !view.stream) {
            self.random_panel(ui, screen, random, actions);
        }
        if let Some(at) = self.context_menu {
            self.context_menu_panel(ui, screen, at, actions);
        }
        if self.settings_open {
            self.settings_panel(ui, screen, view, s, actions);
        }
        if let Some(error) = &view.error {
            self.error_box(ui, screen, error);
        }
    }

    fn controls(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        fade: f32,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        self.home(ui, screen, fade, actions);
        self.side_view_buttons(ui, screen, fade, view, s, actions);
        self.leaderboard_anchor = Rect::NOTHING;
        if self.bar_seen {
            let anchors = self.bar(ui, screen, fade, view, s, actions);
            self.places
                .panels
                .extend(anchors.iter().filter(|r| **r != Rect::NOTHING));
            if let Some(popover) = self.popover {
                self.popover_ui(ui, popover, anchors, view, s, actions);
            }
        } else {
            self.popover = None;
        }
        if self.picker_open && view.preview {
            self.picker(ui, screen, view, actions);
        }
        if let (true, Some(map_view)) = (self.leaderboard_open, &view.map_view) {
            self.leaderboard(ui, screen, map_view, actions);
        }
        self.cards_ui(ui, screen, view, actions);
    }
}
