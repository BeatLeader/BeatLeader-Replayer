use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};

use super::container::mp4::FragmentIndex;
use super::frame::Frame;
use super::stream::decode_stream;
use crate::platform::VideoDecoder;

/// The element's seek: frames from `time` on, sent as `generation`.
pub(crate) struct Seek {
    pub(crate) time: f64,
    pub(crate) generation: u32,
}

pub(crate) enum Event {
    Opened {
        width: u32,
        height: u32,
        duration: f64,
        hardware: bool,
    },
    Frame {
        generation: u32,
        frame: Frame,
    },
    End {
        generation: u32,
    },
    Failed(String),
    /// The host refused the video (its answer's text): no retry.
    Refused(String),
    Downloaded(Download),
}

/// A streamed input's download ended: where from, the status, ms, bytes.
pub type Download = (&'static str, Option<u16>, f64, usize);

pub enum Input {
    File(PathBuf),
    /// A download as it arrives; the opener makes range requests for far seeks.
    Stream(Receiver<crate::Stream>, Option<crate::Opener>),
    /// A Vivify VideoClip's bytes and its container's name ("mp4", "webm").
    Clip(Vec<u8>, String),
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Container {
    Mp4,
    WebM,
}

impl Container {
    pub(crate) fn named(name: &str) -> Container {
        if name.eq_ignore_ascii_case("webm") {
            Container::WebM
        } else {
            Container::Mp4
        }
    }
}

/// A platform's decoder for [`decode_stream`]: `open` makes fragment `k` of `index` a segment (`data` holds its
/// samples: the download's or a range request's bytes; `head` is the file's start with the movie header); `whole`
/// decodes a file that turns out not to be fragmented.
pub(crate) trait Fragments {
    type Segment: Segment;
    fn open(
        &mut self,
        index: &FragmentIndex,
        head: &[u8],
        data: &[u8],
        k: usize,
    ) -> Result<Self::Segment, String>;
    fn whole(&mut self, bytes: Vec<u8>, commands: Receiver<Seek>, events: &SyncSender<Event>);
}

/// A fragment (or a whole track) being decoded, its frames on its own timeline.
pub(crate) trait Segment {
    fn size(&self) -> (u32, u32);
    fn hardware(&self) -> bool;
    /// The next frames from the one covering `t` on (the caller skips the frames before it).
    fn seek(&mut self, t: f64);
    /// The next frame, skipping the frames that end before `skip` (cleared at the first one kept); Ok(None) at the end.
    fn next(&mut self, skip: &mut Option<f64>) -> Result<Option<Frame>, String>;
}

/// A frame to the element, waiting while its channel is full; a seek meanwhile drops the frame and is returned.
/// Err: the element is gone.
pub(crate) fn send_frame(
    events: &SyncSender<Event>,
    commands: &Receiver<Seek>,
    mut event: Event,
) -> Result<Option<Seek>, ()> {
    loop {
        match events.try_send(event) {
            Ok(()) => return Ok(None),
            Err(TrySendError::Disconnected(_)) => return Err(()),
            Err(TrySendError::Full(unsent)) => {
                event = unsent;
                match commands.recv_timeout(std::time::Duration::from_millis(4)) {
                    Ok(seek) => {
                        if let Event::Frame { frame, .. } = event {
                            frame.recycle();
                        }
                        return Ok(Some(seek));
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return Err(()),
                }
            }
        }
    }
}

/// A sample after a seek: its start and duration (0: the container states none).
#[cfg(any(windows, test))]
pub(crate) struct Timed<T> {
    pub(crate) item: T,
    pub(crate) t: f64,
    pub(crate) duration: f64,
}

/// The samples a seek to `*skip` shows, given as they come (None: the stream ended): those that end before the target
/// go; one of unknown duration starting at or before it waits in `held` until the next one starts after the target or
/// the stream ends. `skip` clears at the first sample shown.
#[cfg(any(windows, test))]
pub(crate) fn landing<T>(
    skip: &mut Option<f64>,
    held: &mut Option<Timed<T>>,
    next: Option<Timed<T>>,
) -> [Option<Timed<T>>; 2] {
    let Some(s) = *skip else {
        return [next, None];
    };
    let Some(next) = next else {
        *skip = None;
        return [held.take(), None];
    };
    let started = next.t <= s + 1e-4;
    let unknown = next.duration <= 0.0;
    if (unknown && started) || (!unknown && next.t + next.duration <= s + 1e-4) {
        *held = unknown.then_some(next);
        return [None, None];
    }
    *skip = None;
    [held.take().filter(|_| !started), Some(next)]
}

/// The element's next seek, if one waits; Err: the element is gone.
pub(crate) fn next_seek(commands: &Receiver<Seek>) -> Result<Option<Seek>, ()> {
    match commands.try_recv() {
        Ok(seek) => Ok(Some(seek)),
        Err(TryRecvError::Empty) => Ok(None),
        Err(TryRecvError::Disconnected) => Err(()),
    }
}

/// The decode thread: the platform's decoder on the input until the element is gone; a panic is reported to the
/// element.
pub(super) fn decode(input: Input, commands: Receiver<Seek>, events: SyncSender<Event>) {
    let failures = events.clone();
    let decoded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let mut decoder = match VideoDecoder::start(matches!(input, Input::Stream(..))) {
            Ok(decoder) => decoder,
            Err(why) => {
                let _ = events.send(Event::Failed(why));
                return;
            }
        };
        match input {
            Input::Stream(downloads, opener) => {
                decode_stream(downloads, opener, commands, &events, &mut decoder)
            }
            Input::File(path) => decoder.decode_file(&path, commands, &events),
            Input::Clip(bytes, container) => {
                decoder.decode_memory(bytes, Container::named(&container), commands, &events)
            }
        }
        decoder.finish();
    }));
    if let Err(panic) = decoded {
        let why = panic
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let _ = failures.send(Event::Failed(format!("the decoder stopped ({why})")));
    }
}

