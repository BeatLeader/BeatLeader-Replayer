//! The system's media controls (now playing, play / pause, seek) fed with what changed each frame.

use std::sync::mpsc::{channel, Receiver};
use std::time::Instant;

pub(crate) use crate::platform::media_controls::{Command, State};
use crate::platform::MediaControls;

const TIMELINE_TICKS_PER_SECOND: f64 = 1e7;
/// A paused jump further than this is sent at once.
const PAUSED_JUMP_TICKS: i64 = 20_000_000;
/// While playing, the timeline is sent at most this often.
const TIMELINE_INTERVAL_SECONDS: f64 = 1.0;

#[derive(Clone, Copy, Default, PartialEq)]
struct TimelineKey {
    duration: i64,
    time: i64,
    playing: bool,
}

/// What the controls show of a track: its texts and its cover's identity.
#[derive(Clone, PartialEq)]
struct ShownTrack {
    title: String,
    artist: String,
    album: String,
    cover: usize,
}

impl ShownTrack {
    fn of(state: &State) -> ShownTrack {
        ShownTrack {
            title: state.title.clone(),
            artist: state.artist.clone(),
            album: state.album.clone(),
            cover: state
                .cover
                .as_ref()
                .map_or(0, |c| std::sync::Arc::as_ptr(c) as usize),
        }
    }
}

pub(crate) struct MediaSession {
    commands: Receiver<Command>,
    controls: Option<MediaControls>,
    shown_track: Option<ShownTrack>,
    shown_playing: Option<bool>,
    timeline_sent_at: Option<Instant>,
    timeline_sent: TimelineKey,
    pub(crate) available: bool,
}

impl MediaSession {
    pub(crate) fn new(window: &winit::window::Window, enabled: bool) -> MediaSession {
        let (sender, commands) = channel();
        let controls = if enabled {
            MediaControls::open(window, sender)
                .map_err(|e| eprintln!("media controls: {e}"))
                .ok()
        } else {
            None
        };
        MediaSession {
            commands,
            available: controls.is_some(),
            controls,
            shown_track: None,
            shown_playing: None,
            timeline_sent_at: None,
            timeline_sent: TimelineKey::default(),
        }
    }

    pub(crate) fn commands(&self) -> Vec<Command> {
        self.commands.try_iter().collect()
    }

    pub(crate) fn readback(&self) -> Option<serde_json::Value> {
        self.controls.as_ref()?.readback()
    }

    /// Sends what changed since the last frame and returns it; None: nothing loaded.
    pub(crate) fn update(&mut self, state: Option<&State>) -> Option<serde_json::Value> {
        let controls = self.controls.as_ref()?;
        let mut news = serde_json::Map::new();
        let Some(state) = state else {
            if self.shown_track.take().is_some() {
                controls.clear();
                news.insert("cleared".into(), true.into());
            }
            self.shown_playing = None;
            return (!news.is_empty()).then(|| news.into());
        };
        let track = ShownTrack::of(state);
        if self.shown_track.as_ref() != Some(&track) {
            self.shown_track = Some(track);
            match controls.show(state) {
                Ok(cover) => {
                    news.insert("title".into(), state.title.clone().into());
                    news.insert("artist".into(), state.artist.clone().into());
                    news.insert("album".into(), state.album.clone().into());
                    news.insert("cover".into(), cover.into());
                }
                Err(e) => eprintln!("media controls: {e}"),
            }
        }
        if self.shown_playing != Some(state.playing) {
            self.shown_playing = Some(state.playing);
            controls.set_playing(state.playing, state.speed);
            news.insert("playing".into(), state.playing.into());
        }
        let ticks = |seconds: f64| (seconds.max(0.0) * TIMELINE_TICKS_PER_SECOND) as i64;
        let key = TimelineKey {
            duration: ticks(state.duration),
            time: ticks(state.time),
            playing: state.playing,
        };
        let due = self
            .timeline_sent_at
            .is_none_or(|at| at.elapsed().as_secs_f64() >= TIMELINE_INTERVAL_SECONDS);
        let jumped =
            (key.time - self.timeline_sent.time).abs() > PAUSED_JUMP_TICKS && !state.playing;
        if state.duration > 0.0
            && (key.duration != self.timeline_sent.duration
                || key.playing != self.timeline_sent.playing
                || jumped
                || (state.playing && due))
        {
            self.timeline_sent = key;
            self.timeline_sent_at = Some(Instant::now());
            controls.set_timeline(state.time.clamp(0.0, state.duration), state.duration);
        }
        (!news.is_empty()).then(|| news.into())
    }
}
