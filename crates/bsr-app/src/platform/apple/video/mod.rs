mod codec;
mod segment;
mod session;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, SyncSender};

use self::codec::Codec;
use self::segment::SampleRun;
use self::session::Session;
use crate::video::container::mp4::{
    progressive_track, FragmentIndex, ProgressiveTrack, SampleEntry,
};
use crate::video::container::{webm, CodedSample};
use crate::video::decode::{send_frame, Command, Container, Event, Fragments, Segment};
use crate::video::stream::decode_stream;

pub(crate) const NO_VIDEO_DECODER: Option<&str> = None;

/// VideoToolbox (hardware where the system has one) fed with the coded samples the containers hold: H.264 in MP4,
/// VP9 in WebM. The decode is synchronous; frames go out in presentation order; a seek decodes from the sync sample
/// before its target without output.
#[derive(Default)]
pub(crate) struct VideoDecoder {
    /// One session for all fragments, made at the first from the moov's sample entry.
    fragments_session: Option<Rc<RefCell<Session>>>,
    entry: Option<SampleEntry>,
}

impl VideoDecoder {
    pub(crate) fn start(_streaming: bool) -> Result<VideoDecoder, String> {
        Ok(VideoDecoder::default())
    }

    pub(crate) fn decode_file(
        &mut self,
        path: &Path,
        commands: Receiver<Command>,
        events: &SyncSender<Event>,
    ) {
        match std::fs::read(path) {
            Ok(bytes) => {
                let container = path
                    .extension()
                    .map_or(Container::Mp4, |e| Container::named(&e.to_string_lossy()));
                self.decode_memory(bytes, container, commands, events);
            }
            Err(e) => {
                let _ = events.send(Event::Failed(format!("the video cannot be read ({e})")));
            }
        }
    }

    pub(crate) fn decode_memory(
        &mut self,
        bytes: Vec<u8>,
        container: Container,
        commands: Receiver<Command>,
        events: &SyncSender<Event>,
    ) {
        match container {
            Container::WebM => decode_webm(bytes, commands, events),
            Container::Mp4 => {
                let mut probe = FragmentIndex::default();
                if probe.feed(&bytes).is_ok() && !probe.progressive && !probe.fragments.is_empty() {
                    let (sender, downloads) = std::sync::mpsc::channel();
                    let len = bytes.len();
                    let _ = sender.send(crate::net::Stream::Data(bytes));
                    let _ = sender.send(crate::net::Stream::Done {
                        from: "memory",
                        status: None,
                        ms: 0.0,
                        bytes: len,
                    });
                    decode_stream(downloads, None, commands, events, self);
                } else {
                    decode_progressive_mp4(bytes, commands, events);
                }
            }
        }
    }

    pub(crate) fn finish(self) {}
}

/// Each fragment's sample bytes copied out of the growing download.
impl Fragments for VideoDecoder {
    type Segment = SampleRun;

    fn open(
        &mut self,
        index: &FragmentIndex,
        head: &[u8],
        data: &[u8],
        k: usize,
    ) -> Result<SampleRun, String> {
        if self.entry.is_none() {
            self.entry = Some(
                index
                    .sample_entry(head)
                    .ok_or("the video's sample entry cannot be read")?,
            );
        }
        let entry = self.entry.as_ref().unwrap();
        let samples = index
            .fragment_samples(k, entry.media_start)
            .ok_or_else(|| format!("fragment {k} cannot be read"))?;
        let session = match &self.fragments_session {
            Some(session) => session.clone(),
            None => {
                let session = Rc::new(RefCell::new(Session::new(
                    &Codec::of_mp4_entry(entry)?,
                    entry.width,
                    entry.height,
                )?));
                session.borrow().log("fragments");
                self.fragments_session = Some(session.clone());
                session
            }
        };
        let mut bytes = Vec::with_capacity(samples.iter().map(|s| s.size).sum());
        let mut own_samples = Vec::with_capacity(samples.len());
        for sample in samples {
            let sample_bytes = data
                .get(sample.offset..sample.offset + sample.size)
                .ok_or_else(|| format!("fragment {k} cannot be read"))?;
            own_samples.push(CodedSample {
                offset: bytes.len(),
                ..sample
            });
            bytes.extend_from_slice(sample_bytes);
        }
        Ok(SampleRun::new(session, bytes, own_samples))
    }

