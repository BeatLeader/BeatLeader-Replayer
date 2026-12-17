//! What the render processes are given (the replay, its title, the app's own switches, the folder) and, in a render
//! process, its load.

use std::path::PathBuf;

use bsr_shell_core::json::Json;

use super::App;
use crate::load::{PreviewMap, Source};
use crate::render::default_folder;

pub(super) const FOLDER_KEY: &str = "bsr.render.folder";

/// A render process's load.
pub(crate) enum RenderLoad {
    Loading,
    Failed(String),
    Playing,
    /// At the song's end or the fail time.
    Finished,
}

impl App {
    pub(crate) fn render_load(&self) -> RenderLoad {
        let Some(load) = &self.load else {
            return RenderLoad::Loading;
        };
        if let Some(error) = &load.loader.failed {
            return RenderLoad::Failed(error.clone());
        }
        if load.live.is_some() {
            return RenderLoad::Failed("A live stream can't be rendered.".into());
        }
        if load.finished {
            RenderLoad::Finished
        } else if load.started {
            RenderLoad::Playing
        } else {
            RenderLoad::Loading
        }
    }

    /// The song times the video runs between: the start, and the song's end or the fail time.
    pub(crate) fn render_span(&self) -> (f64, f64) {
        let start = self.load.as_ref().map_or(0.0, |l| l.start_time);
        let fail_time = self
            .load
            .as_ref()
            .and_then(|l| l.loader.replay_info.as_ref())
            .and_then(|i| i["failTime"].as_f64())
            .filter(|t| *t > 0.0);
        let duration = self.duration();
        (start, fail_time.map_or(duration, |t| t.min(duration)))
    }

    /// How long the video between `from` and `to` (song times) runs: each moment at the speed it plays at.
    pub(crate) fn video_seconds(&self, from: f64, to: f64) -> f64 {
        self.speed.rules.video_seconds(from, to)
    }

    /// A render plays once the whole song is decoded, every model and the HUD are in, and Cinema's video is open in
    /// the environment it asked for.
    pub(super) fn render_waits(&self) -> bool {
        self.opts.render
            && (self.audio.decoding()
                || !self.objects_loaded
                || !self.reesabers_settled()
                || !self.custom_models_settled()
                || !self.overlay.as_ref().is_none_or(|o| o.settled())
                || !self.cinema_render_ready()
                || self.env_loading.is_some())
    }

    /// The videos' and the clips' folder.
    pub(super) fn render_folder(&self) -> PathBuf {
        self.store
            .text(FOLDER_KEY)
            .filter(|f| !f.is_empty())
            .map_or_else(default_folder, PathBuf::from)
    }

    /// A number kept in state.json, if it is one of `allowed`.
    pub(super) fn stored_choice(&self, key: &str, allowed: &[u32], default: u32) -> u32 {
        match self.store.get(key) {
            Some(Json::Num(n)) if allowed.contains(&(*n as u32)) => *n as u32,
            _ => default,
        }
    }

    /// "Player - Song (Expert+)", or the map's for a preview.
    pub(super) fn render_title(&self) -> String {
        let Some(load) = &self.load else {
            return String::new();
        };
        let session = load.loader.session.as_ref();
        let text = |key: &str| {
            session
                .and_then(|s| s[key].as_str())
                .unwrap_or("")
                .trim()
                .to_owned()
        };
        let song = text("songName");
        let player = self
            .card
            .player
            .as_ref()
            .and_then(|p| p["name"].as_str())
            .filter(|_| !load.loader.is_preview())
            .map(|name| name.trim().to_owned())
            .unwrap_or_default();
        let difficulty = crate::ui::difficulty_name(&load.loader.difficulty);
        let mut title = [player, song]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" - ");
        if !difficulty.is_empty() {
            title += &format!(" ({difficulty})");
        }
        title
    }

    /// What plays, as the render process's command line names it: the page link, else the files on disk.
    pub(super) fn render_source(&mut self) -> Result<Vec<String>, &'static str> {
        let load = self.load.as_ref().ok_or("Open a replay to render it.")?;
        if load.live.is_some() || matches!(load.loader.source, Source::Live(_)) {
            return Err("A live stream can't be rendered.");
        }
        if matches!(load.loader.source, Source::Playlist(_)) {
            return Err("Open one of the playlist's replays to render it.");
        }
        let (mode, difficulty) = (load.loader.mode.clone(), load.loader.difficulty.clone());
        let local = match &load.loader.source {
            Source::Link(path) | Source::Tarf { path, map: None } => vec![path.clone()],
            Source::Files { map, bsor } => vec![format!("--map={map}"), format!("--bsor={bsor}")],
            Source::Preview { map, .. } => {
                let map = match map {
                    PreviewMap::Folder(folder) => format!("--folder={}", folder.display()),
                    PreviewMap::Zip(zip) => zip.clone(),
                    _ => String::new(),
                };
                let mut arguments = vec![map];
                if !difficulty.is_empty() {
                    arguments.push(format!("--difficulty={difficulty}"));
                    arguments.push(format!("--mode={mode}"));
                }
                arguments
            }
            _ => Vec::new(),
        };
        if let Some(url) = self.copy_url(false, true) {
            return Ok(vec![url]);
        }
        if local.first().is_some_and(|first| !first.is_empty()) {
            Ok(local)
        } else {
            Err("This replay can't be rendered.")
        }
    }

    /// The app's own switches that the render process needs to see what it sees.
    pub(super) fn render_inherited(&self) -> Vec<String> {
        let o = &self.opts;
        [
            ("settings", &o.settings_file),
            ("data-dir", &o.data_dir),
            ("cache-dir", &o.cache_dir),
            ("maps-folder", &o.maps_folder),
            ("reesabers-module", &o.reesabers_module),
        ]
        .into_iter()
        .filter_map(|(name, path)| Some(format!("--{name}={}", path.as_ref()?.display())))
        .chain(
            o.reesabers_api
                .as_ref()
                .map(|api| format!("--reesabers-api={api}")),
        )
        .collect()
    }
}
