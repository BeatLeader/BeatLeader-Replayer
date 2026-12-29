use winit::event::{Touch, TouchPhase};

use super::Shell;
use crate::platform::{self, AudioPauseReason};
use crate::ui::Icon;

impl Shell {
    pub(super) fn touch(&mut self, touch: &Touch) {
        let at = (touch.location.x / self.scale, touch.location.y / self.scale);
        let view = self.css_view();
        let over_ui = self
            .ui
            .as_ref()
            .is_some_and(|u| u.over_ui(at.0 as f32, at.1 as f32) || u.clip_open());
        let Some(app) = &mut self.app else { return };
        let ours = self.scene_touches.iter().any(|t| t.0 == touch.id);
        if self.launch.automated && touch.phase == TouchPhase::Started {
            println!(
                "{}",
                serde_json::json!({"event": "touch", "phase": "Started", "id": touch.id, "at": [at.0, at.1], "overUi": over_ui, "hasLoad": app.has_load()})
            );
        }
        match touch.phase {
            TouchPhase::Started => {
                if over_ui || !app.has_load() {
                    return;
                }
                if self.scene_touches.is_empty()
                    && app.restart_button_at(at.0, at.1, view.0, view.1)
                {
                    app.restart();
                    return;
                }
                self.scene_touches.push((touch.id, at));
                let fingers: Vec<(f64, f64)> = self.scene_touches.iter().map(|t| t.1).collect();
                app.cameras.touch_start(&fingers);
            }
            TouchPhase::Moved if ours => {
                if let Some(finger) = self.scene_touches.iter_mut().find(|t| t.0 == touch.id) {
                    finger.1 = at;
                }
                let fingers: Vec<(f64, f64)> = self.scene_touches.iter().map(|t| t.1).collect();
                app.cameras.touch_move(&fingers, view);
            }
            TouchPhase::Ended | TouchPhase::Cancelled if ours => {
                self.scene_touches.retain(|t| t.0 != touch.id);
                app.cameras.touch_end();
            }
            _ => {}
        }
        if self.launch.automated && matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled)
        {
            let camera = self
                .app
                .as_ref()
                .map(|a| a.cameras.position_query(&a.settings));
            println!(
                "{}",
                serde_json::json!({"event": "touch", "phase": format!("{:?}", touch.phase), "id": touch.id, "at": [at.0, at.1], "overUi": over_ui, "scene": self.scene_touches.len(), "camera": camera})
            );
        }
    }

    /// iOS stops a resigned app soon after and ends one that uses the GPU in the background; back, its drawables may be
    /// gone.
    pub(super) fn set_inactive(&mut self, on: bool) {
        if on == self.inactive {
            return;
        }
        self.inactive = on;
        let mut paused = false;
        if on {
            if let Some(app) = &mut self.app {
                if app.audio.clock.playing || app.scrub_held() {
                    app.toggle_play();
                    paused = true;
                }
                app.save_settings_now();
            }
            self.scene_touches.clear();
        } else if let Some(config) = &self.config {
            if let Some(presenter) = &mut self.presenter {
                presenter.configure(config.clone());
            } else if let (Some(gpu), Some(surface)) = (&self.crash_box_gpu, &self.surface) {
                surface.configure(&gpu.device, config);
            }
            self.no_image = 0;
        }
        println!(
            "{}",
            serde_json::json!({"event": "lifecycle", "inactive": on, "paused": paused, "footprintMB": platform::memory_footprint_mb()})
        );
    }

    pub(super) fn audio_pause(&mut self) {
        let Some(reason) = platform::take_audio_pause_request() else {
            return;
        };
        let Some(app) = &mut self.app else { return };
        if app.audio.clock.playing || app.scrub_held() {
            app.toggle_play();
            app.notify(
                if reason == AudioPauseReason::HeadphonesRemoved {
                    "Paused: headphones disconnected"
                } else {
                    "Paused"
                },
                Some(Icon::Pause),
            );
        }
        println!(
            "{}",
            serde_json::json!({"event": "audioPause", "why": reason.name()})
        );
    }
}
