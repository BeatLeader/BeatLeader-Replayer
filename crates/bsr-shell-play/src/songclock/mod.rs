//! The song's clock: the start / seek / rate state machine over its two voices, the song time on the mixer's clock and
//! back (site/src/app/song.ts through crates/bsr-web, crates/bsr-app's audio). `ctx`: the mixer's clock (stopped while
//! suspended); `now`: the frame clock (s). Float ops keep song.js's order. On the page the stretched voice is the song's
//! `<audio>` element ([`SongClock::for_page`], its part in page.rs): song.ts gives the element's and the context's
//! state before each call ([`SongClock::observe`]) and runs the [`Command::Page`] commands.

mod page;

use self::page::{is_whole, Page};
pub use self::page::{Browser, CheckFailure, CheckRecord, Element, Measured, Observed, Quirks};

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
    Page(PageCommand),
}

/// The page's: its `<audio>` element and the copy's nodes.
#[derive(Clone, Debug, PartialEq)]
pub enum PageCommand {
    /// The copy's AudioBufferSourceNode gives way to a new one at `when` (Chrome interpolates a fractional read position
    /// left by another rate on every sample: a low-pass until the next start).
    Renew {
        when: f64,
        offset: f64,
        rate: f64,
    },
    /// The element seeks to `t` (song.ts may reload it first).
    Seek(f64),
    /// The element's currentTime is set to `t`.
    SetTime(f64),
    /// The element's playbackRate.
    Rate(f64),
    Play,
    PlayIfPaused,
    Pause,
    /// The element is at `position` where the song is at `expected`: it is sent there (a Seek follows).
    Recovered {
        position: f64,
        expected: f64,
    },
    /// The copy is wanted but not ready: [`SongClock::copy_settled`] once its decode settled.
    AwaitCopy,
    /// A capture of `length` samples of what Web Audio receives from the element: [`SongClock::check_window`].
    Check {
        length: u32,
    },
    /// The media session's position.
    Session {
        position: f64,
    },
    /// The copy decodes from `t` first.
    Want(f64),
}

