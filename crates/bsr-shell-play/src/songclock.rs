//! web/song.js's clock and voice rules over an abstract audio clock, with song.js's arithmetic in its order. The mixer
//! plays what [`Command`]s say and reports its clock and stalls.
//! - `ctx` (s): the context clock (the mixer's rendered frames; it stops while suspended); `now` (s): the frame clock.
//! - The page's media element (pitch kept, from the pitch compensation threshold up) is [`Voice::Stretched`], its
//!   decoded copy (resampled) [`Voice::Resampled`]. Both read the decoded PCM natively, so both are clocked as song.js
//!   clocks the copy: started BUFFER_START_AHEAD ahead on the context clock (a late start skips ahead by its lateness);
//!   a stalled voice holds the clock at its stall position.
//! - The element's sync, lags and browser paths are not needed: the native voice is exact by construction.

/// Between context clock updates the frame time carries the clock at most this far.
pub const MAX_CLOCK_LEAD: f64 = 0.1;
/// A copy voice starts this far ahead on the context clock.
pub const BUFFER_START_AHEAD: f64 = 0.04;
/// pitchCompensationTreshold's default.
pub const DEFAULT_THRESHOLD: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    /// Time-stretched at max(speed, threshold), the pitch kept.
    Stretched,
    /// Resampled at the speed.
    Resampled,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// A new voice replaces any playing one: from song position `offset` at context time `when`, at `rate` (the
    /// stretched voice: max(rate, threshold)).
    Start { voice: Voice, when: f64, offset: f64, rate: f64 },
    Stop,
    /// The voice plays at this rate from now.
    Rate(f64),
    /// The clock and every sound stop until Resume.
    Suspend,
    Resume,
}

#[derive(Clone, Debug)]
pub struct SongClock {
    pub speed: f64,
    pub pitch_enabled: bool,
    pub threshold: f64,
    pub playing: bool,
    /// No song at all: the clock runs on `now`.
    pub silent: bool,
    /// The decoded copy has PCM; before it, the clock runs on `now`.
    pub copy_ready: bool,
    /// The stretched voice can play (natively always once there is PCM).
    pub media: bool,
    /// Seconds, when known.
    pub duration: f64,
    /// Voices started so far: hitsounds.js re-plans when the voice changes.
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
    /// Where the voice ran past the decoded part; None while it plays.
    stalled_at: Option<f64>,
    /// A stalled voice resumed: (song position, context time), taken by the next reading.
    resume: Option<(f64, f64)>,
    commands: Vec<Command>,
}

impl Default for SongClock {
    fn default() -> SongClock {
        SongClock::new()
    }
}

