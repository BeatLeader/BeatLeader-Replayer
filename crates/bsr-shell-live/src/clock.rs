//! Reconnect waits, the server's clock, the command budget and the live clock's steps.

use std::collections::VecDeque;

use bsr_shell_core::number::js_round;

const BACKOFF_MS: [f64; 6] = [1000.0, 2000.0, 4000.0, 8000.0, 16000.0, 30000.0];
const BACKOFF_JITTER: f64 = 0.3;
const CLOCK_SAMPLES: usize = 6;
const COMMANDS_PER_WINDOW: usize = 25;
const COMMAND_WINDOW_MS: f64 = 10000.0;

/// The wait before reconnect attempt `n` (0-based), up to 30 % longer.
pub fn backoff_ms(attempt: u32, random: f64) -> f64 {
    let base = BACKOFF_MS[(attempt as usize).min(BACKOFF_MS.len() - 1)];
    js_round(base * (1.0 + BACKOFF_JITTER * random))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockSample {
    pub rtt: f64,
    pub offset: f64,
}

/// offset = server ts - (send + rtt / 2) of the lowest-rtt sample among the last `keep` pings.
#[derive(Clone, Debug)]
pub struct ClockOffset {
    keep: usize,
    samples: VecDeque<ClockSample>,
}

impl Default for ClockOffset {
    fn default() -> ClockOffset {
        ClockOffset::new(CLOCK_SAMPLES)
    }
}

impl ClockOffset {
    pub fn new(keep: usize) -> ClockOffset {
        ClockOffset {
            keep,
            samples: VecDeque::new(),
        }
    }

    pub fn add(&mut self, sent: f64, received: f64, server_ts: f64) {
        let rtt = (received - sent).max(0.0);
        self.samples.push_back(ClockSample {
            rtt,
            offset: server_ts - (sent + rtt / 2.0),
        });
        if self.samples.len() > self.keep {
            self.samples.pop_front();
        }
    }

    pub fn best(&self) -> Option<ClockSample> {
        self.samples
            .iter()
            .copied()
            .reduce(|a, b| if b.rtt < a.rtt { b } else { a })
    }

    /// ms to add to the local clock for the server's.
    pub fn offset(&self) -> f64 {
        self.best().map_or(0.0, |b| b.offset)
    }
}

/// A sliding-window command budget (the server allows 30 commands per 10 s per connection).
#[derive(Clone, Debug)]
pub struct CommandBudget {
    max: usize,
    window_ms: f64,
    sent: Vec<f64>,
}

impl Default for CommandBudget {
    fn default() -> CommandBudget {
        CommandBudget::new(COMMANDS_PER_WINDOW, COMMAND_WINDOW_MS)
    }
}

impl CommandBudget {
    pub fn new(max: usize, window_ms: f64) -> CommandBudget {
        CommandBudget {
            max,
            window_ms,
            sent: Vec::new(),
        }
    }

    /// ms until the next command may go.
    pub fn wait(&mut self, now: f64) -> f64 {
        let window = self.window_ms;
        self.sent.retain(|sent_at| now - sent_at < window);
        if self.sent.len() < self.max {
            0.0
        } else {
            self.sent[0] + window - now
        }
    }

    pub fn spend(&mut self, now: f64) {
        self.sent.push(now);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StepAction {
    Hold,
    Resume,
    Seek(f64),
}

/// The live clock's inputs: the song time and the newest frame `edge` (None: no frames yet).
#[derive(Clone, Copy, Debug)]
pub struct LiveClock {
    pub song_time: f64,
    pub edge: Option<f64>,
    pub finished: bool,
    pub following: bool,
    pub holding: bool,
    pub delay: f64,
    pub low: f64,
    pub catch_up: f64,
}

impl Default for LiveClock {
    fn default() -> LiveClock {
        LiveClock {
            song_time: 0.0,
            edge: None,
            finished: false,
            following: true,
            holding: false,
            delay: 2.0,
            low: 0.25,
            catch_up: 4.0,
        }
    }
}

/// Following the edge the view plays `delay` behind it: it holds within `low` of the edge (a pause, a slow link) and
/// resumes at `delay` behind; more than `catch_up` past that (a hidden window) it seeks to `delay` behind. A finished
/// recording plays to its end. Watching back, only the edge holds it.
pub fn live_step(clock: LiveClock) -> Option<StepAction> {
    let Some(edge) = clock.edge else {
        return (!clock.holding).then_some(StepAction::Hold);
    };
    if clock.finished {
        return clock.holding.then_some(StepAction::Resume);
    }
    if clock.holding {
        let wait = if clock.following {
            clock.delay
        } else {
            clock.low * 2.0
        };
        return (edge - clock.song_time >= wait).then_some(StepAction::Resume);
    }
    if clock.song_time > edge - clock.low {
        return Some(StepAction::Hold);
    }
    if clock.following && edge - clock.song_time > clock.delay + clock.catch_up {
        return Some(StepAction::Seek(edge - clock.delay));
    }
    None
}
