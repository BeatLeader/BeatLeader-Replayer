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

/// One frame of tessellated egui output handed from `Ui::run` to `UiPainter::paint`.
pub struct UiFrame {
    pub primitives: Vec<egui::ClippedPrimitive>,
    pub textures_delta: egui::TexturesDelta,
    pub pixels_per_point: f32,
}

const LAYER_SHADER: &str = r#"
@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
    let y = 1.0 - f32(i & 2u) * 2.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}
@group(0) @binding(0) var layer: texture_2d<f32>;
@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(layer, vec2<i32>(pos.xy), 0);
}
"#;

struct UiLayerBlit {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

impl UiLayerBlit {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> UiLayerBlit {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui layer composite"),
            source: wgpu::ShaderSource::Wgsl(LAYER_SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui layer"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui layer"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ui layer composite"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        UiLayerBlit { pipeline, layout }
    }
}

struct UiLayer {
    view: wgpu::TextureView,
    group: wgpu::BindGroup,
    size: [u32; 2],
    empty: bool,
}

impl UiLayer {
    fn new(
        device: &wgpu::Device,
        blit: &UiLayerBlit,
        format: wgpu::TextureFormat,
        size: [u32; 2],
    ) -> UiLayer {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui layer"),
            size: wgpu::Extent3d {
                width: size[0].max(1),
                height: size[1].max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui layer"),
            layout: &blit.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        UiLayer {
            view,
            group,
            size,
            empty: true,
        }
    }
}

/// GPU-side egui + glass renderer, owned by the Present thread (or inline on Apple / device-lost).
pub struct UiPainter {
    renderer: egui_wgpu::Renderer,
    glass_format: wgpu::TextureFormat,
    layer_blit: Option<UiLayerBlit>,
    layer: Option<UiLayer>,
}

impl UiPainter {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> UiPainter {
        // The page composites its DOM without dithering.
        let options = egui_wgpu::RendererOptions {
            dithering: false,
            ..Default::default()
        };
        UiPainter {
            renderer: egui_wgpu::Renderer::new(device, format, options),
            glass_format: format,
            layer_blit: None,
            layer: None,
        }
    }

    /// Applies texture uploads/frees without painting (used when the swapchain gave no drawable this frame so
    /// initial full atlas uploads are never dropped before a later partial update).
    pub fn apply_textures(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mut delta: egui::TexturesDelta,
    ) {
        for (id, deltas) in &delta.set {
            for d in deltas {
                self.renderer.update_texture(device, queue, *id, d);
            }
        }
        for id in &delta.free {
            self.renderer.free_texture(id);
        }
        delta.clear();
    }

    /// The UI over `target`, the swapchain's Bgra8Unorm texture: egui's gamma-space colours blend on the encoded bytes,
    /// as a browser composites the DOM over its canvas. `scene`: the engine's frame (non-sRGB view), the glass's backdrop.
    pub fn paint(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::Texture,
        size: [u32; 2],
        scene: Option<&wgpu::TextureView>,
        frame: UiFrame,
    ) {
        self.layer = None;
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        self.render_into(
            device,
            queue,
            encoder,
            &view,
            wgpu::LoadOp::Load,
            size,
            scene,
            frame,
        );
    }

    /// Renders `frame` (including glass blur) into the cached `UiLayer` texture and composites it onto `target`.
    pub fn paint_cached(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::Texture,
        size: [u32; 2],
        scene: Option<&wgpu::TextureView>,
        frame: UiFrame,
    ) {
        if frame.primitives.is_empty() {
            self.apply_textures(device, queue, frame.textures_delta);
            self.prepare_glass(device, false, None, size, frame.pixels_per_point);
            if let Some(layer) = &mut self.layer {
                layer.empty = true;
            }
            return;
        }
        let format = self.glass_format;
        let blit = self
            .layer_blit
            .get_or_insert_with(|| UiLayerBlit::new(device, format));
        let recreate = self.layer.as_ref().is_none_or(|l| l.size != size);
        if recreate {
            self.layer = Some(UiLayer::new(device, blit, format, size));
        }
        let layer_view = self.layer.as_ref().unwrap().view.clone();
        self.render_into(
            device,
            queue,
            encoder,
            &layer_view,
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            size,
            scene,
            frame,
        );
        if let Some(layer) = &mut self.layer {
            layer.empty = false;
        }
        self.composite_cached(encoder, target, size);
    }

    /// Composites the last cached `UiLayer` onto `target` without running egui or glass blur.
    pub fn composite_cached(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::Texture,
        size: [u32; 2],
    ) {
        let (Some(blit), Some(layer)) = (&self.layer_blit, &self.layer) else {
            return;
        };
        if layer.empty || layer.size != size {
            return;
        }
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ui layer composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&blit.pipeline);
        pass.set_bind_group(0, &layer.group, &[]);
        pass.draw(0..3, 0..1);
    }

    #[allow(clippy::too_many_arguments)]
    fn render_into(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        load: wgpu::LoadOp<wgpu::Color>,
        size: [u32; 2],
        scene: Option<&wgpu::TextureView>,
        frame: UiFrame,
    ) {
        let UiFrame {
            primitives,
            textures_delta: mut delta,
            pixels_per_point: ppp,
        } = frame;
        for (id, deltas) in &delta.set {
            for d in deltas {
                self.renderer.update_texture(device, queue, *id, d);
            }
        }
        if primitives.is_empty() {
            self.prepare_glass(device, false, None, size, ppp);
            for id in &delta.free {
                self.renderer.free_texture(id);
            }
            delta.clear();
            return;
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
                    view: target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load,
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
        scene: Option<&wgpu::TextureView>,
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
                if let Some(g) = self
                    .renderer
                    .callback_resources
                    .get_mut::<glass::GlassRes>()
                {
                    g.begin(scene.clone(), size, ppp);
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
}

impl Ui {
    pub fn take_painter(&mut self) -> Option<UiPainter> {
        self.painter.take()
    }

    pub fn take_output(&mut self) -> Option<UiFrame> {
        self.output.take()
    }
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
        glass::SETTING_DISABLED.store(!settings.truthy("uiGlass"), Relaxed);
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
        if let Some(pending) = self.output.take() {
            let mut merged = pending.textures_delta;
            merged.append(delta);
            delta = merged;
        }
        self.output = Some(UiFrame {
            primitives,
            textures_delta: delta,
            pixels_per_point: out.pixels_per_point,
        });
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

    /// Inline paint (used by the device-lost crash box).
    pub fn paint(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::Texture,
        size: [u32; 2],
        scene: Option<&wgpu::TextureView>,
    ) {
        let (Some(painter), Some(frame)) = (&mut self.painter, self.output.take()) else {
            return;
        };
        painter.paint(device, queue, encoder, target, size, scene, frame);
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
