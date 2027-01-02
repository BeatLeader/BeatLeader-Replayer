//! The page's part of the clock: its stretched voice is the song's `<audio>` element, played through Web Audio. The
//! clock holds while the element seeks, starts, buffers or was stopped; it follows the context, its offset to the
//! element kept at the element's lead (corrections at once); an element far from the song without a seek of ours is
//! sent where the song is; at 1x a capture of what Web Audio receives, located in the copy, measures where the element
//! really plays: it corrects the song time and the window after it takes the element's lead; while checks locate it,
//! the element's offset leaving the lead only asks for one.

mod check;

use std::collections::VecDeque;

use super::{Command, PageCommand, SongClock};
use check::Check;
pub use check::{CheckFailure, CheckRecord, Measured};

const MEDIA_SEEK_TIMEOUT: f64 = 3.0;
const MEDIA_RESUME_RETRY: f64 = 1.0;
const MEDIA_SYNC_TOLERANCE: f64 = 0.005;
const MEDIA_CHECK_DELAY: f64 = 0.4;
/// A seek has landed once its 'seeked' came or (without a seeked lag) once the element stopped seeking this close to
/// its target.
const MEDIA_SEEK_RANGE: f64 = 0.25;
/// The element's position is the song's only within this of the clock.
const MEDIA_TRUST_RANGE: f64 = 1.0;
/// Longer songs play from the element only (no copy).
const MAX_COPY_DURATION: f64 = 1800.0;
/// The longest copy decoded beside a playing element where the copy plays first.
const MAX_SPARE_DECODE: f64 = 600.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Browser {
    Other,
    Firefox,
    Safari,
}

/// What a browser's `<audio>` element and AudioContext do differently.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quirks {
    /// The element plays from a seek's target this long (s) after its 'seeked'; nonzero: a seek lands only with its
    /// 'seeked', and the first check after it learns the lag.
    pub seeked_lag: f64,
    /// The element reports its position this far (s) ahead of its sound while it starts.
    pub start_lag: f64,
    /// How far (s) ahead of currentTime Web Audio receives the element's audio, until a check measures it.
    pub media_lead: f64,
    /// How long (s) the element's position is unreliable after a (re)start or a rate change.
    pub sync_settle: f64,
    /// The song time (s) the element's offset is taken over: Firefox moves its currentTime in 40 ms steps.
    pub sync_window: f64,
    /// The copy plays the song once decoded, the element following it muted: routed through Web Audio the element
    /// ignores playbackRate, and after some seeks and resumes its sound comes ~1.2 s late for 1-7 s (Safari 27.2).
    pub copy_first: bool,
    /// Zero rates misbehave: the context suspends at speed 0.
    pub zero_rate_suspends: bool,
}

impl Quirks {
    pub fn of(browser: Browser) -> Quirks {
        let safari = browser == Browser::Safari;
        Quirks {
            // Safari 27.2 on macOS: the target's sound 0.220-0.227 s after 'seeked'; a start's sound 0.385-0.413 s
            // (mostly 0.388-0.391) after the element can play, its currentTime running from there, then stopping
            // ~0.3 s at ~0.4
            seeked_lag: if safari { 0.225 } else { 0.0 },
            start_lag: if safari { 0.39 } else { 0.0 },
            media_lead: if safari { 0.026 } else { 0.0 },
            sync_settle: if safari { 1.0 } else { 0.3 },
            sync_window: if browser == Browser::Firefox {
                1.0
            } else {
                0.5
            },
            copy_first: safari,
            zero_rate_suspends: browser == Browser::Firefox,
        }
    }
}

/// The song's `<audio>` element as read.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Element {
    pub paused: bool,
    pub ended: bool,
    pub seeking: bool,
    /// readyState >= HAVE_FUTURE_DATA.
    pub future_data: bool,
    /// currentTime.
    pub time: f64,
}

/// What the page reads before a call.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Observed {
    /// The frame clock (s).
    pub now: f64,
    pub context_running: bool,
    /// The element has its metadata (the stretched voice can start).
    pub media_ready: bool,
    /// The song plays from its copy only.
    pub copy_only: bool,
    /// The copy's voice is an AudioBufferSourceNode.
    pub copy_renews: bool,
    pub duration: f64,
    pub element: Element,
}

