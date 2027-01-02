//! The checks: a capture of what Web Audio receives from the element, located in the copy, says where the element
//! really plays.

use super::MEDIA_CHECK_DELAY;
use crate::songclock::{Command, PageCommand, SongClock};

const MEDIA_CHECK_INTERVAL: f64 = 2.0;
/// How far (s) around the clock's song time a check looks: after a seek in the first ~0.3 s of playback Safari's sound
/// stays 0.2-0.6 s behind its element's currentTime.
const MEDIA_CHECK_RANGE: f64 = 1.0;
const MEDIA_CAPTURE: u32 = 8192;
const MEDIA_MATCH: f64 = 0.85;
const MEDIA_SAMPLES: usize = 5;
const MEDIA_MAX_STALL: f64 = 0.06;
const MEDIA_CHECK_TOLERANCE: f64 = 0.003;
/// Larger corrections wait for a later check to agree: music repeats.
const MEDIA_CONFIRM: f64 = 0.03;
const MEDIA_CONFIRM_RANGE: f64 = 0.005;
/// Checks asked at once in a row while a large correction finds none to agree with.
const MEDIA_RECHECKS: usize = 2;
/// The rows map the capture only if the clock came this close (s) to a context reading while they were recorded: after
/// a stall Firefox's readings stay 30-60 ms behind the carried clock until it moves back.
const MEDIA_CLOCK_MET: f64 = 0.015;
/// How long (s) a located check speaks for the song time.
const MEDIA_CHECKED_FOR: f64 = 5.0;
const CHECK_RECORDS: usize = 100;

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
    /// `real`: where the element really plays at song time `song`.
    Located { song: f64, real: f64, matched: f64 },
}

/// A check, for diagnostics: `lead` as it was before, `step`: its correction of the song time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CheckRecord {
    pub at_ms: f64,
    pub early: bool,
    pub used: bool,
    pub measured: Measured,
    pub lead: f64,
    pub step: f64,
}

#[derive(Clone, Copy, Debug)]
struct CheckWindow {
    song: f64,
    line: f64,
    from: f64,
    rate: f64,
}

#[derive(Clone, Copy, Debug)]
struct Location {
    song: f64,
    line: f64,
    real: f64,
}

#[derive(Clone, Debug)]
pub(super) struct Check {
    early: bool,
    holds: u64,
    generation: u64,
    /// The clock's reads [context time, song time without its steps] while the capture runs.
    pub(super) recording: bool,
    rows: Vec<[f64; 2]>,
    /// The clock's least lead over a new context reading meanwhile.
    met: f64,
    window: Option<CheckWindow>,
    measured: Option<Measured>,
    location: Option<Location>,
}

