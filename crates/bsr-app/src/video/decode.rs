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
pub(crate) type Download = (&'static str, Option<u16>, f64, usize);

pub(crate) enum Input {
    File(PathBuf),
    /// A download as it arrives; the opener makes range requests for far seeks.
    Stream(Receiver<crate::net::Stream>, Option<crate::net::Opener>),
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