#[derive(Clone, Copy, Debug)]
struct MediaSeek {
    target: f64,
    position: f64,
    until: f64,
    landed: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct MediaSync {
    /// Bumped by each reset: a check of an earlier one no longer counts.
    generation: u64,
    holds: u64,
    next_check_at: f64,
    least: f64,
    count: u32,
    settle_at: f64,
    check_at: Option<f64>,
    window_start: f64,
    adopt_lead: bool,
    stepped: f64,
    /// A large correction's checks that found no other to agree with, newest first.
    unconfirmed: [Option<f64>; 3],
    checked_until: f64,
}

#[derive(Clone, Debug)]
pub(super) struct Page {
    pub(super) quirks: Quirks,
    pub(super) observed: Observed,
    seek: Option<MediaSeek>,
    seek_held: bool,
    seek_lag: f64,
    seek_lag_samples: Vec<f64>,
    lead: f64,
    resume_retry_at: f64,
    pub(super) sync: MediaSync,
    pub(super) awaiting_copy: bool,
    check: Option<Check>,
    checks: VecDeque<CheckRecord>,
}

impl Page {
    pub(super) fn new(quirks: Quirks) -> Page {
        Page {
            quirks,
            observed: Observed::default(),
            seek: None,
            seek_held: false,
            seek_lag: quirks.seeked_lag,
            // the prior counts twice: a seek in Safari's first ~0.5 s of playback leaves its sound up to 0.7 s
            // behind, which is no other seek's lag
            seek_lag_samples: vec![quirks.seeked_lag; 2],
            lead: quirks.media_lead,
            resume_retry_at: 0.0,
            sync: MediaSync::default(),
            awaiting_copy: false,
            check: None,
            checks: VecDeque::new(),
        }
    }

    /// The song's state goes; the learned lag and lead, the diagnostics and a check under way stay.
    pub(super) fn release(&mut self) {
        self.seek = None;
        self.seek_held = false;
        self.resume_retry_at = 0.0;
        self.awaiting_copy = false;
        if let Some(check) = &mut self.check {
            check.recording = false;
        }
    }

    fn landed(&self, seek: &MediaSeek) -> bool {
        if seek.landed || self.quirks.seeked_lag != 0.0 {
            return seek.landed;
        }
        let element = self.observed.element;
        !element.seeking && (element.time - seek.target).abs() <= MEDIA_SEEK_RANGE
    }

    /// The clock holds at the seek's target (minus the seek lag) until the element has landed there, at most
    /// MEDIA_SEEK_TIMEOUT: until then the element reports its old position or a seek the browser has not applied yet.
    fn held_by_seek(&self, now: f64) -> Option<f64> {
        let seek = self.seek?;
        (!self.landed(&seek) && now < seek.until).then_some(seek.position)
    }
}

/// JS Number.isInteger.
pub(super) fn is_whole(x: f64) -> bool {
    x.is_finite() && x.trunc() == x
}

impl SongClock {
    /// The longest song the copy plays; `beside_element`: decoded while the element plays.
    pub fn copy_limit(&self, beside_element: bool) -> f64 {
        let copy_first = self
            .page
            .as_ref()
            .is_some_and(|page| page.quirks.copy_first);
        if beside_element && copy_first {
            MAX_SPARE_DECODE
        } else {
            MAX_COPY_DURATION
        }
    }

    /// The element's 'seeked' (`seeking`: it seeks again, an earlier seek's 'seeked').
    pub fn media_seeked(&mut self, seeking: bool) {
        if let Some(seek) = self.page.as_mut().and_then(|page| page.seek.as_mut()) {
            if !seeking {
                seek.landed = true;
            }
        }
    }

    pub(super) fn hold_seek(&mut self, time: f64, now: f64) {
        if let Some(page) = &mut self.page {
            if page.quirks.seeked_lag != 0.0 {
                page.seek_held = true;
            }
            page.seek = Some(MediaSeek {
                target: time,
                position: time - page.seek_lag,
                until: now + MEDIA_SEEK_TIMEOUT,
                landed: false,
            });
        }
    }

    /// The element's position is unreliable for a while (after a start, a seek, a rate change, its play).
    pub fn hold_media_sync(&mut self, now: f64) {
        if let Some(page) = &mut self.page {
            let sync = &mut page.sync;
            sync.count = 0;
            sync.settle_at = now + page.quirks.sync_settle;
            sync.check_at = Some(now + MEDIA_CHECK_DELAY);
            sync.holds += 1;
            sync.unconfirmed = [None; 3];
        }
    }

    pub(super) fn reset_media_sync(&mut self, now: f64) {
        if let Some(page) = &mut self.page {
            page.sync = MediaSync {
                generation: page.sync.generation + 1,
                ..MediaSync::default()
            };
        }
        self.hold_media_sync(now);
    }

    /// The element follows the copy muted, or plays the song: seeks there (held until it lands when it plays it).
    fn seek_element(&mut self, time: f64, now: f64) {
        if self.media_voice() {
            self.hold_seek(time, now);
        }
        if let Some(page) = &mut self.page {
            // the element reports its seek's target from now on
            page.observed.element.time = time;
            self.commands.push(Command::Page(PageCommand::Seek(time)));
        }
    }

    pub(super) fn set_element_time(&mut self, time: f64) {
        if let Some(page) = &mut self.page {
            page.observed.element.time = time;
            self.commands
                .push(Command::Page(PageCommand::SetTime(time)));
        }
    }

