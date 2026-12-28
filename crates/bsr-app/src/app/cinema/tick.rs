//! The per-frame step: the video's newest frame into the engine, the sync rules, the screen.

use bsr_shell_core::json::Json;
use bsr_shell_play::cinema::{self as c, Act, FrameIn, FrameOut, ScreenOptions};
use serde_json::json;

use super::config::ConfigSearch;
use super::{CinemaState, Reopen};
use crate::app::setting_keys as keys;
use crate::app::App;
use crate::video::{Frame, Input};

/// A render waits this long for a video frame before the video counts as failed.
const FRAME_PATIENCE: std::time::Duration = std::time::Duration::from_secs(30);

/// Settings that set the video up again.
const SETUP_KEYS: [&str; 4] = [
    keys::CINEMA_VIDEOS,
    keys::CINEMA_QUALITY,
    keys::CINEMA_OVERRIDE_ENVIRONMENT,
    keys::CINEMA_ENVIRONMENT_OVERRIDES,
];
/// Settings that place the screen again.
const SHAPE_KEYS: [&str; 3] = [
    keys::CINEMA_CURVED_SCREEN,
    keys::CINEMA_TRANSPARENCY,
    keys::CINEMA_CORNER_ROUNDNESS,
];

impl App {
    fn cinema_signature(&self, watched: &[&str]) -> String {
        watched
            .iter()
            .map(|k| {
                self.settings
                    .get(k)
                    .map_or_else(|| "undefined".into(), Json::stringify)
            })
            .collect::<Vec<_>>()
            .join("|")
    }

    /// Once per frame, before the player's frame.
    pub(in crate::app) fn cinema_tick(&mut self, t: f64, playing: bool) {
        if self.cinema.serial != self.serial {
            self.cinema_close("new load");
            self.cinema = CinemaState {
                serial: self.serial,
                ..CinemaState::default()
            };
            self.cinema.settings_signature = self.cinema_signature(&SETUP_KEYS);
            self.cinema.shape_signature = self.cinema_signature(&SHAPE_KEYS);
        }
        let Some(l) = &self.load else { return };
        if l.loader.session.is_none() || self.opts.held.is_some() && self.opts.bench.is_some() {
            return;
        }
        self.cinema_settings_changed();
        if matches!(self.cinema.config_search, ConfigSearch::Waiting) {
            self.cinema_search_config();
        }
        let Some(config) = self.cinema.config.clone() else {
            return;
        };
        if self.cinema.retry_at.is_some_and(|at| self.ms() >= at) {
            self.cinema_retry();
        }
        self.cinema_still_decoded();
        // A failed video waiting for its retry, or no decoder at all: the frame rules run on, broken (the still shows).
        let waiting = self.cinema.video.is_none()
            && (self.cinema.retry_at.is_some() || self.cinema.no_decoder);
        if self.cinema.sync.is_none() || (self.cinema.video.is_none() && !waiting) {
            return;
        }
        let now = self.ms();
        let dt = self.cinema.last_ms.map_or(0.0, |p| (now - p) / 1000.0);
        self.cinema.last_ms = Some(now);
        if let Some(why) = self.cinema.video.as_ref().and_then(|v| v.failed.clone()) {
            let refused = self.cinema.video.as_ref().and_then(|v| v.refused.clone());
            return self.cinema_source_failed(&why, refused.as_deref());
        }
        // A render steps the video to each frame's time itself, on its own clock.
        let exact = self.opts.render;
        if exact {
            if let Some(video) = &mut self.cinema.video {
                video.pull();
            }
        } else {
            self.cinema_copy_frame(dt, now);
        }
        self.cinema_log_download();
        let input = self.cinema_frame_input(&config, t, playing, waiting);
        let youtube = self.cinema.youtube.is_some();
        let out = self
            .cinema
            .sync
            .as_mut()
            .unwrap()
            .frame(&config, youtube, &input);
        let sync_aspect = self.cinema.sync.as_ref().and_then(|s| s.aspect);
        if !exact {
            self.cinema_act(&out.acts);
        }
        // The screen again for a new aspect, or when the shape settings changed.
        if let Some(aspect) = out.placed.or(self
            .cinema
            .screen_aspect
            .is_none()
            .then_some(sync_aspect)
            .flatten())
        {
            self.cinema_place_screen(&config, aspect);
        }
        self.cinema.want_frames = out.want_frames;
        if exact && out.want_frames && !waiting {
            self.cinema_frame_at(out.target, now);
        }
        self.cinema_show(&out, input.still_ready);
        self.cinema_time_seek(now, out.target);
        if now - self.cinema.logged_at >= 1000.0 && self.cinema.video.is_some() {
            self.cinema.logged_at = now;
            let video = self.cinema.video.as_ref().unwrap();
            let element = super::cinema_element(video, youtube);
            self.event("cinemaSync", json!({"t": t, "target": out.target, "video": element.time, "frame": video.last_frame(), "playing": playing, "seeking": element.seeking, "brightness": out.brightness, "copies": self.cinema.copies, "seeks": self.cinema.seeks}));
        }
    }