/// Math.round, halves up; never -0.
fn round_half_up(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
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

/// The song line of `rows` at context time `t`, between the rows around it (none across a stall).
fn line_at(rows: &[[f64; 2]], t: f64) -> Option<f64> {
    let mut i = 0;
    while i + 2 < rows.len() && rows[i + 1][0] < t {
        i += 1;
    }
    let (a, b) = (rows[i], rows[i + 1]);
    if b[0] - a[0] > MEDIA_MAX_STALL || t < a[0] - MEDIA_MAX_STALL || t > b[0] + MEDIA_MAX_STALL {
        return None;
    }
    Some(a[1] + ((t - a[0]) / (b[0] - a[0])) * (b[1] - a[1]))
}

impl SongClock {
    /// A check's capture records the clock's reads (`ahead`: the clock's lead over a new context reading).
    pub(in crate::songclock) fn record_row(
        &mut self,
        context_time: f64,
        song: f64,
        ahead: Option<f64>,
    ) {
        let Some(page) = &mut self.page else {
            return;
        };
        let line = song - page.sync.stepped;
        if let Some(check) = page.check.as_mut().filter(|check| check.recording) {
            if check.rows.last().is_none_or(|row| context_time > row[0]) {
                check.rows.push([context_time, line]);
            }
            if let Some(ahead) = ahead {
                check.met = check.met.min(ahead);
            }
        }
    }

    /// The clock's context time went back: the rows before no longer map the capture.
    pub(in crate::songclock) fn clock_moved_back(&mut self) {
        if let Some(check) = self.page.as_mut().and_then(|page| page.check.as_mut()) {
            check.rows.clear();
        }
    }

    /// At speed 1 a check starts after each (re)start and every MEDIA_CHECK_INTERVAL ([`PageCommand::Check`]).
    pub(in crate::songclock) fn check_media(&mut self, now: f64) {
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
            met: f64::INFINITY,
            window: None,
            measured: None,
            location: None,
        });
        self.commands.push(Command::Page(PageCommand::Check {
            length: MEDIA_CAPTURE,
        }));
    }

    /// The check's capture is in: it began at context time `capture` (None: no capture). Returns the copy's samples to
    /// locate it in, at `sample_rate`: (first sample, count, where the clock expects it); None: the check failed.
    pub fn check_window(
        &mut self,
        capture: Option<f64>,
        sample_rate: f64,
    ) -> Option<(f64, f64, f64)> {
        let page = self.page.as_mut()?;
        let stepped = page.sync.stepped;
        let check = page.check.as_mut()?;
        check.recording = false;
        let line = capture
            .filter(|_| check.rows.len() > 1 && check.met <= MEDIA_CLOCK_MET)
            .and_then(|t| line_at(&check.rows, t));
        let Some(line) = line else {
            let reason = if capture.is_some() {
                CheckFailure::Clock
            } else {
                CheckFailure::Capture
            };
            check.measured = Some(Measured::Failed { reason, song: None });
            return None;
        };
        let song = line + stepped;
        let from = round_half_up((song - MEDIA_CHECK_RANGE) * sample_rate).max(0.0);
        check.window = Some(CheckWindow {
            song,
            line,
            from,
            rate: sample_rate,
        });
        let length =
            f64::from(MEDIA_CAPTURE) + round_half_up(2.0 * MEDIA_CHECK_RANGE * sample_rate);
        Some((from, length, song * sample_rate - from))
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
        check.measured = Some(Measured::Located {
            song: window.song,
            real,
            matched,
        });
        if matched >= MEDIA_MATCH || matched.is_nan() {
            check.location = Some(Location {
                song: window.song,
                line: window.line,
                real,
            });
        }
    }

    /// The check is done (`same_element`: the song's element is the one it captured): it corrects the song time (the
    /// first after a (re)start also learns the seek lag) and the next window takes the element's lead.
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
        let mut step = 0.0;
        if current {
            match check.location {
                None => {
                    if check.early {
                        page.sync.check_at = Some(now + MEDIA_CHECK_DELAY);
                    }
                }
                Some(location) => {
                    if check.early && page.seek_held {
                        page.seek_held = false;
                        let lag = page.seek_lag - (location.real - location.song);
                        page.seek_lag = learn(&mut page.seek_lag_samples, lag);
                    }
                    page.sync.checked_until = now + MEDIA_CHECKED_FOR;
                    page.sync.adopt_lead = true;
                    let offset = location.line - location.real;
                    let error = offset + page.sync.stepped;
                    let chain = &mut page.sync.unconfirmed;
                    let confirmed = chain
                        .iter()
                        .flatten()
                        .any(|earlier| (earlier - offset).abs() <= MEDIA_CONFIRM_RANGE);
                    if error.abs() > MEDIA_CONFIRM && !confirmed {
                        chain.rotate_right(1);
                        chain[0] = Some(offset);
                        if chain.iter().flatten().count() <= MEDIA_RECHECKS {
                            page.sync.check_at = Some(now);
                        }
                    } else {
                        *chain = [None; 3];
                        if error.abs() > MEDIA_CHECK_TOLERANCE {
                            step = -error;
                        }
                    }
                }
            }
        }
        if let Some(measured) = check.measured {
            page.checks.push_back(CheckRecord {
                at_ms: round_half_up(now * 1000.0),
                early: check.early,
                used: current && check.location.is_some(),
                measured,
                lead: page.lead,
                step,
            });
            if page.checks.len() > CHECK_RECORDS {
                page.checks.pop_front();
            }
        }
        if step != 0.0 {
            if let Some(time) = self.last_current_time {
                self.last_current_time = Some(time + step);
            }
            self.step_song(step);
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
}