    /// start's element: its seek, rate and play, the media session and the copy's decode from `time`; the lead taken
    /// before is the browser's again (a seek in Safari's first ~0.5 s of playback leaves its sound up to 0.7 s behind
    /// its currentTime, until the next seek).
    pub(super) fn start_element(&mut self, time: f64, now: f64) {
        if let Some(page) = &mut self.page {
            page.lead = page.quirks.media_lead;
        }
        self.hold_media_sync(now);
        self.seek_element(time, now);
        self.page_command(PageCommand::Rate(self.element_rate()));
        if self.speed > 0.0 {
            self.page_command(PageCommand::Session { position: time });
        }
        self.page_command(PageCommand::Play);
        self.page_command(PageCommand::Want(time));
    }

    /// The element holds the song time while it starts, seeks, buffers or was stopped (a stopped one is played again
    /// every MEDIA_RESUME_RETRY); `expected`: where the clock has the song now. None: not held.
    pub(super) fn element_position(&mut self, expected: f64, now: f64) -> Option<f64> {
        let page = self.page.as_mut()?;
        if let Some(position) = page.held_by_seek(now) {
            return Some(position);
        }
        page.seek = None;
        let element = page.observed.element;
        let stopped = element.paused && !element.ended;
        let running = !stopped && element.future_data;
        let start_lag = page.quirks.start_lag;
        let position = (!running).then_some(element.time - if stopped { 0.0 } else { start_lag });
        if let Some(position) = position.filter(|p| (p - expected).abs() > MEDIA_TRUST_RANGE) {
            self.recover_media(position, expected, now);
            let seek = self.page.as_ref()?.seek;
            return Some(seek.map_or(expected, |seek| seek.position));
        }
        let page = self.page.as_mut()?;
        if stopped && now > page.resume_retry_at {
            page.resume_retry_at = now + MEDIA_RESUME_RETRY;
            self.commands.push(Command::Page(PageCommand::Play));
        }
        if running {
            return None;
        }
        page.seek_held = false;
        position
    }

    /// The element is at `position`, far from the clock's `expected`, without a seek of ours: it is sent where the song
    /// is (the clock holds until it lands).
    fn recover_media(&mut self, position: f64, expected: f64, now: f64) {
        self.page_command(PageCommand::Recovered { position, expected });
        self.seek_element(expected.max(0.0), now);
        // an ended element, or one the seek's reload stopped, plays again
        if self.playing {
            self.page_command(PageCommand::PlayIfPaused);
        }
    }

    /// The element loses a bit of position on starts, seeks, rate changes and resumes while the song time follows the
    /// context clock: their offset is kept at the element's lead. Firefox's currentTime also moves against its sound,
    /// so while checks locate the sound a change asks for a check instead.
    pub(super) fn sync_to_media(&mut self, current: f64, now: f64) -> f64 {
        if !self.playing || !self.media_voice() {
            return current;
        }
        let checks_run = self.speed == 1.0;
        let Some(page) = self.page.as_mut() else {
            return current;
        };
        if page.observed.element.paused || now < page.sync.settle_at {
            return current;
        }
        let position = page.observed.element.time;
        if (current - position - page.lead).abs() > MEDIA_TRUST_RANGE {
            self.recover_media(position, current, now);
            return current;
        }
        let window = page.quirks.sync_window;
        let sync = &mut page.sync;
        if sync.count == 0 {
            sync.window_start = current;
            sync.least = f64::INFINITY;
        }
        sync.least = sync.least.min(current - position);
        sync.count += 1;
        if current - sync.window_start < window {
            return current;
        }
        let offset = sync.least;
        sync.count = 0;
        if std::mem::take(&mut sync.adopt_lead) {
            page.lead = offset;
            return current;
        }
        let error = offset - page.lead;
        if error.abs() <= MEDIA_SYNC_TOLERANCE {
            return current;
        }
        if checks_run && now < page.sync.checked_until {
            if page.check.is_none() {
                page.sync.check_at.get_or_insert(now);
            }
            return current;
        }
        self.step_song(-error);
        current - error
    }

    pub(super) fn step_song(&mut self, by: f64) {
        if let Some(start) = self.song_start_time {
            self.song_start_time = Some(start - by / self.speed_floor());
        }
        if let Some(page) = &mut self.page {
            page.sync.stepped += by;
            page.sync.count = 0;
        }
    }

    /// The element plays the song and is held (seeking, starting, stopped or buffering), or the copy stalled.
    pub(super) fn clock_held(&self) -> bool {
        let Some(page) = self.page.as_ref().filter(|_| self.is_media_source()) else {
            return self.stalled_at.is_some();
        };
        if page.held_by_seek(page.observed.now).is_some() {
            return true;
        }
        let element = page.observed.element;
        (element.paused && !element.ended) || !element.future_data
    }
}
