use std::path::Path;
use std::time::{Duration, Instant};

use bsr_engine::gpu::Gpu;
use winit::event_loop::ActiveEventLoop;

use super::crash::{crash_reload, panic_message, relaunch};
use super::{Shell, NO_IMAGE_PARK, PARK_RETRY};
use crate::platform::{self, TRAITS};
use crate::{gpu, ui};

/// main.js: fpsLimit's ceiling, and how early a frame on its grid may be drawn.
const MAX_FPS_LIMIT: f64 = 240.0;
const FPS_LIMIT_SLACK: Duration = Duration::from_micros(500);

pub(super) fn save_opaque(gpu: &Gpu, texture: &wgpu::Texture, path: &Path) {
    let rgba = gpu::read_bgra_texture(gpu, texture);
    let opaque: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2], 255])
        .collect();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = image::save_buffer(
        path,
        &opaque,
        texture.width(),
        texture.height(),
        image::ColorType::Rgba8,
    ) {
        eprintln!("{}: {e}", path.display());
    }
}

impl Shell {
    pub(super) fn redraw(&mut self, el: &ActiveEventLoop) {
        if self.crash_box_gpu.is_none() {
            self.lose_device_when_due();
            let reason = self
                .device_lost_reason
                .lock()
                .ok()
                .and_then(|mut l| l.take());
            if let Some(reason) = reason {
                self.device_lost(reason);
            }
        }
        if self.crash_box_gpu.is_some() {
            self.frame_due = None;
            self.redraw_lost(el);
            return;
        }
        self.apply_present_mode();
        if self.minimized || self.parked(false) {
            return;
        }
        let now = Instant::now();
        if !self.fps_limit_due(now) {
            return;
        }
        self.frame_started = now;
        self.loop_counts[0] += 1;
        if !self.crashed {
            self.run_ui_script(el);
        }
        let fullscreen = self
            .window
            .as_ref()
            .is_some_and(|w| w.fullscreen().is_some());
        self.open_dropped();
        let (Some(app), Some(_), Some(config), Some(window)) =
            (&mut self.app, &self.surface, &self.config, &self.window)
        else {
            return;
        };
        let mut fullscreen_toggle = false;
        let mut reload = false;
        let mut no_vivify = false;
        if !self.crashed {
            let ui = &mut self.ui;
            let frame = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let ratio = app.settings.num("pixelRatio");
                let ratio = if ratio.is_finite() && ratio > 0.0 {
                    ratio.clamp(0.1, 3.0)
                } else {
                    1.0
                };
                let max = app.player.gpu().device.limits().max_texture_dimension_2d;
                let scaled = |v: u32| ((v as f64 * ratio).round() as u32).clamp(1, max);
                app.frame(scaled(config.width), scaled(config.height));
                if let Some(ui) = ui {
                    let view = app.view(fullscreen);
                    let actions = ui.run(window, &view, &app.settings);
                    app.hold_for_scrub(ui.timeline_press.is_some());
                    for action in actions {
                        if !app.apply(action) {
                            fullscreen_toggle = true;
                        }
                    }
                    let size = ui.ctx.content_rect().size();
                    app.env_shots.metrics = Some((size.x, size.y, ui.ctx.pixels_per_point()));
                    app.set_timeline_preview(ui.timeline_preview);
                }
            }));
            if frame.is_err() {
                self.crashed = true;
                app.audio.pause();
                if let Some(ui) = &mut self.ui {
                    ui.crash = Some(panic_message());
                }
                // --ui-rects runs keep the crash box for real clicks.
                if self.launch.automated && self.script.is_empty() && self.launch.ui_rects.is_none()
                {
                    quit!(self, el);
                    return;
                }
            }
        } else if let Some(ui) = &mut self.ui {
            let actions = ui.run(window, &ui::View::default(), &app.settings);
            if let Some(without_vivify) = crash_reload(actions, app) {
                reload = true;
                no_vivify = without_vivify;
            }
        }
        if reload {
            let time = app.current_time_after_crash();
            relaunch(time.map(|t| t * 1000.0), no_vivify);
            quit!(self, el);
            return;
        }
        if !self.crashed {
            self.update_media();
        }
        if self.crashed {
            self.run_crashed_script(el);
        }
        self.write_rects();
        self.present(el, fullscreen_toggle);
    }

    /// fpsLimit as main.js's loop: frames on a grid of 1 / min(240, limit) s that restarts when the limit changes, one
    /// drawn once its point is less than 0.5 ms away, the grid then on past the missed points; off in bench mode.
    /// False: too early, nothing drawn.
    fn fps_limit_due(&mut self, now: Instant) -> bool {
        let Some(interval) = self.fps_limit() else {
            self.fps_grid = None;
            self.frame_due = None;
            return true;
        };
        let mut next = match self.fps_grid {
            Some((grid, next)) if grid == interval => next,
            _ => now,
        };
        let due = now + FPS_LIMIT_SLACK >= next;
        if due {
            let behind = now.saturating_duration_since(next).as_secs_f64();
            next += interval.mul_f64((behind / interval.as_secs_f64()).floor() + 1.0);
        }
        self.fps_grid = Some((interval, next));
        self.frame_due = Some(next - FPS_LIMIT_SLACK);
        due
    }

    fn fps_limit(&self) -> Option<Duration> {
        let app = self.app.as_ref()?;
        let limit = app.settings.num("fpsLimit");
        (limit > 0.0 && app.opts.bench.is_none())
            .then(|| Duration::from_secs_f64(1.0 / limit.min(MAX_FPS_LIMIT)))
    }

    fn lose_device_when_due(&mut self) {
        if let (Some(at), Some(app)) = (self.launch.lose_device_at, &self.app) {
            if self.opened.elapsed().as_secs_f64() >= at {
                self.launch.lose_device_at = None;
                self.destroyed = true;
                println!(
                    "{}",
                    serde_json::json!({"event": "deviceDestroy", "at": at})
                );
                app.player.gpu().device.destroy();
            }
        }
        // wgpu reports a destroyed device lost at a poll once its queue has drained.
        if let (true, Some(app)) = (self.destroyed, &self.app) {
            let _ = app.player.gpu().device.poll(wgpu::PollType::Poll);
        }
    }

    fn apply_present_mode(&mut self) {
        let (Some(app), Some(surface), Some(config)) = (&self.app, &self.surface, &mut self.config)
        else {
            return;
        };
        let want = self
            .launch
            .present_mode
            .filter(|m| self.present_modes.contains(m))
            .unwrap_or_else(|| gpu::present_mode(&self.present_modes, app.vsync()));
        if config.present_mode != want {
            config.present_mode = want;
            surface.configure(&app.player.gpu().device, config);
            println!(
                "{}",
                serde_json::json!({"event": "presentMode", "mode": format!("{want:?}"), "vsync": app.vsync()})
            );
        }
    }

    fn update_media(&mut self) {
        if let (Some(media), Some(app)) = (&mut self.media, &mut self.app) {
            for command in media.commands() {
                app.media_command(command);
            }
            let state = app.media_state();
            if let Some(news) = media.update(state.as_ref()) {
                println!("{}", serde_json::json!({"event": "media", "sent": news}));
            }
        }
        if let (Some(media), Some(&at)) = (&self.media, self.launch.media_readback.first()) {
            let wall = self.opened.elapsed().as_secs_f64();
            if wall >= at {
                self.launch.media_readback.remove(0);
                println!(
                    "{}",
                    serde_json::json!({"event": "mediaReadback", "at": (wall * 100.0).round() / 100.0, "available": media.available, "info": media.readback()})
                );
            }
        }
    }

    fn present(&mut self, el: &ActiveEventLoop, fullscreen_toggle: bool) {
        let (Some(app), Some(surface), Some(config), Some(_)) =
            (&mut self.app, &self.surface, &self.config, &self.window)
        else {
            return;
        };
        let mut presented = false;
        match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                presented = true;
                let gpu = app.player.gpu();
                app.scene.copy_to(gpu, &frame.texture);
                if let Some(ui) = &mut self.ui {
                    let view = frame
                        .texture
                        .create_view(&wgpu::TextureViewDescriptor::default());
                    let mut encoder =
                        gpu.device
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("ui"),
                            });
                    ui.paint(
                        &gpu.device,
                        &gpu.queue,
                        &mut encoder,
                        &view,
                        [config.width, config.height],
                        Some(&app.scene.texture),
                    );
                    gpu.queue.submit(Some(encoder.finish()));
                }
                let readable = config.usage.contains(wgpu::TextureUsages::COPY_SRC);
                if readable && app.shots.len() as u32 > self.swapchain_reads {
                    self.swapchain_reads = app.shots.len() as u32;
                    let path = app.shots.last().unwrap().with_extension("swap.png");
                    save_opaque(gpu, &frame.texture, &path);
                }
                if let Some(path) = self.ui_shot.take() {
                    if readable {
                        save_opaque(gpu, &frame.texture, &path);
                        println!(
                            "{}",
                            serde_json::json!({"event": "uiShot", "path": path.display().to_string()})
                        );
                    } else {
                        eprintln!("uishot: the swapchain takes no copies");
                    }
                }
                gpu.queue.present(frame);
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                surface.configure(&app.player.gpu().device, config)
            }
            // macOS: a hidden or covered window's layer gives no drawable, at once.
            _ => {
                self.no_image += 1;
                if self.no_image == NO_IMAGE_PARK {
                    println!(
                        "{}",
                        serde_json::json!({"event": "surfaceParked", "parked": !self.no_park})
                    );
                }
                self.retry_at = Instant::now() + PARK_RETRY;
            }
        }
        if presented {
            if self.no_image >= NO_IMAGE_PARK {
                println!(
                    "{}",
                    serde_json::json!({"event": "surfaceParked", "parked": false, "after": self.no_image})
                );
            }
            self.no_image = 0;
        }
        let exit = app.exit;
        // Mailbox is bounded by the swapchain itself (D3D12's at twice the refresh).
        let unsynced = config.present_mode == wgpu::PresentMode::Immediate;
        if fullscreen_toggle {
            self.toggle_fullscreen();
        }
        if exit {
            quit!(self, el);
        } else if let Some(window) = &self.window {
            // Immediate is capped at twice the display's refresh, as Mailbox is: uncapped it burns CPU and GPU on frames
            // the display never shows.
            if unsynced {
                let hz = window
                    .current_monitor()
                    .and_then(|m| m.refresh_rate_millihertz())
                    .map_or(60.0, |mhz| f64::from(mhz) / 1000.0)
                    .clamp(30.0, 500.0);
                let capped = self.frame_started + Duration::from_secs_f64(1.0 / (2.0 * hz));
                self.frame_due = Some(self.frame_due.map_or(capped, |due| due.max(capped)));
            } else if self.frame_due.is_none() && !TRAITS.draws_from_about_to_wait {
                window.request_redraw();
            }
        }
    }

    /// --ui-rects: the client origin (physical px), egui's pixels per point and each named control's rect (points) and
    /// state, written atomically when they change.
    pub(super) fn write_rects(&mut self) {
        let (Some(path), Some(ui), Some(window)) =
            (&self.launch.ui_rects, &mut self.ui, &self.window)
        else {
            return;
        };
        let Some(probe) = ui.probe.take() else { return };
        let origin = window
            .inner_position()
            .map(|p| [p.x, p.y])
            .unwrap_or([0, 0]);
        let size = window.inner_size();
        let rects: serde_json::Map<String, serde_json::Value> = probe
            .0
            .iter()
            .map(|(name, rect, state)| (name.clone(), serde_json::json!({"r": rect, "on": state})))
            .collect();
        let text = serde_json::json!({"origin": origin, "size": [size.width, size.height], "ppp": ui.ctx.pixels_per_point(), "rects": rects}).to_string();
        if self.rects_written.as_deref() == Some(text.as_str()) {
            return;
        }
        let part = path.with_extension("part");
        if std::fs::write(&part, &text).is_ok() && std::fs::rename(&part, path).is_ok() {
            self.rects_written = Some(text);
        }
    }

    /// A parked window runs the app's logic every 10 ms without drawing (the page's timers in a hidden tab); Windows
    /// otherwise spins the loop on presents that return at once.
    pub(super) fn hidden_tick(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        // A lost device answers nothing until redraw has put the crash box up.
        if self.crashed
            || now < self.hidden_next
            || self.device_lost_reason.lock().is_ok_and(|l| l.is_some())
        {
            return;
        }
        self.hidden_next = now + Duration::from_millis(10);
        self.run_ui_script(el);
        self.open_dropped();
        let (Some(app), Some(config)) = (&mut self.app, &self.config) else {
            return;
        };
        self.loop_counts[1] += 1;
        app.hidden = true;
        let frame = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            app.frame(config.width, config.height)
        }));
        app.hidden = false;
        if frame.is_err() {
            self.crashed = true;
            app.audio.pause();
            if let Some(ui) = &mut self.ui {
                ui.crash = Some(panic_message());
            }
        } else if let Some(media) = &mut self.media {
            for command in media.commands() {
                app.media_command(command);
            }
            let state = app.media_state();
            let _ = media.update(state.as_ref());
        }
        if app.exit {
            quit!(self, el);
        }
    }

    /// `waiting`: asked for the loop's wait; else for a draw, which a due retry allows.
    pub(super) fn parked(&self, waiting: bool) -> bool {
        self.inactive
            || (!self.no_park
                && (self.occluded
                    || (self.no_image >= NO_IMAGE_PARK
                        && (waiting || Instant::now() < self.retry_at))))
    }

    pub(super) fn loop_event(&mut self) {
        if !self.launch.automated || self.loop_since.elapsed().as_secs_f64() < 2.0 {
            return;
        }
        let secs = self.loop_since.elapsed().as_secs_f64();
        let mut event = serde_json::json!({"event": "loop", "secs": (secs * 1000.0).round() / 1000.0, "frames": self.loop_counts[0], "hiddenTicks": self.loop_counts[1], "minimized": self.minimized, "cpu": platform::process_cpu_seconds()});
        platform::add_loop_event_fields(&mut event, self.redraw_events, self.pumped, self.inactive);
        self.pumped = 0;
        self.redraw_events = 0;
        println!("{event}");
        self.loop_counts = [0, 0];
        self.loop_since = Instant::now();
    }
}