    fn whole(&mut self, bytes: Vec<u8>, commands: Receiver<Command>, events: &SyncSender<Event>) {
        decode_progressive_mp4(bytes, commands, events);
    }
}

fn decode_webm(bytes: Vec<u8>, commands: Receiver<Command>, events: &SyncSender<Event>) {
    let track = match webm::demux(&bytes) {
        Ok(track) => track,
        Err(e) => {
            let _ = events.send(Event::Failed(format!("the WebM cannot be read ({e})")));
            return;
        }
    };
    let codec = match Codec::of_webm_track(&track, &bytes) {
        Ok(codec) => codec,
        Err(e) => {
            let _ = events.send(Event::Failed(e));
            return;
        }
    };
    let track_shape = Track {
        width: track.width,
        height: track.height,
        duration: track.duration,
        input: "webm",
    };
    run_track(&codec, &track_shape, bytes, track.samples, commands, events);
}

/// From its sample table.
fn decode_progressive_mp4(bytes: Vec<u8>, commands: Receiver<Command>, events: &SyncSender<Event>) {
    let Some(ProgressiveTrack {
        entry,
        samples,
        duration,
    }) = progressive_track(&bytes)
    else {
        let _ = events.send(Event::Failed(
            "the video cannot be opened (no MP4 video track this reads)".into(),
        ));
        return;
    };
    match Codec::of_mp4_entry(&entry) {
        Ok(codec) => {
            let track = Track {
                width: entry.width,
                height: entry.height,
                duration,
                input: "mp4",
            };
            run_track(&codec, &track, bytes, samples, commands, events);
        }
        Err(e) => {
            let _ = events.send(Event::Failed(e));
        }
    }
}

struct Track {
    width: u32,
    height: u32,
    duration: f64,
    input: &'static str,
}

/// A whole track's decode loop, until Stop or the element is gone.
fn run_track(
    codec: &Codec,
    track: &Track,
    data: Vec<u8>,
    samples: Vec<CodedSample>,
    commands: Receiver<Command>,
    events: &SyncSender<Event>,
) {
    let session = match Session::new(codec, track.width, track.height) {
        Ok(session) => session,
        Err(e) => {
            let _ = events.send(Event::Failed(format!("the video cannot be opened ({e})")));
            return;
        }
    };
    session.log(track.input);
    let (hardware, width, height) = (session.hardware, session.width, session.height);
    let mut run = SampleRun::new(Rc::new(RefCell::new(session)), data, samples);
    if events
        .send(Event::Opened {
            width,
            height,
            duration: track.duration,
            hardware,
        })
        .is_err()
    {
        return;
    }
    let (mut generation, mut skip, mut ended) = (0u32, None::<f64>, false);
    loop {
        let mut command = if ended {
            match commands.recv() {
                Ok(command) => Some(command),
                Err(_) => return,
            }
        } else {
            commands.try_recv().ok()
        };
        while let Some(next) = command {
            match next {
                Command::Stop => return,
                Command::Seek {
                    time,
                    generation: seek_generation,
                } => {
                    run.seek(time);
                    generation = seek_generation;
                    skip = Some(time);
                    ended = false;
                }
            }
            command = commands.try_recv().ok();
        }
        if ended {
            continue;
        }
        match run.next(&mut skip) {
            Ok(Some(frame)) => {
                match send_frame(events, &commands, Event::Frame { generation, frame }) {
                    Err(()) | Ok(Some(Command::Stop)) => return,
                    Ok(Some(Command::Seek {
                        time,
                        generation: seek_generation,
                    })) => {
                        run.seek(time);
                        generation = seek_generation;
                        skip = Some(time);
                    }
                    Ok(None) => {}
                }
            }
            Ok(None) => {
                ended = true;
                if events.send(Event::End { generation }).is_err() {
                    return;
                }
            }
            Err(e) => {
                let _ = events.send(Event::Failed(e));
                return;
            }
        }
    }
}