    fn cinema_settings_changed(&mut self) {
        let signature = self.cinema_signature(&SETUP_KEYS);
        if signature != self.cinema.settings_signature {
            self.cinema.settings_signature = signature;
            self.cinema_close("setting");
            let map = self.cinema.map;
            self.cinema = CinemaState {
                serial: self.serial,
                map,
                settings_signature: self.cinema.settings_signature.clone(),
                shape_signature: self.cinema.shape_signature.clone(),
                ..CinemaState::default()
            };
        }
        let shape = self.cinema_signature(&SHAPE_KEYS);
        if shape != self.cinema.shape_signature {
            self.cinema.shape_signature = shape;
            self.cinema.screen_aspect = None;
            if let Some(sync) = &mut self.cinema.sync {
                sync.aspect = None;
            }
        }
    }

    fn cinema_retry(&mut self) {
        self.cinema.retry_at = None;
        match self.cinema.reopen.clone() {
            Some(Reopen::Url(url)) => self.cinema_stream(&url),
            Some(Reopen::File(path)) => self.cinema_play(Input::File(path)),
            None => {}
        }
    }

    /// The newest frame, while the screen is due.
    fn cinema_copy_frame(&mut self, dt: f64, now: f64) {
        let Some(frame) = self.cinema.video.as_mut().and_then(|v| v.tick(dt)) else {
            return;
        };
        if self
            .cinema
            .sync
            .as_ref()
            .is_some_and(|s| s.aspect.is_some())
        {
            self.cinema_upload(&frame, now);
        }
        frame.recycle();
    }

    /// A render's frame: the one at `target`, decoded first, once the screen has its texture (it is built with the
    /// frame after the one placing it).
    fn cinema_frame_at(&mut self, target: f64, now: f64) {
        let Some((width, height)) = self.cinema.video.as_ref().map(|v| (v.width, v.height)) else {
            return;
        };
        let (gpu, renderer) = self.player.parts_mut();
        if renderer
            .cinema
            .video_texture(&gpu.device, width, height)
            .is_none()
        {
            return;
        }
        let Some(frame) = self
            .cinema
            .video
            .as_mut()
            .and_then(|v| v.frame_at(target, FRAME_PATIENCE))
        else {
            return;
        };
        self.cinema_upload(&frame, now);
        frame.recycle();
    }

