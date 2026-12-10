use std::path::PathBuf;

use bsr_shell_core::json::Json;
use serde_json::json;

use super::{App, VIVIFY_VIDEO_SETTLE_FRAMES};
use crate::app::setting_keys as keys;

impl App {
    /// Held shots: once the load started, the shots' settings, then per pose the free camera pinned, `settle` frames
    /// and the scene read back.
    pub(super) fn take_shots(&mut self) {
        if self.opts.poses.is_empty() || self.opts.out.is_none() {
            return;
        }
        let started = self.load.as_ref().is_some_and(|l| l.started);
        if !started {
            if self
                .load
                .as_ref()
                .is_some_and(|l| l.loader.failed.is_some())
            {
                self.exit = true;
            }
            return;
        }
        match self.shot {
            None => {
                if self.opts.shot_hud && !self.overlay.as_ref().is_some_and(|o| o.settled())
                    || !self.reesabers_settled()
                    || !self.custom_models_settled()
                {
                    return;
                }
                self.apply_shot_settings();
                self.shot = Some((0, 0));
            }
            // Vivify's videos and Cinema's screen show their held-time frames first, for a while at most.
            Some((pose, frames))
                if frames + 1 >= self.opts.settle
                    && (self.vivify_videos_settled() && self.cinema_settled()
                        || frames + 1 >= self.opts.settle + VIVIFY_VIDEO_SETTLE_FRAMES) =>
            {
                self.save_shot(pose);
                if pose + 1 < self.opts.poses.len() {
                    self.shot = Some((pose + 1, 0));
                } else {
                    self.exit = true;
                }
            }
            Some((pose, frames)) => self.shot = Some((pose, frames + 1)),
        }
    }

    /// In the page layer: never saved into the user's settings.
    fn apply_shot_settings(&mut self) {
        for (key, value) in [
            (keys::SHOW_HUD, Json::Bool(false)),
            (keys::TRAIL_TYPE, Json::str("none")),
            (keys::REDUCED_DEBRIS, Json::Bool(true)),
        ] {
            if key == keys::SHOW_HUD && self.opts.shot_hud
                || key == keys::TRAIL_TYPE && self.opts.shot_trails
            {
                continue;
            }
            bsr_shell_core::json::obj_set(&mut self.settings.page, key, value);
        }
        let changed = self.settings.relayer();
        self.apply_changed(changed);
        if self.cameras.active() {
            let calls = self.cameras.set_pov(&mut self.settings, false, true);
            self.dispatch(calls);
        }
        self.player.set_camera_mode(0);
    }

    fn save_shot(&mut self, pose: usize) {
        let Some(out) = self.opts.out.clone() else {
            return;
        };
        let path = PathBuf::from(format!("{}-p{pose}.png", out.display()));
        let rgba = self.scene.read_rgba(self.player.gpu());
        let (width, height) = (self.scene.width, self.scene.height);
        // Screenshots are opaque.
        let opaque: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = image::save_buffer(&path, &opaque, width, height, image::ColorType::Rgba8) {
            eprintln!("shot {}: {e}", path.display());
        }
        self.shots.push(path.clone());
        self.event(
            "shot",
            json!({"pose": pose, "path": path.display().to_string()}),
        );
    }
}
