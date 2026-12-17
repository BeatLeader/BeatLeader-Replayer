//! The Clip tool's WebPs and GIFs: the rectangle of the view and the range of the song the UI chose, made by a render
//! process of the app's own (`--render` with `--clip`) into the Rendering tab's folder; the format, size and frame rate
//! kept in state.json.

use std::path::PathBuf;

use bsr_shell_core::json::Json;
use serde_json::json;

use super::App;
use crate::render::queue::{JobSpec, Outcome, RenderQueue, Status};
use crate::render::{clip_size, ClipFormat, ClipSpec, VideoCodec, CLIP_RATES, CLIP_SIZES};

const FORMAT_KEY: &str = "bsr.clip.format";
const SIZE_KEY: &str = "bsr.clip.size";
const FPS_KEY: &str = "bsr.clip.fps";
const DEFAULT_SIZE: u32 = 480;
const DEFAULT_FPS: u32 = 25;
/// The frames are drawn this many times the clip's scale, then scaled down.
const SUPERSAMPLE: f64 = 2.0;
const MAX_VIEW_PX: u32 = 4096;
/// iOS runs no process of the app's own.
const AVAILABLE: bool = !cfg!(target_os = "ios");

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ClipAction {
    /// The tool opened: what plays pauses.
    Open,
    /// The tool closed: a clip on its way is stopped.
    Close,
    /// Song times; `crop`: fractions of the view (x0, y0, x1, y1); `aspect`: the view's width / height.
    Make {
        from: f64,
        until: f64,
        crop: [f64; 4],
        aspect: f64,
    },
    Cancel,
    /// The clip made is set aside: back to the range and the rectangle.
    Again,
    Format(ClipFormat),
    Size(u32),
    Fps(u32),
    OpenFile,
    OpenFolder,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum ClipStatus {
    #[default]
    Idle,
    Loading,
    /// The part of the frames made.
    Rendering(f64),
    Done {
        file: String,
        bytes: u64,
        size: (u32, u32),
    },
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ClipView {
    /// A replay is open that a clip can be made of.
    pub(crate) available: bool,
    /// The replay's start and its end (or fail).
    pub(crate) span: (f64, f64),
    pub(crate) format: ClipFormat,
    pub(crate) size: u32,
    pub(crate) fps: u32,
    pub(crate) status: ClipStatus,
}

impl Default for ClipView {
    fn default() -> ClipView {
        ClipView {
            available: false,
            span: (0.0, 0.0),
            format: ClipFormat::default(),
            size: DEFAULT_SIZE,
            fps: DEFAULT_FPS,
            status: ClipStatus::Idle,
        }
    }
}

#[derive(Default)]
pub(super) struct ClipState {
    queue: RenderQueue,
    job: Option<u64>,
    size: (u32, u32),
    /// The file made and its length in bytes.
    done: Option<(PathBuf, u64)>,
    failed: Option<String>,
}

impl App {
    pub(super) fn clip_action(&mut self, action: ClipAction) {
        match action {
            ClipAction::Open => {
                if self.playing() {
                    self.toggle_play();
                }
                self.clip_reset();
            }
            ClipAction::Close => {
                self.clip_cancel();
                self.clip_reset();
            }
            ClipAction::Make {
                from,
                until,
                crop,
                aspect,
            } => self.clip_make(from, until, crop, aspect),
            ClipAction::Cancel => self.clip_cancel(),
            ClipAction::Again => self.clip_reset(),
            ClipAction::Format(format) => self.store.set(FORMAT_KEY, Json::str(format.extension())),
            ClipAction::Size(size) if CLIP_SIZES.contains(&size) => {
                self.store.set(SIZE_KEY, Json::Num(size as f64))
            }
            ClipAction::Fps(fps) if CLIP_RATES.contains(&fps) => {
                self.store.set(FPS_KEY, Json::Num(fps as f64))
            }
            ClipAction::Size(_) | ClipAction::Fps(_) => {}
            ClipAction::OpenFile => {
                if let Some((path, _)) = self.clip.done.as_ref().filter(|(p, _)| p.is_file()) {
                    crate::platform::open_path(path);
                }
            }
            ClipAction::OpenFolder => {
                if let Some(folder) = self.clip.done.as_ref().and_then(|(p, _)| p.parent()) {
                    crate::platform::open_path(folder);
                }
            }
        }
    }

    fn clip_format(&self) -> ClipFormat {
        self.store
            .text(FORMAT_KEY)
            .and_then(|id| ClipFormat::of_extension(&id))
            .unwrap_or_default()
    }

    fn clip_reset(&mut self) {
        self.clip.done = None;
        self.clip.failed = None;
    }

    fn clip_cancel(&mut self) {
        if let Some(id) = self.clip.job.take() {
            self.clip.queue.remove(id);
        }
    }

    fn clip_make(&mut self, from: f64, until: f64, crop: [f64; 4], aspect: f64) {
        if self.clip.job.is_some() || !AVAILABLE {
            return;
        }
        self.clip_reset();
        let source = match self.render_source() {
            Ok(source) => source,
            Err(error) => {
                self.clip.failed = Some(error.to_owned());
                return;
            }
        };
        let aspect = if aspect.is_finite() && aspect > 0.0 {
            aspect
        } else {
            16.0 / 9.0
        };
        let size = clip_size(
            crop,
            aspect,
            self.stored_choice(SIZE_KEY, &CLIP_SIZES, DEFAULT_SIZE),
        );
        let limit = self
            .player
            .gpu()
            .device
            .limits()
            .max_texture_dimension_2d
            .min(MAX_VIEW_PX) as f64;
        let wide = size.0 as f64 * SUPERSAMPLE / (crop[2] - crop[0]);
        let k = (limit / wide).min(limit / (wide / aspect)).min(1.0);
        let view = (
            ((wide * k).round() as u32).max(2),
            ((wide / aspect * k).round() as u32).max(2),
        );
        let fps = self.stored_choice(FPS_KEY, &CLIP_RATES, DEFAULT_FPS);
        let format = self.clip_format();
        let spec = JobSpec {
            title: format!("{} {}", self.render_title(), stamp(from)),
            source,
            folder: self.render_folder(),
            size: view,
            fps,
            bitrate: 0,
            codec: VideoCodec::H264,
            clip: Some(ClipSpec {
                from,
                until,
                crop,
                size,
                format,
            }),
            inherited: self.render_inherited(),
        };
        // The render process reads the settings file.
        self.save_settings_now();
        let (id, _) = self.clip.queue.add(spec);
        self.clip.queue.active = true;
        self.clip.job = Some(id);
        self.clip.size = size;
        self.event(
            "clipStarted",
            json!({"from": from, "until": until, "size": [size.0, size.1], "view": [view.0, view.1], "fps": fps, "format": format.extension()}),
        );
    }

    /// Once per frame: the render process's news.
    pub(super) fn clip_tick(&mut self) {
        for outcome in self.clip.queue.tick() {
            self.clip.job = None;
            match outcome {
                Outcome::Done { out, .. } => {
                    let bytes = std::fs::metadata(&out).map_or(0, |m| m.len());
                    self.event(
                        "clipDone",
                        json!({"out": out.display().to_string(), "bytes": bytes}),
                    );
                    self.clip.done = Some((out, bytes));
                }
                Outcome::Failed { error, .. } => {
                    self.event("clipFailed", json!({"error": error}));
                    self.clip.failed = Some(error);
                }
            }
            self.clip.queue.clear_finished();
        }
    }

    /// The app quits: no clip outlives it.
    pub(super) fn clip_shut_down(&mut self) {
        self.clip.queue.shut_down();
    }

    pub(super) fn clip_view(&self) -> ClipView {
        let status = if let Some(id) = self.clip.job {
            match self
                .clip
                .queue
                .jobs
                .iter()
                .find(|j| j.id == id)
                .map(|j| &j.status)
            {
                Some(Status::Rendering { done, total, .. }) if *total > 0.0 => {
                    ClipStatus::Rendering((done / total).clamp(0.0, 1.0))
                }
                Some(Status::Rendering { .. }) => ClipStatus::Rendering(0.0),
                _ => ClipStatus::Loading,
            }
        } else if let Some((path, bytes)) = &self.clip.done {
            ClipStatus::Done {
                file: path
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                bytes: *bytes,
                size: self.clip.size,
            }
        } else if let Some(error) = &self.clip.failed {
            ClipStatus::Failed(error.clone())
        } else {
            ClipStatus::Idle
        };
        ClipView {
            available: AVAILABLE
                && self
                    .load
                    .as_ref()
                    .is_some_and(|l| l.live.is_none() && l.loader.session.is_some()),
            span: (0.0, self.render_span().1),
            format: self.clip_format(),
            size: self.stored_choice(SIZE_KEY, &CLIP_SIZES, DEFAULT_SIZE),
            fps: self.stored_choice(FPS_KEY, &CLIP_RATES, DEFAULT_FPS),
            status,
        }
    }
}

/// 83.25 -> "1m23s".
fn stamp(seconds: f64) -> String {
    let s = seconds.max(0.0).floor() as u64;
    format!("{}m{:02}s", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_are_minutes_and_seconds() {
        assert_eq!(stamp(83.25), "1m23s");
        assert_eq!(stamp(5.0), "0m05s");
        assert_eq!(stamp(-1.0), "0m00s");
    }
}