    fn cinema_upload(&mut self, frame: &Frame, now: f64) {
        let started = std::time::Instant::now();
        let (gpu, renderer) = self.player.parts_mut();
        let Some(texture) = renderer
            .cinema
            .video_texture(&gpu.device, frame.width, frame.height)
        else {
            return;
        };
        gpu.queue.write_texture(
            texture.as_image_copy(),
            &frame.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(frame.width * 4),
                rows_per_image: Some(frame.height),
            },
            wgpu::Extent3d {
                width: frame.width,
                height: frame.height,
                depth_or_array_layers: 1,
            },
        );
        self.player.set_cinema_video_ready(true);
        self.cinema.framed = true;
        self.cinema.copies += 1;
        self.cinema.copy_ms += started.elapsed().as_secs_f64() * 1000.0;
        if self.cinema.first_frame_ms.is_none() {
            let ms = now - self.cinema.stream_at;
            self.cinema.first_frame_ms = Some(ms);
            self.event(
                "cinemaFirstFrame",
                json!({"msSinceTheVideoWasAsked": (ms * 10.0).round() / 10.0, "ts": frame.ts}),
            );
        }
    }

    /// The streamed download's end, logged as the requests are.
    fn cinema_log_download(&mut self) {
        if self.cinema.stream_logged {
            return;
        }
        let Some((from, status, ms, bytes)) = self.cinema.video.as_ref().and_then(|v| v.downloaded)
        else {
            return;
        };
        self.cinema.stream_logged = true;
        let url = self.cinema.stream_url.clone().unwrap_or_default();
        println!(
            "{}",
            json!({"event": "request", "url": url, "from": from, "status": status, "ms": (ms * 10.0).round() / 10.0, "bytes": bytes, "error": null, "streamed": true})
        );
    }

    fn cinema_frame_input(
        &mut self,
        config: &Json,
        t: f64,
        playing: bool,
        waiting: bool,
    ) -> FrameIn {
        let youtube = self.cinema.youtube.is_some();
        let user_ms = self.cinema_user_offset();
        let speed = self.audio.clock.speed;
        let now = self.cinema_clock();
        let exact = self.opts.render;
        let previous_target = self.cinema.previous_target.unwrap_or(0.0);
        let (duration, aspect, element) = match self.cinema.video.as_mut() {
            Some(video) => (
                c::duration_of(config, video.duration, false),
                video.aspect(),
                if exact {
                    // at the target already: the rules ask for no seek, and the screen fades in as it plays
                    c::Element {
                        youtube,
                        ready: video.ready,
                        playing,
                        buffered: true,
                        preload_auto: true,
                        time: previous_target,
                        ..c::Element::default()
                    }
                } else {
                    super::cinema_element(video, youtube)
                },
            ),
            None => (
                c::duration_of(config, 0.0, true),
                None,
                c::Element::default(),
            ),
        };
        let still = self.cinema_still_input();
        let still_ready = self.cinema.still_aspect.is_some()
            && self.cinema.still_aspect == self.cinema.sync.as_ref().and_then(|s| s.aspect)
            && self.player.cinema_still_ready();
        FrameIn {
            time: t,
            playing,
            speed,
            now,
            broken: waiting,
            aspect,
            still,
            still_ready,
            framed: self.cinema.framed && !waiting,
            duration,
            user_ms,
            element,
        }
    }

    fn cinema_act(&mut self, acts: &[Act]) {
        let Some(video) = self.cinema.video.as_mut() else {
            return;
        };
        for act in acts {
            match act {
                Act::Play => video.play(),
                Act::Pause => video.pause(),
                Act::Seek(time) => {
                    video.seek(*time);
                    self.cinema.seeks += 1;
                }
                Act::Rate(rate) => video.rate(*rate),
                Act::PreloadAuto => {}
            }
        }
    }

    fn cinema_place_screen(&mut self, config: &Json, aspect: f64) {
        self.cinema.screen_aspect = Some(aspect);
        let settings = &self.settings;
        let roundness = settings.num(keys::CINEMA_CORNER_ROUNDNESS);
        let options = ScreenOptions {
            curved: settings.get(keys::CINEMA_CURVED_SCREEN) != Some(&Json::Bool(false)),
            transparent: settings.get(keys::CINEMA_TRANSPARENCY) != Some(&Json::Bool(false)),
            roundness: if roundness.is_finite() {
                roundness.clamp(0.0, 100.0) / 100.0
            } else {
                0.0
            },
        };
        let screen = c::screen_of(
            config,
            &self.cinema.place_scene,
            aspect,
            c::color_correction(config).as_ref(),
            options,
        );
        if let Err(e) = self.player.set_cinema_screen(&screen.stringify()) {
            eprintln!("cinema screen: {}", e.0);
        }
        self.event("cinema", json!({"screen": aspect}));
    }

    fn cinema_show(&mut self, out: &FrameOut, still_ready: bool) {
        if out.want_still && !still_ready {
            self.cinema_still_upload();
        }
        if out.still_shown != self.cinema.still_shown {
            self.cinema.still_shown = out.still_shown;
            self.player.set_cinema_still_shown(out.still_shown);
            self.event("cinemaStill", json!({"shown": out.still_shown}));
        }
        if out.brightness != self.cinema.brightness {
            self.cinema.brightness = out.brightness;
            self.player.set_cinema_brightness(out.brightness as f32);
        }
    }

    /// A target jump (a seek) is timed until the shown frame is within 0.5 s of it.
    fn cinema_time_seek(&mut self, now: f64, target: f64) {
        if self
            .cinema
            .previous_target
            .is_some_and(|previous| (target - previous).abs() > 2.0)
        {
            self.cinema.seek_landing = Some((now, target));
        }
        self.cinema.previous_target = Some(target);
        let Some((since, from)) = self.cinema.seek_landing else {
            return;
        };
        if self
            .cinema
            .video
            .as_ref()
            .and_then(|v| v.last_frame())
            .is_some_and(|ts| (ts - target).abs() < 0.5)
        {
            self.cinema.seek_landing = None;
            self.event(
                "cinemaLanded",
                json!({"ms": ((now - since) * 10.0).round() / 10.0, "target": from}),
            );
        }
    }
}
