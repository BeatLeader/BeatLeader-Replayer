use bsr_engine::gpu::LimitsChoice;
use winit::event_loop::ActiveEventLoop;

use super::crash::{crash_reload, relaunch, with_log_hint};
use super::frame::save_opaque;
use super::Shell;
use crate::platform::{self, TRAITS};
use crate::{gpu, ui};

/// "Destroyed", not "Destroyed: ".
pub(super) fn lost_reason(reason: wgpu::DeviceLostReason, message: &str) -> String {
    let message = message.trim();
    if message.is_empty() {
        format!("{reason:?}")
    } else {
        format!("{reason:?}: {message}")
    }
}

impl Shell {
    pub(super) fn device_lost(&mut self, reason: String) {
        println!(
            "{}",
            serde_json::json!({"event": "deviceLost", "reason": reason})
        );
        self.crashed = true;
        if let Some(app) = &mut self.app {
            app.audio.pause();
        }
        let Some(window) = self.window.clone() else {
            return;
        };
        // A window takes one swapchain at a time: join and drop the presenter before opening the replacement.
        self.presenter = None;
        self.surface = None;
        let opened = gpu::open(
            Some(window.clone()),
            LimitsChoice::Adapter,
            self.launch.vulkan,
            None,
        )
        .and_then(|(new_gpu, surface)| {
            let surface = surface.ok_or("no surface")?;
            let size = platform::surface_size(&window);
            let mut config = gpu::surface_config(&new_gpu, &surface, size.width, size.height)?;
            if surface
                .get_capabilities(&new_gpu.adapter)
                .usages
                .contains(wgpu::TextureUsages::COPY_SRC)
            {
                config.usage |= wgpu::TextureUsages::COPY_SRC;
            }
            surface.configure(&new_gpu.device, &config);
            let max_side = new_gpu.device.limits().max_texture_dimension_2d as usize;
            let ui = ui::Ui::new(&window, &new_gpu.device, gpu::SCENE_FORMAT, max_side)?;
            Ok((new_gpu, surface, config, ui))
        });
        match opened {
            Ok((new_gpu, surface, config, mut ui)) => {
                println!(
                    "{}",
                    serde_json::json!({"event": "deviceReplaced", "adapter": format!("{:?}", new_gpu.adapter.get_info().name)})
                );
                ui.crash = Some(with_log_hint(format!(
                    "The graphics device was lost ({reason}). Reload starts the app again."
                )));
                // egui-winit takes a button press only after a pointer move: a click on Reload without a move did nothing.
                let moved = winit::event::WindowEvent::CursorMoved {
                    device_id: winit::event::DeviceId::dummy(),
                    position: winit::dpi::PhysicalPosition::new(
                        self.cursor.0 * self.scale,
                        self.cursor.1 * self.scale,
                    ),
                };
                ui.on_event(&window, &moved);
                self.ui = Some(ui);
                self.surface = Some(surface);
                self.config = Some(config);
                self.crash_box_gpu = Some(new_gpu);
            }
            Err(e) => eprintln!("after the lost device, no other: {e}"),
        }
    }

    pub(super) fn redraw_lost(&mut self, el: &ActiveEventLoop) {
        if self.minimized || self.parked(false) {
            return;
        }
        self.loop_counts[0] += 1;
        self.run_crashed_script(el);
        let (Some(gpu), Some(surface), Some(config), Some(window), Some(ui), Some(app)) = (
            &self.crash_box_gpu,
            &self.surface,
            &self.config,
            &self.window,
            &mut self.ui,
            &mut self.app,
        ) else {
            return;
        };
        let actions = ui.run(window, &ui::View::default(), &app.settings);
        let reload = crash_reload(actions, app);
        if self.launch.ui_rects.is_some() {
            let (press, release, position) = ui.ctx.input(|i| {
                (
                    i.pointer.any_pressed(),
                    i.pointer.any_released(),
                    i.pointer.interact_pos(),
                )
            });
            if press || release {
                println!(
                    "{}",
                    serde_json::json!({"event": "lostInput", "press": press, "release": release, "at": position.map(|p| [p.x, p.y]), "reload": reload.is_some()})
                );
            }
        }
        if let Some(no_vivify) = reload {
            let time = app.current_time_after_crash();
            relaunch(time.map(|t| t * 1000.0), no_vivify);
            quit!(self, el);
            return;
        }
        if let wgpu::CurrentSurfaceTexture::Success(frame)
        | wgpu::CurrentSurfaceTexture::Suboptimal(frame) = surface.get_current_texture()
        {
            let view = frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("lost: ui"),
                });
            {
                let _clear = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("lost: clear"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
            }
            ui.paint(
                &gpu.device,
                &gpu.queue,
                &mut encoder,
                &frame.texture,
                [config.width, config.height],
                None,
            );
            gpu.queue.submit(Some(encoder.finish()));
            if let Some(path) = self.ui_shot.take() {
                if config.usage.contains(wgpu::TextureUsages::COPY_SRC) {
                    save_opaque(gpu, &frame.texture, &path);
                    println!(
                        "{}",
                        serde_json::json!({"event": "uiShot", "path": path.display().to_string()})
                    );
                }
            }
            gpu.queue.present(frame);
        }
        if !TRAITS.draws_from_about_to_wait {
            window.request_redraw();
        }
        self.write_rects();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn lost_reason_text() {
        assert_eq!(
            super::lost_reason(wgpu::DeviceLostReason::Destroyed, ""),
            "Destroyed"
        );
        assert_eq!(
            super::lost_reason(wgpu::DeviceLostReason::Destroyed, "  "),
            "Destroyed"
        );
        assert_eq!(
            super::lost_reason(
                wgpu::DeviceLostReason::Unknown,
                "Device lost: DXGI_ERROR_DEVICE_REMOVED"
            ),
            "Unknown: Device lost: DXGI_ERROR_DEVICE_REMOVED"
        );
    }
}
