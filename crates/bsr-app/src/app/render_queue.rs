//! The Rendering tab: videos of replays, rendered one at a time by a process of the app's own (`--render`) while the
//! queue runs, with the video's shape, codec, bitrate and folder kept in state.json.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use bsr_shell_core::json::Json;
use serde_json::json;

use super::render::FOLDER_KEY;
use super::App;
use crate::background::Task;
use crate::render::queue::{JobSpec, Outcome, RenderQueue, Status};
use crate::render::{
    size_of_height, CodecSupport, Quality, VideoCodec, BITRATE_MAX_KBPS, BITRATE_MIN_KBPS,
    FRAME_RATES, HEIGHTS,
};
use crate::ui::Icon;

const HEIGHT_KEY: &str = "bsr.render.height";
const FPS_KEY: &str = "bsr.render.fps";
const QUALITY_KEY: &str = "bsr.render.quality";
const CODEC_KEY: &str = "bsr.render.codec";
/// Custom's, in kbps.
const BITRATE_KEY: &str = "bsr.render.bitrate";
const DEFAULT_HEIGHT: u32 = 1080;
const DEFAULT_FPS: u32 = 60;
const PROBE_EMPTY_AGAIN: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RenderAction {
    /// What plays joins the queue.
    Add,
    Start,
    Pause,
    Remove(u64),
    Retry(u64),
    ClearFinished,
    Height(u32),
    Fps(u32),
    Quality(Quality),
    /// The Bitrate slider's kbps: the quality turns Custom.
    Bitrate(u32),
    Codec(VideoCodec),
    /// The codecs this system encodes, found once.
    ProbeCodecs,
    PickFolder,
    OpenFolder,
    OpenVideo(u64),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RenderJobView {
    pub(crate) id: u64,
    pub(crate) title: String,
    pub(crate) file: String,
    pub(crate) status: Status,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RenderView {
    pub(crate) jobs: Vec<RenderJobView>,
    /// A job renders, or the next one starts once it ends.
    pub(crate) running: bool,
    pub(crate) can_add: bool,
    pub(crate) folder: String,
    pub(crate) height: u32,
    pub(crate) fps: u32,
    pub(crate) quality: Quality,
    pub(crate) codec: VideoCodec,
    /// None until found.
    pub(crate) codecs: Option<Vec<CodecSupport>>,
    /// The video's bits per second.
    pub(crate) bitrate: u32,
    /// The open replay's length as a video.
    pub(crate) seconds: Option<f64>,
}

impl Default for RenderView {
    fn default() -> RenderView {
        RenderView {
            jobs: Vec::new(),
            running: false,
            can_add: false,
            folder: String::new(),
            height: DEFAULT_HEIGHT,
            fps: DEFAULT_FPS,
            quality: Quality::High,
            codec: VideoCodec::H264,
            codecs: None,
            bitrate: Quality::High.effective_bitrate(None, 1920, 1080, DEFAULT_FPS),
            seconds: None,
        }
    }
}

#[derive(Default)]
pub(super) struct RenderQueueState {
    queue: RenderQueue,
    /// Pause holds the queue: jobs added later wait for Start.
    held: bool,
    picking: Option<Receiver<Option<PathBuf>>>,
    codecs: Option<Vec<CodecSupport>>,
    probing: Option<Task<Vec<CodecSupport>>>,
    probed: Option<Instant>,
}

impl App {
    fn render_quality(&self) -> Quality {
        self.store
            .text(QUALITY_KEY)
            .and_then(|q| Quality::of_id(&q))
            .unwrap_or(Quality::High)
    }

    /// The custom bitrate in kbps, if one was set.
    fn render_custom_kbps(&self) -> Option<u32> {
        match self.store.get(BITRATE_KEY) {
            Some(Json::Num(kbps)) if kbps.is_finite() => {
                Some((*kbps as u32).clamp(BITRATE_MIN_KBPS, BITRATE_MAX_KBPS))
            }
            _ => None,
        }
    }

    /// Width, height and frame rate.
    fn render_shape(&self) -> (u32, u32, u32) {
        let height = self.stored_choice(HEIGHT_KEY, &HEIGHTS, DEFAULT_HEIGHT);
        let (width, height) = size_of_height(height);
        (
            width,
            height,
            self.stored_choice(FPS_KEY, &FRAME_RATES, DEFAULT_FPS),
        )
    }

    fn render_bitrate(&self) -> u32 {
        let (width, height, fps) = self.render_shape();
        self.render_quality()
            .effective_bitrate(self.render_custom_kbps(), width, height, fps)
    }

    /// The chosen codec; H.264 where it does not encode.
    fn render_codec(&self) -> VideoCodec {
        let chosen = self
            .store
            .text(CODEC_KEY)
            .and_then(|c| VideoCodec::of_id(&c))
            .unwrap_or(VideoCodec::H264);
        match &self.render_queue.codecs {
            Some(codecs) if !codecs.iter().any(|c| c.codec == chosen) => VideoCodec::H264,
            _ => chosen,
        }
    }

    fn set_custom_kbps(&mut self, kbps: u32) {
        let kbps = kbps.clamp(BITRATE_MIN_KBPS, BITRATE_MAX_KBPS);
        self.store.set(BITRATE_KEY, Json::Num(kbps as f64));
    }

    fn render_add(&mut self) {
        let source = match self.render_source() {
            Ok(source) => source,
            Err(error) => {
                self.notify(error, Some(Icon::Clapperboard));
                return;
            }
        };
        let (width, height, fps) = self.render_shape();
        let spec = JobSpec {
            title: self.render_title(),
            source,
            folder: self.render_folder(),
            size: (width, height),
            fps,
            bitrate: self.render_bitrate(),
            codec: self.render_codec(),
            clip: None,
            inherited: self.render_inherited(),
        };
        let (_, out) = self.render_queue.queue.add(spec);
        self.event("renderAdded", json!({"out": out.display().to_string()}));
        if !self.render_queue.held {
            self.render_start();
        }
    }

    fn render_start(&mut self) {
        // The render process reads the settings file.
        self.save_settings_now();
        self.render_queue.held = false;
        self.render_queue.queue.active = true;
    }

    pub(super) fn render_action(&mut self, action: RenderAction) {
        let queue = &mut self.render_queue.queue;
        match action {
            RenderAction::Add => self.render_add(),
            RenderAction::Start => self.render_start(),
            RenderAction::Pause => {
                self.render_queue.held = true;
                queue.pause();
            }
            RenderAction::Remove(id) => queue.remove(id),
            RenderAction::Retry(id) => {
                queue.retry(id);
                if !self.render_queue.held {
                    self.render_start();
                }
            }
            RenderAction::ClearFinished => queue.clear_finished(),
            RenderAction::Height(height) if HEIGHTS.contains(&height) => {
                self.store.set(HEIGHT_KEY, Json::Num(height as f64))
            }
            RenderAction::Fps(fps) if FRAME_RATES.contains(&fps) => {
                self.store.set(FPS_KEY, Json::Num(fps as f64))
            }
            RenderAction::Quality(quality) => {
                if quality == Quality::Custom && self.render_custom_kbps().is_none() {
                    let kbps = (self.render_bitrate() as f64 / 1000.0).round() as u32;
                    self.set_custom_kbps(kbps);
                }
                self.store.set(QUALITY_KEY, Json::str(quality.id()))
            }
            RenderAction::Bitrate(kbps) => {
                self.set_custom_kbps(kbps);
                self.store.set(QUALITY_KEY, Json::str(Quality::Custom.id()))
            }
            RenderAction::Codec(codec) => self.store.set(CODEC_KEY, Json::str(codec.id())),
            RenderAction::ProbeCodecs => {
                let state = &mut self.render_queue;
                let due = match &state.codecs {
                    None => true,
                    Some(codecs) => {
                        codecs.is_empty()
                            && state
                                .probed
                                .is_none_or(|t| t.elapsed() >= PROBE_EMPTY_AGAIN)
                    }
                };
                if due && state.probing.is_none() {
                    state.probing = Some(Task::spawn(crate::platform::probe_video_codecs));
                }
            }
            RenderAction::PickFolder => {
                if self.render_queue.picking.is_none() {
                    self.render_queue.picking = Some(crate::platform::pick_folder(
                        crate::platform::FolderPick::Videos,
                    ));
                }
            }
            RenderAction::OpenFolder => {
                let folder = self.render_folder();
                match std::fs::create_dir_all(&folder) {
                    Ok(()) => crate::platform::open_path(&folder),
                    Err(e) => self.notify(
                        &format!("{}: {e}", folder.display()),
                        Some(Icon::Clapperboard),
                    ),
                }
            }
            RenderAction::OpenVideo(id) => {
                if let Some(job) = queue.jobs.iter().find(|j| j.id == id) {
                    if job.status == Status::Done && job.out.is_file() {
                        crate::platform::open_path(&job.out);
                    }
                }
            }
            RenderAction::Height(_) | RenderAction::Fps(_) => {}
        }
    }

    /// Once per frame: the codecs found, the chosen folder, the render process's news, the next job.
    pub(super) fn render_queue_tick(&mut self) {
        if let Some(found) = self.render_queue.probing.as_mut().and_then(Task::poll) {
            self.render_queue.probing = None;
            self.render_queue.probed = Some(Instant::now());
            let codecs = found.unwrap_or_default();
            let listed: Vec<_> = codecs
                .iter()
                .map(|c| json!({"codec": c.codec.id(), "hardware": c.hardware}))
                .collect();
            self.event("renderCodecs", json!({ "codecs": listed }));
            self.render_queue.codecs = Some(codecs);
        }
        if let Some(picking) = &self.render_queue.picking {
            match picking.try_recv() {
                Ok(folder) => {
                    self.render_queue.picking = None;
                    if let Some(folder) = folder {
                        self.store
                            .set(FOLDER_KEY, Json::str(&folder.display().to_string()));
                    }
                }
                Err(TryRecvError::Disconnected) => self.render_queue.picking = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        for outcome in self.render_queue.queue.tick() {
            match outcome {
                Outcome::Done { title, out } => {
                    self.notify(&format!("Video ready: {title}"), Some(Icon::Clapperboard));
                    self.event(
                        "renderDone",
                        json!({"title": title, "out": out.display().to_string()}),
                    );
                }
                Outcome::Failed { title, error } => {
                    self.notify(
                        &format!("The video of {title} failed: {error}"),
                        Some(Icon::Clapperboard),
                    );
                    self.event("renderFailed", json!({"title": title, "error": error}));
                }
            }
        }
    }

    /// The app quits: no render outlives it.
    pub fn render_queue_shut_down(&mut self) {
        self.render_queue.queue.shut_down();
        self.clip_shut_down();
    }

    pub(super) fn render_view(&self) -> RenderView {
        let queue = &self.render_queue.queue;
        RenderView {
            jobs: queue
                .jobs
                .iter()
                .map(|job| RenderJobView {
                    id: job.id,
                    title: job.title.clone(),
                    file: job
                        .out
                        .file_name()
                        .map(|f| f.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    status: job.status.clone(),
                })
                .collect(),
            running: queue.active,
            can_add: self.load.as_ref().is_some_and(|l| l.live.is_none()),
            folder: self.render_folder().display().to_string(),
            height: self.stored_choice(HEIGHT_KEY, &HEIGHTS, DEFAULT_HEIGHT),
            fps: self.stored_choice(FPS_KEY, &FRAME_RATES, DEFAULT_FPS),
            quality: self.render_quality(),
            codec: self.render_codec(),
            codecs: self.render_queue.codecs.clone(),
            bitrate: self.render_bitrate(),
            seconds: self.render_seconds(),
        }
    }

    /// The open replay's length as a video.
    fn render_seconds(&self) -> Option<f64> {
        self.load.as_ref().filter(|l| l.live.is_none())?;
        let (start, end) = self.render_span();
        Some(self.video_seconds(start, end)).filter(|s| *s > 0.0)
    }
}
