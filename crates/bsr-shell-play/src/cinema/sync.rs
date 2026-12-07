use bsr_shell_core::json::Json;

use super::config::{clamp, end_of, finite_or, video_time};

/// CustomVideoPlayer.MAX_BRIGHTNESS.
const MAX_BRIGHTNESS: f64 = 0.92;
const FADE_IN: f64 = 0.4;
const FADE_OUT: f64 = 1.0;
const SEEK_ERROR: f64 = 0.25;
const JUMP: f64 = 0.3;
const SEEK_GAP: f64 = 1.5;
const QUICK_SEEK_GAP: f64 = 0.2;
const NUDGE_ON: f64 = 0.008;
const NUDGE_OFF: f64 = 0.004;
const NUDGE_MAX: f64 = 0.05;
const NUDGE_MIN: f64 = 0.002;
/// Until a lag is learned; the proxy measured 0.45-1.13 s to a decoded frame.
const FILE_SEEK_LAG: f64 = 0.05;
const PROXY_SEEK_LAG: f64 = 0.6;
const MAX_SEEK_LAG: f64 = 3.0;
const SEEK_LAG_SAMPLES: usize = 5;
const SEEK_CHECK_MS: f64 = 1500.0;
const REST_TOLERANCE: f64 = 0.05;
const PAUSED_TOLERANCE: f64 = 0.04;
/// A loaded, paused element starts within a frame of play().
const LEAD: f64 = 0.01;
const PRELOAD_AHEAD: f64 = 5.0;
const ASPECT_WAIT: f64 = 2000.0;
const DEFAULT_ASPECT: f64 = 16.0 / 9.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    pub youtube: bool,
    pub ready: bool,
    pub playing: bool,
    pub seeking: bool,
    pub ended: bool,
    /// readyState >= 3 (HAVE_FUTURE_DATA).
    pub buffered: bool,
    pub preload_auto: bool,
    pub time: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    PreloadAuto,
    Play,
    Pause,
    Seek(f64),
    Rate(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Still {
    Off,
    Loading,
    None,
    Image(f64),
}

#[derive(Clone, Debug)]
pub struct FrameIn {
    pub time: f64,
    pub playing: bool,
    pub speed: f64,
    pub now: f64,
    pub broken: bool,
    pub aspect: Option<f64>,
    pub still: Still,
    pub still_ready: bool,
    pub framed: bool,
    pub duration: f64,
    pub user_ms: f64,
    pub element: Element,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FrameOut {
    pub placed: Option<f64>,
    pub want_frames: bool,
    pub want_still: bool,
    pub still_shown: bool,
    pub brightness: f64,
    pub target: f64,
    pub acts: Vec<Act>,
}

#[derive(Clone, Debug, Default)]
pub struct VideoSync {
    started_at: f64,
    pub aspect: Option<f64>,
    fade: f64,
    seek_lag: Vec<f64>,
    last_seek: f64,
    check_seek: Option<(f64, f64)>,
    prev_target: Option<f64>,
    prev_wall: Option<f64>,
    prev_playing: bool,
    nudge: i32,
}

impl VideoSync {
    pub fn new(now: f64) -> VideoSync {
        VideoSync {
            started_at: now,
            last_seek: f64::NEG_INFINITY,
            ..Default::default()
        }
    }

    pub fn reopened(&mut self) {
        self.last_seek = f64::NEG_INFINITY;
        self.prev_target = None;
        self.check_seek = None;
    }

    /// The aspect a frame of `input` takes (None: it keeps its own).
    pub fn aspect_of(&self, input: &FrameIn) -> Option<f64> {
        if !input.broken && input.aspect.is_some() {
            return input.aspect;
        }
        let waited = input.broken || input.now - self.started_at > ASPECT_WAIT;
        if !waited {
            return None;
        }
        match input.still {
            Still::Image(aspect) => Some(aspect),
            Still::Loading => None,
            Still::Off | Still::None => Some(DEFAULT_ASPECT),
        }
    }

    pub fn frame(&mut self, config: &Json, youtube: bool, input: &FrameIn) -> FrameOut {
        let now = input.now;
        let mut placed = None;
        if let Some(aspect) = self.aspect_of(input) {
            if Some(aspect) != self.aspect {
                self.aspect = Some(aspect);
                placed = Some(aspect);
            }
        }
        let target = video_time(config, input.time, input.user_ms, input.duration);
        let end = end_of(config, input.duration);
        let visible = target >= 0.0 && target < end;
        let want_frames = visible && self.aspect.is_some();
        let framed = !input.broken && input.framed;
        let still_image = matches!(input.still, Still::Image(_));
        let want_still = !framed && self.aspect.is_some() && youtube && still_image;
        let still_shown = want_still && input.still_ready;
        let shows = visible && self.aspect.is_some() && (framed || still_shown);
        let dt = self
            .prev_wall
            .map_or(0.0, |prev_wall| (now - prev_wall) / 1000.0);
        if !shows {
            self.fade = 0.0;
        } else if input.playing && (still_shown || input.element.playing) {
            self.fade = (self.fade + dt / FADE_IN).min(1.0);
        } else if !input.playing && self.fade == 0.0 {
            self.fade = 1.0;
        }
        let fade_out = if end.is_finite() {
            clamp((end - target) / FADE_OUT, 0.0, 1.0)
        } else {
            1.0
        };
        let brightness = if shows {
            MAX_BRIGHTNESS * self.fade * fade_out
        } else {
            0.0
        };
        let acts = if input.broken {
            Vec::new()
        } else {
            self.drive(config, input, target, visible, end)
        };
        self.prev_wall = Some(now);
        FrameOut {
            placed,
            want_frames,
            want_still,
            still_shown,
            brightness,
            target,
            acts,
        }
    }

    fn drive(
        &mut self,
        config: &Json,
        input: &FrameIn,
        target: f64,
        visible: bool,
        end: f64,
    ) -> Vec<Act> {
        let element = &input.element;
        let (playing, now) = (input.playing, input.now);
        let mut acts = Vec::new();
        if target > -PRELOAD_AHEAD && target < end && !element.preload_auto {
            acts.push(Act::PreloadAuto);
        }
        if !element.ready {
            return acts;
        }
        let base = finite_or(config.get("playbackSpeed"), 1.0) * input.speed;
        let jumped = match (self.prev_target, self.prev_wall) {
            (Some(prev_target), Some(prev_wall)) => {
                let moving = if self.prev_playing { 1.0 } else { 0.0 };
                (target - prev_target - (now - prev_wall) / 1000.0 * base * moving).abs() > JUMP
            }
            _ => false,
        };
        self.prev_target = Some(target);
        self.prev_playing = playing;
        if !visible {
            if target < 0.0 && target > -LEAD && playing {
                acts.push(Act::Rate(base));
                acts.push(Act::Play);
                return acts;
            }
            if target >= 0.0 && element.ended {
                return acts;
            }
            acts.push(Act::Pause);
            let rest = if target < 0.0 { 0.0 } else { target.min(end) };
            if !element.seeking && (element.time - rest).abs() > REST_TOLERANCE {
                acts.push(Act::Seek(rest));
            }
            return acts;
        }
        if !playing {
            acts.push(Act::Pause);
            if (element.time - target).abs() > PAUSED_TOLERANCE || jumped {
                acts.push(Act::Seek(target));
            }
            return acts;
        }
        let ended = element.ended;
        if !ended {
            acts.push(Act::Play);
        }
        if element.seeking {
            return acts;
        }
        let error = element.time - target;
        if let Some((check_at, lag)) = self.check_seek {
            if now >= check_at && !jumped {
                if element.playing && element.buffered {
                    self.seek_lag
                        .push(clamp(lag - error / base.max(0.05), 0.0, MAX_SEEK_LAG));
                    if self.seek_lag.len() > SEEK_LAG_SAMPLES {
                        self.seek_lag.remove(0);
                    }
                }
                self.check_seek = None;
            }
        }
        let seek_gap = if jumped || ended {
            QUICK_SEEK_GAP
        } else {
            SEEK_GAP
        };
        if (error.abs() > SEEK_ERROR || jumped || ended) && now / 1000.0 - self.last_seek > seek_gap
        {
            let lag = clamp(self.median_seek_lag(element.youtube), 0.0, MAX_SEEK_LAG);
            acts.push(Act::Seek(target + lag * base));
            self.last_seek = now / 1000.0;
            self.check_seek = Some((now + SEEK_CHECK_MS, lag));
            acts.push(Act::Rate(base));
            return acts;
        }
        if error.abs() > NUDGE_ON {
            self.nudge = if error > 0.0 { -1 } else { 1 };
        } else if error.abs() < NUDGE_OFF {
            self.nudge = 0;
        }
        let step = clamp(error.abs(), NUDGE_MIN, NUDGE_MAX) * base.max(0.25);
        acts.push(Act::Rate(
            base * (1.0 + (f64::from(self.nudge) * step) / base.max(0.25)),
        ));
        acts
    }

    fn median_seek_lag(&self, youtube: bool) -> f64 {
        if self.seek_lag.is_empty() {
            return if youtube {
                PROXY_SEEK_LAG
            } else {
                FILE_SEEK_LAG
            };
        }
        let mut lags = self.seek_lag.clone();
        lags.sort_by(f64::total_cmp);
        lags[lags.len() >> 1]
    }
}
