//! The page's part of the clock: its stretched voice is the song's `<audio>` element, played through Web Audio. The
//! clock holds while the element seeks, starts, buffers or was stopped; it follows the context, its offset to the
//! element kept at the element's lead (corrections slewed in); an element far from the song without a seek of ours is
//! sent where the song is; at 1x a capture of what Web Audio receives, located in the copy, measures where the element
//! really plays (the first check after a (re)start corrects the song time, later ones learn the lead).

use std::collections::VecDeque;

use super::{Command, PageCommand, SongClock};

const MEDIA_SEEK_TIMEOUT: f64 = 3.0;
const MEDIA_RESUME_RETRY: f64 = 1.0;
/// s of song time averaged over: Firefox moves the element's currentTime in ~40 ms steps.
const MEDIA_SYNC_WINDOW: f64 = 0.5;
const MEDIA_SYNC_TOLERANCE: f64 = 0.005;
/// The largest share of the song's progress used to absorb a correction.
const MEDIA_SYNC_SLEW: f64 = 0.25;
const MEDIA_CHECK_DELAY: f64 = 0.4;
const MEDIA_CHECK_INTERVAL: f64 = 2.0;
const MEDIA_CHECK_RANGE: f64 = 0.5;
const MEDIA_CAPTURE: u32 = 8192;
const MEDIA_MATCH: f64 = 0.85;
const MEDIA_SAMPLES: usize = 5;
const MEDIA_MAX_STALL: f64 = 0.06;
/// A seek has landed once its 'seeked' came or (without a seeked lag) once the element stopped seeking this close to
/// its target.
const MEDIA_SEEK_RANGE: f64 = 0.25;
/// The element's position is the song's only within this of the clock.
const MEDIA_TRUST_RANGE: f64 = 1.0;
const CHECK_RECORDS: usize = 100;
/// Longer songs play from the element only (no copy).
const MAX_COPY_DURATION: f64 = 1800.0;
/// The longest copy decoded beside a playing element where the element's rate is fixed.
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
    /// The element ignores playbackRate once routed through Web Audio: other speeds play the copy.
    pub fixed_rate_element: bool,
    /// Zero rates misbehave: the context suspends at speed 0.
    pub zero_rate_suspends: bool,
}

