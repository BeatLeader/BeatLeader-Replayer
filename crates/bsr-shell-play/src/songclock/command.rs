use super::BUFFER_START_AHEAD;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    /// Pitch kept, at max(rate, threshold).
    Stretched,
    Resampled,
}

impl Voice {
    pub(super) fn start_at(self, context_time: f64) -> f64 {
        // As the element: starts at once, the mixer skipping ahead by its lateness.
        context_time
            + if self == Voice::Stretched {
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
    /// The element seeks to `t` (the page may reload it first).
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