/// For JS `x || y` on a number that may be null.
fn truthy(v: Option<f64>) -> Option<f64> {
    v.filter(|x| *x != 0.0 && !x.is_nan())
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

    /// The voice playing, or kept while paused.
    pub fn voice(&self) -> Option<Voice> {
        self.source
    }

    pub fn suspended(&self) -> bool {
        self.suspended
    }

    pub fn pending_seek(&self) -> Option<f64> {
        self.pending_seek
    }

    /// A new song, nothing playing; `silent`: no song at all.
    pub fn release(&mut self, silent: bool) {
        if self.source.is_some() {
            self.commands.push(Command::Stop);
        }
        let was_suspended = self.suspended;
        let (speed, pitch, threshold, serial) = (self.speed, self.pitch_enabled, self.threshold, self.voice_serial);
        let commands = std::mem::take(&mut self.commands);
        *self = SongClock::new();
        self.voice_serial = serial;
        self.speed = speed;
        self.pitch_enabled = pitch;
        self.threshold = threshold;
        self.silent = silent;
        self.commands = commands;
        self.suspended = was_suspended;
        // The next song starts on a running context.
        if was_suspended {
            self.resume_context();
        }
    }

    /// The mixer's voice ran past the decoded part at `stalled_at`, or plays again from (position, ctx) `resumed`.
    pub fn set_stall(&mut self, stalled_at: Option<f64>, resumed: Option<(f64, f64)>) {
        self.stalled_at = stalled_at;
        if resumed.is_some() {
            self.resume = resumed;
        }
    }

    pub fn stalled(&self) -> bool {
        self.source.is_some() && self.stalled_at.is_some()
    }

    pub fn is_media_source(&self) -> bool {
        self.source == Some(Voice::Stretched)
    }

    /// The resampled copy: below the threshold or with pitch compensation off.
    pub fn wants_buffer_source(&self) -> bool {
        !self.pitch_enabled || self.speed < self.threshold
    }

    /// The voice the current speed and settings pick; None: nothing decoded yet.
    fn activate_source(&self) -> Option<Voice> {
        if !self.copy_ready {
            return None;
        }
        if self.wants_buffer_source() || !self.media {
            return Some(Voice::Resampled);
        }
        Some(Voice::Stretched)
    }

    /// activate_source's pick without its side effects; true: the stretched voice.
    pub fn picks_media(&self) -> bool {
        if self.wants_buffer_source() && self.copy_ready {
            return false;
        }
        self.media
    }

    fn start_voice(&mut self, voice: Voice, when: f64, offset: f64) {
        let rate = self.speed;
        // A stall belongs to its voice.
        self.stalled_at = None;
        self.resume = None;
        // The page's copy is a new node per start; its element keeps one node across starts.
        if voice == Voice::Resampled || self.last_voice != Some(Voice::Stretched) {
            self.voice_serial += 1;
        }
        self.last_voice = Some(voice);
        self.commands.push(Command::Start { voice, when, offset, rate });
    }

    fn stop_voice(&mut self) {
        if self.source.is_some() {
            self.commands.push(Command::Stop);
        }
    }

    /// Plays from song time `time`.
    pub fn start(&mut self, time: f64, ctx: f64, now: f64) {
        self.stop_voice();
        self.source = None;
        if self.suspended {
            self.resume_context();
        }
        self.playing = true;
        self.pending_seek = None;
        self.source = if self.silent { None } else { self.activate_source() };
        let Some(voice) = self.source else {
            // No song or nothing decoded yet: the clock runs on `now`.
            self.silent_start = now - time / self.speed.max(0.01);
            self.held_time = time;
            self.song_start_time = None;
            return;
        };
        // The stretched voice starts at once, as the element: the mixer skips ahead by its lateness.
        let start_at = ctx + if voice == Voice::Stretched { 0.0 } else { BUFFER_START_AHEAD };
        self.song_start_time = Some((start_at * self.speed - time) / (if self.speed > 0.01 { self.speed } else { 0.01 }));
        self.start_voice(voice, start_at, time);
        self.last_current_time = Some(if self.speed > 0.01 { 0.0 } else { time });
        self.last_context_time = None;
        self.last_frame_now = None;
    }

    /// The context suspends; the song time stops with it.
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

    /// The voice plays on; a seek while paused or a voice the speed changed starts anew.
    pub fn resume(&mut self, ctx: f64, now: f64) {
        if self.playing {
            return;
        }
        if self.pending_seek.is_some() || self.source.is_none() {
            let t = self.pending_seek.unwrap_or(self.held_time);
            self.start(t, ctx, now);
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

    /// A change re-picks the voice at once.
    pub fn set_pitch_compensation(&mut self, enabled: bool, threshold: f64, ctx: f64, now: f64) {
        self.pitch_enabled = enabled;
        self.threshold = if threshold.is_finite() && threshold > 0.0 { threshold } else { DEFAULT_THRESHOLD };
        let speed = self.speed;
        self.set_speed(speed, ctx, now);
    }

    pub fn set_speed(&mut self, rate: f64, ctx: f64, now: f64) {
        if !self.playing {
            // Paused: a new voice starts at the resume.
            let t = self.current_time(ctx, now);
            self.speed = rate;
            if self.source.is_some() {
                if self.picks_media() != self.is_media_source() {
                    if self.pending_seek.is_none() {
                        self.pending_seek = Some(t);
                    }
                } else {
                    self.commands.push(Command::Rate(rate));
                }
            }
            return;
        }
        if self.source.is_none() {
            let t = self.current_time(ctx, now);
            self.speed = rate;
            self.silent_start = now - t / rate.max(0.01);
            return;
        }
        // Brings the clock state to now.
        self.current_time(ctx, now);
        self.set_playback_rate(rate, ctx, now);
    }

    fn set_playback_rate(&mut self, rate: f64, ctx: f64, now: f64) {
        let rate_changed = rate != self.speed;
        if let Some(last_ctx) = truthy(self.last_context_time) {
            if ctx > last_ctx {
                // JS null + x = x.
                self.last_current_time = Some(self.last_current_time.unwrap_or(0.0) + (ctx - last_ctx) * self.speed);
                self.last_context_time = Some(ctx);
                self.last_frame_now = Some(now);
            }
        }
        self.speed = rate;
        let new_source = self.activate_source();
        if let Some(voice) = new_source.filter(|v| Some(*v) != self.source) {
            self.stop_voice();
            self.source = Some(voice);
            let start_at = ctx + if voice == Voice::Stretched { 0.0 } else { BUFFER_START_AHEAD };
            let position = (truthy(self.last_current_time).unwrap_or(0.0) + (start_at - ctx) * rate).max(0.0);
            self.start_voice(voice, start_at, position);
        } else if rate_changed {
            self.commands.push(Command::Rate(rate));
        }
    }

    /// song.js getCurrentTime; the scene adds soundDelay.
    pub fn current_time(&mut self, ctx: f64, now: f64) -> f64 {
        if !self.playing {
            if let Some(t) = self.pending_seek {
                return t;
            }
        }
        if self.source.is_none() {
            if !self.playing {
                return self.held_time;
            }
            return ((now - self.silent_start) * self.speed).max(0.0);
        }
        let Some(song_start) = self.song_start_time else { return self.held_time };
        let last_current_time = self.last_current_time;
        let mut current = ctx;
        let frame_delta = self.last_frame_now.map_or(0.0, |f| (now - f).max(0.0));
        let clock_moving = self.is_clock_moving(current);
        // The context clock moves in render quanta: between its updates the frame time carries it on.
        if let Some(last_ctx) = truthy(self.last_context_time) {
            if current - last_ctx < 1e-6 {
                current = (last_ctx + if clock_moving { frame_delta } else { 0.0 }).min(current + MAX_CLOCK_LEAD);
            }
        }
        let mut new_current = match truthy(last_current_time) {
            // A start at speed <= 0.01 keeps its time with no context reading yet (JS x - null = x).
            Some(last) => last + (current - self.last_context_time.unwrap_or(0.0)) * self.speed,
            None => (current - song_start) * self.speed,
        };
        if let Some(position) = self.stream_position(current) {
            new_current = position;
            self.song_start_time = Some(current - new_current / (if self.speed > 0.01 { self.speed } else { 0.01 }));
        }
        self.last_current_time = Some(new_current);
        self.last_context_time = Some(current);
        self.last_frame_now = Some(now);
        new_current.max(0.0)
    }

    /// The clock runs ahead of the context only once it moved while playing.
    fn is_clock_moving(&mut self, time: f64) -> bool {
        if !self.playing || self.suspended {
            self.still_clock_time = Some(time);
        } else if self.still_clock_time != Some(time) {
            self.still_clock_time = None;
        }
        self.still_clock_time.is_none()
    }

    /// A stalled voice holds the song time at its stall position; a resumed one restarts it from where it resumed.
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

    /// The context time the music reaches song time `t` at (the hit sounds start there); None while the clock does not
    /// run on the context: paused, no voice or reading yet, stalled, speeds <= 0.01.
    pub fn context_time_at(&self, t: f64) -> Option<f64> {
        if !self.playing || self.source.is_none() || self.song_start_time.is_none() || !(self.speed > 0.01) {
            return None;
        }
        let last_ctx = self.last_context_time?;
        if self.stalled_at.is_some() {
            return None;
        }
        let advance = t - self.last_current_time.unwrap_or(0.0);
        Some(last_ctx + advance / self.speed)
    }
}
