//! `ctx`: the mixer's clock (stopped while suspended); `now`: the frame clock. Float ops keep the JS order.

pub const MAX_CLOCK_LEAD: f64 = 0.1;
const BUFFER_START_AHEAD: f64 = 0.04;
const DEFAULT_THRESHOLD: f64 = 0.1;
const MIN_SPEED: f64 = 0.01;
const SAME_READING: f64 = 1e-6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    /// Pitch kept, at max(rate, threshold).
    Stretched,
    Resampled,
}

impl Voice {
    fn start_at(self, ctx: f64) -> f64 {
        // As the element: starts at once, the mixer skipping ahead by its lateness.
        ctx + if self == Voice::Stretched {
            0.0
        } else {
            BUFFER_START_AHEAD
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Start {
        voice: Voice,
        when: f64,
        offset: f64,
        rate: f64,
    },
    Stop,
    Rate(f64),
    Suspend,
    Resume,
}

#[derive(Clone, Debug)]
pub struct SongClock {
    pub speed: f64,
    pitch_enabled: bool,
    pub threshold: f64,
    pub playing: bool,
    silent: bool,
    pub copy_ready: bool,
    pub media: bool,
    pub duration: f64,
    pub voice_serial: u64,
    last_voice: Option<Voice>,
    source: Option<Voice>,
    suspended: bool,
    silent_start: f64,
    held_time: f64,
    pending_seek: Option<f64>,
    song_start_time: Option<f64>,
    last_current_time: Option<f64>,
    last_context_time: Option<f64>,
    last_frame_now: Option<f64>,
    still_clock_time: Option<f64>,
    stalled_at: Option<f64>,
    resume: Option<(f64, f64)>,
    commands: Vec<Command>,
}

impl Default for SongClock {
    fn default() -> SongClock {
        SongClock::new()
    }
}

/// JS `x || ...` on a nullable number: 0 and NaN are falsy.
fn truthy(value: Option<f64>) -> Option<f64> {
    value.filter(|x| *x != 0.0 && !x.is_nan())
}

impl SongClock {
    pub fn new() -> SongClock {
        SongClock {
            speed: 1.0,
            pitch_enabled: true,
            threshold: DEFAULT_THRESHOLD,
            playing: false,
            silent: false,
            copy_ready: false,
            media: true,
            duration: 0.0,
            voice_serial: 0,
            last_voice: None,
            source: None,
            suspended: false,
            silent_start: 0.0,
            held_time: 0.0,
            pending_seek: None,
            song_start_time: None,
            last_current_time: None,
            last_context_time: None,
            last_frame_now: None,
            still_clock_time: None,
            stalled_at: None,
            resume: None,
            commands: Vec::new(),
        }
    }

    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    pub fn voice(&self) -> Option<Voice> {
        self.source
    }

    pub fn pending_seek(&self) -> Option<f64> {
        self.pending_seek
    }

    /// `silent`: no song at all, the clock runs on `now`.
    pub fn release(&mut self, silent: bool) {
        if self.source.is_some() {
            self.commands.push(Command::Stop);
        }
        let suspended = self.suspended;
        *self = SongClock {
            speed: self.speed,
            pitch_enabled: self.pitch_enabled,
            threshold: self.threshold,
            silent,
            voice_serial: self.voice_serial,
            suspended,
            commands: std::mem::take(&mut self.commands),
            ..SongClock::new()
        };
        if suspended {
            self.resume_context();
        }
    }

    /// `resumed`: (song position, context time).
    pub fn set_stall(&mut self, stalled_at: Option<f64>, resumed: Option<(f64, f64)>) {
        self.stalled_at = stalled_at;
        if resumed.is_some() {
            self.resume = resumed;
        }
    }

    pub fn is_media_source(&self) -> bool {
        self.source == Some(Voice::Stretched)
    }

    pub fn wants_buffer_source(&self) -> bool {
        !self.pitch_enabled || self.speed < self.threshold
    }

    fn activate_source(&self) -> Option<Voice> {
        if !self.copy_ready {
            return None;
        }
        if self.wants_buffer_source() || !self.media {
            return Some(Voice::Resampled);
        }
        Some(Voice::Stretched)
    }

    pub fn picks_media(&self) -> bool {
        if self.wants_buffer_source() && self.copy_ready {
            return false;
        }
        self.media
    }

    fn start_voice(&mut self, voice: Voice, when: f64, offset: f64) {
        let rate = self.speed;
        self.stalled_at = None;
        self.resume = None;
        // The copy is a new node per start; the element keeps one node across starts.
        if voice == Voice::Resampled || self.last_voice != Some(Voice::Stretched) {
            self.voice_serial += 1;
        }
        self.last_voice = Some(voice);
        self.commands.push(Command::Start {
            voice,
            when,
            offset,
            rate,
        });
    }

    fn stop_voice(&mut self) {
        if self.source.is_some() {
            self.commands.push(Command::Stop);
        }
    }

    pub fn start(&mut self, time: f64, ctx: f64, now: f64) {
        self.stop_voice();
        self.source = None;
        if self.suspended {
            self.resume_context();
        }
        self.playing = true;
        self.pending_seek = None;
        self.source = if self.silent {
            None
        } else {
            self.activate_source()
        };
        let Some(voice) = self.source else {
            self.silent_start = now - time / self.speed.max(MIN_SPEED);
            self.held_time = time;
            self.song_start_time = None;
            return;
        };
        let start_at = voice.start_at(ctx);
        let speed = if self.speed > MIN_SPEED {
            self.speed
        } else {
            MIN_SPEED
        };
        self.song_start_time = Some((start_at * self.speed - time) / speed);
        self.start_voice(voice, start_at, time);
        self.last_current_time = Some(if self.speed > MIN_SPEED { 0.0 } else { time });
        self.last_context_time = None;
        self.last_frame_now = None;
    }

    pub fn pause(&mut self, ctx: f64, now: f64) {
        if !self.playing {
            return;
        }
        if self.source.is_none() {
            self.held_time = self.current_time(ctx, now);
            self.playing = false;
            return;
        }
        self.suspend_context();
        self.playing = false;
    }

    pub fn resume(&mut self, ctx: f64, now: f64) {
        if self.playing {
            return;
        }
        if self.pending_seek.is_some() || self.source.is_none() {
            let time = self.pending_seek.unwrap_or(self.held_time);
            self.start(time, ctx, now);
            return;
        }
        self.resume_context();
        self.playing = true;
    }

    pub fn seek(&mut self, time: f64, ctx: f64, now: f64) {
        let time = time.max(0.0);
        if self.playing {
            self.start(time, ctx, now);
        } else {
            self.pending_seek = Some(time);
            self.held_time = time;
        }
    }

    fn suspend_context(&mut self) {
        self.suspended = true;
        self.commands.push(Command::Suspend);
    }

    fn resume_context(&mut self) {
        self.suspended = false;
        self.commands.push(Command::Resume);
    }

    pub fn set_pitch_compensation(&mut self, enabled: bool, threshold: f64, ctx: f64, now: f64) {
        self.pitch_enabled = enabled;
        self.threshold = if threshold.is_finite() && threshold > 0.0 {
            threshold
        } else {
            DEFAULT_THRESHOLD
        };
        let speed = self.speed;
        self.set_speed(speed, ctx, now);
    }

    pub fn set_speed(&mut self, rate: f64, ctx: f64, now: f64) {
        if !self.playing {
            // Paused: the pending seek makes resume start the newly picked voice.
            let time = self.current_time(ctx, now);
            self.speed = rate;
            if self.source.is_some() {
                if self.picks_media() != self.is_media_source() {
                    if self.pending_seek.is_none() {
                        self.pending_seek = Some(time);
                    }
                } else {
                    self.commands.push(Command::Rate(rate));
                }
            }
            return;
        }
        if self.source.is_none() {
            let time = self.current_time(ctx, now);
            self.speed = rate;
            self.silent_start = now - time / rate.max(MIN_SPEED);
            return;
        }
        // Called for its side effect: brings the clock state to now.
        self.current_time(ctx, now);
        self.set_playback_rate(rate, ctx, now);
    }

    fn set_playback_rate(&mut self, rate: f64, ctx: f64, now: f64) {
        let rate_changed = rate != self.speed;
        if let Some(last_ctx) = truthy(self.last_context_time) {
            if ctx > last_ctx {
                // JS null + x = x.
                self.last_current_time =
                    Some(self.last_current_time.unwrap_or(0.0) + (ctx - last_ctx) * self.speed);
                self.last_context_time = Some(ctx);
                self.last_frame_now = Some(now);
            }
        }
        self.speed = rate;
        let new_source = self.activate_source();
        if let Some(voice) = new_source.filter(|voice| Some(*voice) != self.source) {
            self.stop_voice();
            self.source = Some(voice);
            let start_at = voice.start_at(ctx);
            let position =
                (truthy(self.last_current_time).unwrap_or(0.0) + (start_at - ctx) * rate).max(0.0);
            self.start_voice(voice, start_at, position);
        } else if rate_changed {
            self.commands.push(Command::Rate(rate));
        }
    }

    pub fn current_time(&mut self, ctx: f64, now: f64) -> f64 {
        if !self.playing {
            if let Some(time) = self.pending_seek {
                return time;
            }
        }
        if self.source.is_none() {
            if !self.playing {
                return self.held_time;
            }
            return ((now - self.silent_start) * self.speed).max(0.0);
        }
        let Some(song_start) = self.song_start_time else {
            return self.held_time;
        };
        let last_current_time = self.last_current_time;
        let mut current = ctx;
        let frame_delta = self
            .last_frame_now
            .map_or(0.0, |last_now| (now - last_now).max(0.0));
        let clock_moving = self.is_clock_moving(current);
        // The context clock moves in render quanta; between updates the frame time carries it on.
        if let Some(last_ctx) = truthy(self.last_context_time) {
            if current - last_ctx < SAME_READING {
                current = (last_ctx + if clock_moving { frame_delta } else { 0.0 })
                    .min(current + MAX_CLOCK_LEAD);
            }
        }
        let mut new_current = match truthy(last_current_time) {
            // JS x - null = x: a start at speed <= 0.01 keeps its time before any context reading.
            Some(last) => last + (current - self.last_context_time.unwrap_or(0.0)) * self.speed,
            None => (current - song_start) * self.speed,
        };
        if let Some(position) = self.stream_position(current) {
            new_current = position;
            let speed = if self.speed > MIN_SPEED {
                self.speed
            } else {
                MIN_SPEED
            };
            self.song_start_time = Some(current - new_current / speed);
        }
        self.last_current_time = Some(new_current);
        self.last_context_time = Some(current);
        self.last_frame_now = Some(now);
        new_current.max(0.0)
    }

    fn is_clock_moving(&mut self, time: f64) -> bool {
        if !self.playing || self.suspended {
            self.still_clock_time = Some(time);
        } else if self.still_clock_time != Some(time) {
            self.still_clock_time = None;
        }
        self.still_clock_time.is_none()
    }

    fn stream_position(&mut self, ctx: f64) -> Option<f64> {
        if !self.playing || self.source.is_none() {
            return None;
        }
        if let Some(at) = self.stalled_at {
            return Some(at);
        }
        let (position, time) = self.resume.take()?;
        Some(position + (ctx - time).max(0.0) * self.speed)
    }

    pub fn context_time_at(&self, time: f64) -> Option<f64> {
        if !self.playing
            || self.source.is_none()
            || self.song_start_time.is_none()
            || !(self.speed > MIN_SPEED)
        {
            return None;
        }
        let last_ctx = self.last_context_time?;
        if self.stalled_at.is_some() {
            return None;
        }
        let advance = time - self.last_current_time.unwrap_or(0.0);
        Some(last_ctx + advance / self.speed)
    }
}