#[cfg(test)]
mod tests {
    use super::{landing, Timed};

    fn shown(skip: f64, samples: &[(u32, f64, f64)], ends: bool) -> Vec<u32> {
        let (mut skip, mut held, mut out) = (Some(skip), None, Vec::new());
        let mut feed = |next: Option<Timed<u32>>, out: &mut Vec<u32>| {
            for timed in landing(&mut skip, &mut held, next).into_iter().flatten() {
                out.push(timed.item);
            }
        };
        for &(item, t, duration) in samples {
            feed(Some(Timed { item, t, duration }), &mut out);
        }
        if ends {
            feed(None, &mut out);
        }
        out
    }

    /// A WebM without frame durations (Media Foundation's samples last 0 s): the frame covering the target shows
    /// first, the last one too; stated durations land as before.
    #[test]
    fn a_seek_lands_on_the_covering_frame() {
        let unknown: Vec<(u32, f64, f64)> = (0..4)
            .map(|k| (k, 4.88 + 0.04 * f64::from(k), 0.0))
            .collect();
        assert_eq!(shown(4.98, &unknown, true), vec![2, 3]);
        assert_eq!(shown(5.02, &unknown, true), vec![3]);
        assert_eq!(shown(5.02, &unknown, false), Vec::<u32>::new());
        assert_eq!(shown(4.96, &unknown, true), vec![2, 3]);
        assert_eq!(shown(4.0, &unknown, true), vec![0, 1, 2, 3]);
        let stated: Vec<(u32, f64, f64)> = (0..4)
            .map(|k| (k, 4.88 + 0.04 * f64::from(k), 0.04))
            .collect();
        assert_eq!(shown(4.98, &stated, true), vec![2, 3]);
        assert_eq!(shown(5.02, &stated, true), vec![3]);
        assert_eq!(shown(5.05, &stated, true), Vec::<u32>::new());
    }
}