#[derive(Clone, Debug)]
pub struct SongClock {
    pub speed: f64,
    pitch_enabled: bool,
    pub threshold: f64,
    pub playing: bool,
    silent: bool,
    /// The resampled voice can start.
    pub copy_ready: bool,
    /// The stretched voice can start.
    pub media_ready: bool,
    pub duration: f64,
    pub voice_serial: u64,
    last_voice: Option<Voice>,
    source: Option<Voice>,
    suspended: bool,
    /// Suspended at speed 0 (Quirks::zero_rate_suspends).
    zeroed: bool,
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
    page: Option<Box<Page>>,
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
            media_ready: false,
            duration: 0.0,
            voice_serial: 0,
            last_voice: None,
            source: None,
            suspended: false,
            zeroed: false,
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
            page: None,
        }
    }

    /// The page's clock: the stretched voice is the song's `<audio>` element, with `quirks`.
    pub fn for_page(quirks: Quirks, now: f64) -> SongClock {
        let mut clock = SongClock {
            page: Some(Box::new(Page::new(quirks))),
            ..SongClock::new()
        };
        clock.reset_media_sync(now);
        clock
    }

    /// The page: what it reads at this call, for the calls until the next.
    pub fn observe(&mut self, observed: Observed) {
        if let Some(page) = &mut self.page {
            self.media_ready = observed.media_ready;
            self.duration = observed.duration;
            page.observed = observed;
        }
    }

    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    pub fn has_commands(&self) -> bool {
        !self.commands.is_empty()
    }

    pub fn voice(&self) -> Option<Voice> {
        self.source
    }

    pub fn pending_seek(&self) -> Option<f64> {
        self.pending_seek
    }

    /// `silent`: no song at all, the clock runs on `now`. The page keeps what it learned of its element.
    pub fn release(&mut self, silent: bool, now: f64) {
        if self.source.is_some() {
            self.commands.push(Command::Stop);
        }
        let suspended = self.suspended;
        let mut page = self.page.take();
        if let Some(page) = &mut page {
            page.release();
        }
        *self = SongClock {
            speed: self.speed,
            pitch_enabled: self.pitch_enabled,
            threshold: self.threshold,
            silent,
            voice_serial: self.voice_serial,
            suspended,
            zeroed: self.zeroed,
            still_clock_time: self.still_clock_time,
            commands: std::mem::take(&mut self.commands),
            page,
            ..SongClock::new()
        };
        self.reset_media_sync(now);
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

    /// The page's element plays the song.
    fn media_voice(&self) -> bool {
        self.page.is_some() && self.is_media_source()
    }

    fn context_running(&self) -> bool {
        self.page
            .as_ref()
            .map_or(!self.suspended, |page| page.observed.context_running)
    }

    fn speed_floor(&self) -> f64 {
        if self.speed > MIN_SPEED {
            self.speed
        } else {
            MIN_SPEED
        }
    }

    /// The element's playbackRate: the speed, at least the threshold.
    pub fn element_rate(&self) -> f64 {
        self.speed.max(self.threshold)
    }

    /// The element plays the song first (the copy only below the threshold).
    pub fn media_first(&self) -> bool {
        self.pitch_enabled && self.speed >= self.threshold
    }

    pub fn wants_buffer_source(&self) -> bool {
        let Some(page) = &self.page else {
            return !self.pitch_enabled || self.speed < self.threshold;
        };
        let buffer_source = page.observed.copy_only || !self.pitch_enabled;
        let can_use_buffer = if self.duration > 0.0 {
            self.duration <= self.copy_limit(!buffer_source)
        } else {
            true
        };
        // Back at 1x the copy plays on until the next start: the element would hold song time back by its seek lag.
        let fixed_rate = page.quirks.fixed_rate_element
            && (self.speed != 1.0 || (self.source.is_some() && !self.is_media_source()));
        can_use_buffer && (buffer_source || self.speed < self.threshold || fixed_rate)
    }

    pub fn picks_media(&self) -> bool {
        if self.wants_buffer_source() && self.copy_ready {
            return false;
        }
        self.media_ready
    }

    fn activate_source(&mut self) -> Option<Voice> {
        // a copy voice that plays stays
        let copy = self.copy_ready || self.source == Some(Voice::Resampled);
        let wants = self.wants_buffer_source();
        if wants && copy {
            return Some(Voice::Resampled);
        }
        if wants {
            self.await_copy();
        }
        if self.media_ready {
            return Some(Voice::Stretched);
        }
        copy.then_some(Voice::Resampled)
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

    fn page_command(&mut self, command: PageCommand) {
        if self.page.is_some() {
            self.commands.push(Command::Page(command));
        }
    }

    pub fn start(&mut self, time: f64, ctx: f64, now: f64) {
        self.stop_voice();
        self.source = None;
        self.page_command(PageCommand::Pause);
        if self.suspended {
            self.resume_context();
        } else if !self.context_running() && !self.zeroed {
            self.commands.push(Command::Resume);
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
        self.song_start_time = Some((start_at * self.speed - time) / self.speed_floor());
        self.start_voice(voice, start_at, time);
        // held before the element's seek: a clock read in between must not take its old position
        if self.media_voice() {
            self.hold_seek(time, now);
        }
        self.last_current_time = Some(if self.speed > MIN_SPEED { 0.0 } else { time });
        self.last_context_time = None;
        self.last_frame_now = None;
        if self.page.is_some() {
            self.start_element(time, now);
        }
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
        self.page_command(PageCommand::Pause);
        self.playing = false;
    }

    /// A seek or a voice change made while paused starts the voice there.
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
        self.page_command(PageCommand::Play);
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

    pub fn resume_context(&mut self) {
        self.suspended = false;
        if !self.zeroed {
            self.commands.push(Command::Resume);
        }
    }

    /// The first gesture: iOS keeps an interrupted context until it is suspended and resumed.
    pub fn unlock(&mut self) {
        if self.suspended || self.zeroed {
            return;
        }
        self.commands.push(Command::Suspend);
        self.commands.push(Command::Resume);
    }

    /// Re-picks the voice at once; while paused the new voice starts at the resume (the pending seek).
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
        if self
            .page
            .as_ref()
            .is_some_and(|page| page.quirks.zero_rate_suspends)
        {
            if rate == 0.0 {
                self.zeroed = true;
                self.suspend_context();
            } else if self.zeroed {
                self.zeroed = false;
                self.suspended = false;
                if self.playing {
                    self.resume_context();
                }
            }
        }
        if !self.playing {
            // Paused: the pending seek makes resume start the newly picked voice (a copy not decoded yet is awaited).
            let time = self.current_time(ctx, now);
            let previous = self.speed;
            self.speed = rate;
            if self.source.is_some() {
                if self.picks_media() != self.is_media_source() {
                    if self.pending_seek.is_none() {
                        self.pending_seek = Some(time);
                    }
                } else {
                    self.commands.push(Command::Rate(rate));
                    if !self.is_media_source() {
                        // back at a whole rate: a new voice from the resume (PageCommand::Renew)
                        if self.renews(rate, previous) && self.pending_seek.is_none() {
                            self.pending_seek = Some(time);
                        }
                    } else if self.page.is_some() && self.wants_buffer_source() && !self.copy_ready
                    {
                        self.await_copy();
                    }
                }
                if self.page.is_some() {
                    self.page_command(PageCommand::Rate(self.element_rate()));
                    self.hold_media_sync(now);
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
        let previous = self.speed;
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
            if self.page.is_some() {
                if self.media_voice() {
                    self.hold_seek(position, now);
                }
                self.set_element_time(position);
                self.reset_media_sync(now);
            }
        } else if rate_changed {
            self.commands.push(Command::Rate(rate));
            self.hold_media_sync(now);
            if self.source == Some(Voice::Resampled) && self.renews(rate, previous) {
                let start_at = ctx + BUFFER_START_AHEAD;
                let offset = (truthy(self.last_current_time).unwrap_or(0.0)
                    + (start_at - ctx) * rate)
                    .max(0.0);
                self.page_command(PageCommand::Renew {
                    when: start_at,
                    offset,
                    rate,
                });
            }
        }
        self.page_command(PageCommand::Rate(self.element_rate()));
    }

    /// The copy's voice is an AudioBufferSourceNode coming back to a whole rate.
    fn renews(&self, rate: f64, previous: f64) -> bool {
        self.page
            .as_ref()
            .is_some_and(|page| page.observed.copy_renews)
            && is_whole(rate)
            && !is_whole(previous)
    }

    /// The song time now, without the sound delay.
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
        if let Some(position) = self.stream_position(current, new_current, now) {
            new_current = position;
            self.song_start_time = Some(current - new_current / self.speed_floor());
            if let Some(page) = &mut self.page {
                page.sync.pending = 0.0;
            }
            self.hold_media_sync(now);
        } else {
            let advanced = new_current - truthy(last_current_time).unwrap_or(0.0);
            new_current = self.sync_to_media(new_current, advanced, now);
        }
        self.record_row(current, new_current);
        self.check_media(now);
        self.last_current_time = Some(new_current);
        self.last_context_time = Some(current);
        self.last_frame_now = Some(now);
        new_current.max(0.0)
    }

    /// Around suspend() and resume() Safari reports 'running' for ~40 ms while the clock stands still, so song time runs
    /// ahead of the clock only once it has moved while playing.
    fn is_clock_moving(&mut self, time: f64) -> bool {
        if !self.playing || !self.context_running() {
            self.still_clock_time = Some(time);
        } else if self.still_clock_time != Some(time) {
            self.still_clock_time = None;
        }
        self.still_clock_time.is_none()
    }

    /// The song's position while held: the element's while it starts, seeks, buffers or was stopped (`expected`: where
    /// the clock has the song now), a stalled copy's stall position, a resumed copy's line.
    fn stream_position(&mut self, ctx: f64, expected: f64, now: f64) -> Option<f64> {
        if !self.playing || self.source.is_none() {
            return None;
        }
        if self.media_voice() {
            return self.element_position(expected, now);
        }
        if let Some(at) = self.stalled_at {
            return Some(at);
        }
        let (position, time) = self.resume.take()?;
        Some(position + (ctx - time).max(0.0) * self.speed)
    }

    /// The context time at which the music reaches song time `time` as the clock runs now, the element's pending
    /// correction slewed in as it is (the hit sounds start there). None while the clock is held or not on the context.
    pub fn context_time_at(&self, time: f64) -> Option<f64> {
        if !self.playing
            || self.source.is_none()
            || self.song_start_time.is_none()
            || self.speed <= MIN_SPEED
            || self.speed.is_nan()
        {
            return None;
        }
        let last_ctx = self.last_context_time?;
        if self.clock_held() {
            return None;
        }
        let advance = time - self.last_current_time.unwrap_or(0.0);
        let pending = match &self.page {
            Some(page) if self.is_media_source() => page.sync.pending,
            _ => 0.0,
        };
        Some(last_ctx + page::slewed(advance, pending) / self.speed)
    }

    /// Where the copy decodes first.
    pub fn play_point(&mut self, ctx: f64, now: f64) -> f64 {
        if let Some(time) = self.pending_seek {
            return time;
        }
        if self.song_start_time.is_some() {
            self.current_time(ctx, now)
        } else {
            self.held_time
        }
    }

    /// The page: the awaited copy's decode settled ([`PageCommand::AwaitCopy`]): the copy plays if it is still wanted
    /// (while paused from the resume).
    pub fn copy_settled(&mut self, ctx: f64, now: f64) {
        let Some(page) = &mut self.page else {
            return;
        };
        page.awaiting_copy = false;
        if !(self.is_media_source() && self.wants_buffer_source()) || !self.copy_ready {
            return;
        }
        if self.playing {
            let speed = self.speed;
            self.set_speed(speed, ctx, now);
        } else if self.pending_seek.is_none() {
            self.pending_seek = Some(self.current_time(ctx, now));
        }
    }

    fn await_copy(&mut self) {
        if let Some(page) = &mut self.page {
            if !page.awaiting_copy {
                page.awaiting_copy = true;
                self.commands.push(Command::Page(PageCommand::AwaitCopy));
            }
        }
    }
}
