use std::sync::Arc;
use std::time::Instant;

use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

use super::device_lost::lost_reason;
use super::{apply_no_indirect_draws, limits, Shell};
use crate::app::App;
use crate::integration::media_session::MediaSession;
use crate::platform::{self, TRAITS};
use crate::{applog, gpu, ui};

impl Shell {
    pub(super) fn open_window(&mut self, el: &ActiveEventLoop) {
        let activate = self.launch.activate.unwrap_or(!self.launch.automated);
        let mut attributes = platform::window_attributes(
            Window::default_attributes()
                .with_title(format!("Beat Saber Replayer {}", applog::version()))
                .with_active(activate)
                .with_visible(!self.launch.hidden),
            PhysicalSize::new(self.launch.size.0, self.launch.size.1),
        );
        if let Some((x, y)) = self.launch.window_position {
            attributes = attributes.with_position(PhysicalPosition::new(x, y));
        }
        let window = match el.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(e) => {
                self.error = Some(format!("window: {e}"));
                quit!(self, el);
                return;
            }
        };
        platform::window_created(&window);
        if TRAITS.window_is_whole_screen {
            // The page's `document.body.clientWidth > 600` at load.
            let size = window.outer_size();
            let scale = window.scale_factor();
            self.launch.opts.wide = f64::from(size.width) / scale > 600.0;
            self.launch.opts.phone = f64::from(size.width.min(size.height)) / scale < 600.0;
        }
        self.scale = window.scale_factor();
        let wants_copy =
            self.launch.read_swapchain || self.script.iter().any(|s| s.text.starts_with("uishot"));
        let system_gpu = platform::SystemGpu::hold();
        let mut present_modes = Vec::new();
        let opened = gpu::open(
            Some(window.clone()),
            limits(&self.launch),
            self.launch.vulkan,
            self.launch.dxc.as_deref(),
        )
        .and_then(|(new_gpu, surface)| {
            let surface = surface.ok_or("no surface")?;
            let size = platform::surface_size(&window);
            present_modes = surface.get_capabilities(&new_gpu.adapter).present_modes;
            let mut config = gpu::surface_config(&new_gpu, &surface, size.width, size.height)?;
            if wants_copy
                && surface
                    .get_capabilities(&new_gpu.adapter)
                    .usages
                    .contains(wgpu::TextureUsages::COPY_SRC)
            {
                config.usage |= wgpu::TextureUsages::COPY_SRC;
            }
            surface.configure(&new_gpu.device, &config);
            apply_no_indirect_draws(&self.launch);
            let app = App::new(new_gpu, size.width, size.height, self.launch.opts.clone())?;
            Ok((app, surface, config))
        });
        let (mut app, surface, config) = match opened {
            Ok(opened) => opened,
            Err(e) => {
                self.error = Some(e);
                quit!(self, el);
                return;
            }
        };
        app.present_text = gpu::present_text(&present_modes);
        if self.launch.opts.report.is_some() {
            app.player.set_profile(true);
        }
        println!(
            "{}",
            serde_json::json!({"event": "presentModes", "offered": format!("{present_modes:?}"), "vsync": app.vsync()})
        );
        self.present_modes = present_modes;
        let lost = self.device_lost_reason.clone();
        app.player
            .gpu()
            .device
            .set_device_lost_callback(move |reason, message| {
                if let Ok(mut lost) = lost.lock() {
                    lost.get_or_insert_with(|| lost_reason(reason, &message));
                }
            });
        system_gpu.window_opened(app.player.gpu(), &self.device_lost_reason);
        let limits = app.player.gpu().device.limits();
        println!(
            "{}",
            serde_json::json!({"event": "window", "adapter": app.player.adapter_info(), "size": [config.width, config.height], "scale": self.scale, "audio": format!("{:?}", self.launch.opts.audio), "limits": {"maxTextureDimension2D": limits.max_texture_dimension_2d, "maxBindGroups": limits.max_bind_groups, "maxStorageBufferBindingSize": limits.max_storage_buffer_binding_size}, "defaultLimits": self.launch.default_limits})
        );
        // What the adapter lacks of WebGPU (the iOS simulator's Metal lacks indirect draws among others).
        let downlevel = app.player.gpu().adapter.get_downlevel_capabilities();
        println!(
            "{}",
            serde_json::json!({"event": "gpuDownlevel", "missing": format!("{:?}", wgpu::DownlevelFlags::all() - downlevel.flags), "shaderModel": format!("{:?}", downlevel.shader_model), "features": format!("{:?}", app.player.gpu().device.features())})
        );
        self.open_ui(&window, &app);
        let painter = self.ui.as_mut().and_then(ui::Ui::take_painter);
        let presenter = super::presenter::Presenter::new(
            app.player.gpu().clone(),
            surface,
            config.clone(),
            painter,
        );
        let media_enabled = !TRAITS.media_controls_take_media_keys
            || !self.launch.automated
            || self.launch.media_controls;
        let media = MediaSession::new(&window, media_enabled);
        println!(
            "{}",
            serde_json::json!({"event": "mediaControls", "available": media.available})
        );
        self.media = Some(media);
        self.app = Some(app);
        self.presenter = Some(presenter);
        self.config = Some(config);
        window.request_redraw();
        self.window = Some(window);
        self.opened = Instant::now();
    }

    fn open_ui(&mut self, window: &Window, app: &App) {
        let max_side = app.player.gpu().device.limits().max_texture_dimension_2d as usize;
        match ui::Ui::new(
            window,
            &app.player.gpu().device,
            gpu::SCENE_FORMAT,
            max_side,
        ) {
            Ok(mut new_ui) => {
                new_ui.hidden = self.launch.no_ui;
                if self.launch.ui_rects.is_some() {
                    ui::Ui::record_rects();
                }
                self.ui = Some(new_ui);
                println!(
                    "{}",
                    serde_json::json!({"event": "fonts", "fallbacks": ui::style::FALLBACKS.get()})
                );
            }
            Err(e) => eprintln!("the UI: {e} (running without it)"),
        }
    }
}