impl Quirks {
    pub fn of(browser: Browser) -> Quirks {
        let safari = browser == Browser::Safari;
        Quirks {
            seeked_lag: if safari { 0.25 } else { 0.0 },
            start_lag: if safari { 0.3 } else { 0.0 },
            media_lead: match browser {
                Browser::Safari => 0.095,
                Browser::Firefox => 0.02,
                Browser::Other => 0.0,
            },
            sync_settle: if safari { 1.0 } else { 0.3 },
            fixed_rate_element: safari,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckFailure {
    Capture,
    Clock,
    Reference,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Measured {
    Failed {
        reason: CheckFailure,
        song: Option<f64>,
    },
    /// `real`: where the element really plays at song time `song`; `element`: its currentTime then.
    Located {
        song: f64,
        real: f64,
        element: f64,
        matched: f64,
    },
}

/// A check, for diagnostics: `lead` as it was before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CheckRecord {
    pub at_ms: f64,
    pub early: bool,
    pub used: bool,
    pub measured: Measured,
    pub lead: f64,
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
    pub(super) pending: f64,
    holds: u64,
    next_check_at: f64,
    sum: f64,
    count: u32,
    settle_at: f64,
    check_at: Option<f64>,
    window_start: f64,
}

#[derive(Clone, Copy, Debug)]
struct CheckWindow {
    capture: f64,
    song: f64,
    from: f64,
    rate: f64,
}

#[derive(Clone, Copy, Debug)]
struct Location {
    song: f64,
    real: f64,
    element: f64,
}

#[derive(Clone, Debug)]
struct Check {
    early: bool,
    holds: u64,
    generation: u64,
    /// The clock's reads [context time, song time, element position] while the capture runs.
    recording: bool,
    rows: Vec<[f64; 3]>,
    window: Option<CheckWindow>,
    measured: Option<Measured>,
    location: Option<Location>,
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
    lead_samples: Vec<f64>,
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
            seek_lag_samples: vec![quirks.seeked_lag],
            lead: quirks.media_lead,
            lead_samples: vec![quirks.media_lead],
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

/// JS Math.sign.
fn js_sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

/// JS Math.round: halves up.
fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// JS Number.isInteger.
pub(super) fn is_whole(x: f64) -> bool {
    x.is_finite() && x.trunc() == x
}

/// `advance` of song time in raw clock time with `pending` slewed in as [`SongClock::sync_to_media`] slews it.
pub(super) fn slewed(advance: f64, pending: f64) -> f64 {
    if pending == 0.0 || pending.is_nan() {
        return advance;
    }
    let slewed = advance / (1.0 - js_sign(pending) * MEDIA_SYNC_SLEW);
    if slewed <= pending.abs() / MEDIA_SYNC_SLEW {
        slewed
    } else {
        advance + pending
    }
}

/// The median of the last MEDIA_SAMPLES values with `value`.
fn learn(samples: &mut Vec<f64>, value: f64) -> f64 {
    samples.push(value);
    if samples.len() > MEDIA_SAMPLES {
        samples.remove(0);
    }
    let mut sorted = samples.clone();
    sorted.sort_by(f64::total_cmp);
    sorted[sorted.len() >> 1]
}

/// `rows`' `column` at context time `t`, between the rows around it (none across a stall).
fn clock_at(rows: &[[f64; 3]], t: f64, column: usize) -> Option<f64> {
    let mut i = 0;
    while i + 2 < rows.len() && rows[i + 1][0] < t {
        i += 1;
    }
    let (a, b) = (rows[i], rows[i + 1]);
    if b[0] - a[0] > MEDIA_MAX_STALL || t < a[0] - MEDIA_MAX_STALL || t > b[0] + MEDIA_MAX_STALL {
        return None;
    }
    Some(a[column] + ((t - a[0]) / (b[0] - a[0])) * (b[column] - a[column]))
}

impl SongClock {
    /// The longest song the copy plays; `beside_element`: decoded while the element plays.
    pub fn copy_limit(&self, beside_element: bool) -> f64 {
        let fixed_rate = self
            .page
            .as_ref()
            .is_some_and(|page| page.quirks.fixed_rate_element);
        if beside_element && fixed_rate {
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
            sync.sum = 0.0;
            sync.count = 0;
            sync.settle_at = now + page.quirks.sync_settle;
            sync.check_at = Some(now + MEDIA_CHECK_DELAY);
            sync.holds += 1;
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

    /// start's element: its seek, rate and play, the media session and the copy's decode from `time`.
    pub(super) fn start_element(&mut self, time: f64, now: f64) {
        if let Some(page) = &mut self.page {
            page.sync.pending = 0.0;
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
    /// context clock: their offset is kept at the element's lead, corrections slewed in.
    pub(super) fn sync_to_media(&mut self, current: f64, advanced: f64, now: f64) -> f64 {
        if !self.playing || !self.media_voice() {
            return current;
        }
        let Some(page) = self.page.as_mut() else {
            return current;
        };
        if page.observed.element.paused {
            return current;
        }
        let lead = page.lead;
        let sync = &mut page.sync;
        let step =
            js_sign(sync.pending) * sync.pending.abs().min(advanced.max(0.0) * MEDIA_SYNC_SLEW);
        sync.pending -= step;
        let current = current - step;
        if now < sync.settle_at {
            return current;
        }
        // too far to slew toward (that took a minute): the element is sent where the song is
        let position = page.observed.element.time;
        if (current - sync.pending - position - lead).abs() > MEDIA_TRUST_RANGE {
            self.recover_media(position, current, now);
            return current;
        }
        if sync.count == 0 {
            sync.window_start = current;
        }
        sync.sum += current - sync.pending - position;
        sync.count += 1;
        if current - sync.window_start < MEDIA_SYNC_WINDOW {
            return current;
        }
        let offset = sync.sum / f64::from(sync.count);
        sync.sum = 0.0;
        sync.count = 0;
        if (offset - lead).abs() > MEDIA_SYNC_TOLERANCE {
            sync.pending += offset - lead;
        }
        current
    }

    /// A check's capture records the clock's reads.
    pub(super) fn record_row(&mut self, ctx: f64, song: f64) {
        let Some(page) = &mut self.page else {
            return;
        };
        let element = page.observed.element.time;
        if let Some(check) = page.check.as_mut().filter(|check| check.recording) {
            if check.rows.last().is_none_or(|row| ctx > row[0]) {
                check.rows.push([ctx, song, element]);
            }
        }
    }

    /// At speed 1 a check starts after each (re)start and every MEDIA_CHECK_INTERVAL ([`PageCommand::Check`]).
    pub(super) fn check_media(&mut self, now: f64) {
        let playing = self.playing && self.media_voice() && self.speed == 1.0;
        let Some(page) = &mut self.page else {
            return;
        };
        let playing = playing && !page.observed.element.paused;
        let sync = &mut page.sync;
        let early = sync.check_at.is_some_and(|at| now >= at);
        if page.check.is_some()
            || !playing
            || !(early || (now >= sync.settle_at && now >= sync.next_check_at))
        {
            return;
        }
        sync.check_at = None;
        sync.next_check_at = now + MEDIA_CHECK_INTERVAL;
        page.check = Some(Check {
            early,
            holds: sync.holds,
            generation: sync.generation,
            recording: true,
            rows: Vec::new(),
            window: None,
            measured: None,
            location: None,
        });
        self.commands.push(Command::Page(PageCommand::Check {
            length: MEDIA_CAPTURE,
        }));
    }

    /// The check's capture is in: it began at context time `capture` (None: no capture). Returns the copy's samples to
    /// locate it in, at `sample_rate`: (first sample, count); None: the check failed.
    pub fn check_window(&mut self, capture: Option<f64>, sample_rate: f64) -> Option<(f64, f64)> {
        let check = self.page.as_mut()?.check.as_mut()?;
        check.recording = false;
        let song = capture
            .filter(|_| check.rows.len() > 1)
            .and_then(|t| clock_at(&check.rows, t, 1));
        let (Some(capture), Some(song)) = (capture, song) else {
            let reason = if capture.is_some() {
                CheckFailure::Clock
            } else {
                CheckFailure::Capture
            };
            check.measured = Some(Measured::Failed { reason, song: None });
            return None;
        };
        let from = js_round((song - MEDIA_CHECK_RANGE) * sample_rate).max(0.0);
        check.window = Some(CheckWindow {
            capture,
            song,
            from,
            rate: sample_rate,
        });
        let length = f64::from(MEDIA_CAPTURE) + js_round(2.0 * MEDIA_CHECK_RANGE * sample_rate);
        Some((from, length))
    }

    /// Where the capture lies in the copy's samples: (lag, normalized correlation); None: the copy is not decoded there.
    pub fn check_located(&mut self, located: Option<(f64, f64)>) {
        let Some(check) = self.page.as_mut().and_then(|page| page.check.as_mut()) else {
            return;
        };
        let Some(window) = check.window else {
            return;
        };
        let Some((lag, matched)) = located else {
            check.measured = Some(Measured::Failed {
                reason: CheckFailure::Reference,
                song: Some(window.song),
            });
            return;
        };
        let real = (window.from + lag) / window.rate;
        let element = clock_at(&check.rows, window.capture, 2).unwrap_or(f64::NAN);
        check.measured = Some(Measured::Located {
            song: window.song,
            real,
            element,
            matched,
        });
        if matched >= MEDIA_MATCH || matched.is_nan() {
            check.location = Some(Location {
                song: window.song,
                real,
                element,
            });
        }
    }

    /// The check is done (`same_element`: the song's element is the one it captured): the first after a (re)start
    /// corrects the song time (and learns the seek lag), later ones learn the lead.
    pub fn check_finished(&mut self, same_element: bool, now: f64) {
        let Some(page) = self.page.as_mut() else {
            return;
        };
        let Some(check) = page.check.take() else {
            return;
        };
        let current = same_element
            && check.generation == page.sync.generation
            && check.holds == page.sync.holds;
        if let Some(measured) = check.measured {
            page.checks.push_back(CheckRecord {
                at_ms: js_round(now * 1000.0),
                early: check.early,
                used: current && check.location.is_some(),
                measured,
                lead: page.lead,
            });
            if page.checks.len() > CHECK_RECORDS {
                page.checks.pop_front();
            }
        }
        if !current {
            return;
        }
        match check.location {
            None => {
                if check.early {
                    page.sync.check_at = Some(now + MEDIA_CHECK_DELAY);
                }
            }
            Some(location) if check.early => {
                page.sync.pending = location.song - location.real;
                if page.seek_held {
                    page.seek_held = false;
                    let lag = page.seek_lag - (location.real - location.song);
                    page.seek_lag = learn(&mut page.seek_lag_samples, lag);
                }
            }
            Some(location) => {
                page.lead = learn(&mut page.lead_samples, location.real - location.element);
            }
        }
    }

    /// The check threw: it is dropped.
    pub fn check_dropped(&mut self) {
        if let Some(page) = &mut self.page {
            page.check = None;
        }
    }

    /// The last checks, oldest first.
    pub fn checks(&self) -> impl Iterator<Item = &CheckRecord> {
        self.page.iter().flat_map(|page| page.checks.iter())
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
