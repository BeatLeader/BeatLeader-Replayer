//! The replay streamed by the score's offsets: range requests for the head, the tail (from one frame early: the last
//! frame), the frames, then the custom data. A failure before ready downloads the replay whole.

use std::sync::mpsc::Receiver;

use bsr_player::Player;
use serde_json::Value;

use super::{Loader, Want};
use crate::net::{Cache, Net, Opener, Stream};

/// A replay frame record's size in bytes.
const FRAME_SIZE: u64 = 92;
/// A streamed replay is ready once its frames reach this many seconds past the start time.
const READY_AHEAD: f64 = 5.0;

/// The score's offsets into the replay file.
#[derive(Clone, Copy)]
pub(super) struct Layout {
    frames_at: u64,
    frames_end: u64,
    custom_data_at: Option<u64>,
}

impl Layout {
    /// From the score's `offsets` (frames, notes, customData); None without frames.
    pub(super) fn of(frames: f64, notes: f64, custom_data: f64) -> Option<Layout> {
        (frames > 0.0 && notes > frames).then(|| Layout {
            frames_at: frames as u64,
            frames_end: notes as u64 - 1,
            custom_data_at: (custom_data > notes).then(|| custom_data as u64 - 1),
        })
    }

    /// The tail request starts with the last frame when there is one.
    fn lead(&self) -> u64 {
        if self.frames_end >= self.frames_at + 4 + FRAME_SIZE {
            FRAME_SIZE
        } else {
            0
        }
    }
}

/// One range request: its stream (None once done), the bytes so far, whether it ended.
struct RangeRead {
    rx: Option<Receiver<Stream>>,
    bytes: Vec<u8>,
    ended: bool,
}

impl RangeRead {
    fn open(rx: Receiver<Stream>) -> RangeRead {
        RangeRead {
            rx: Some(rx),
            bytes: Vec::new(),
            ended: false,
        }
    }

    /// Ok(true) once the request ended.
    fn drain(&mut self) -> Result<bool, String> {
        let Some(rx) = &self.rx else {
            return Ok(self.ended);
        };
        while let Ok(m) = rx.try_recv() {
            match m {
                Stream::Data(d) => self.bytes.extend_from_slice(&d),
                Stream::Done { .. } => {
                    self.ended = true;
                    self.rx = None;
                    return Ok(true);
                }
                Stream::Failed { message, .. } => return Err(message),
            }
        }
        Ok(self.ended)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StreamStage {
    Head,
    Tail,
    Frames,
    /// Every frame pushed.
    Done,
}

pub(super) struct ReplayStream {
    url: String,
    opener: Opener,
    layout: Layout,
    head: RangeRead,
    tail: RangeRead,
    frames: RangeRead,
    custom: RangeRead,
    stage: StreamStage,
    pushed: usize,
    ready: bool,
    custom_pushed: bool,
}

impl ReplayStream {
    /// Head, tail and frames at once; the custom data once ready.
    pub(super) fn start(net: &Net, url: &str, layout: Layout) -> ReplayStream {
        let opener = net.opener(url);
        let Layout {
            frames_at,
            frames_end,
            custom_data_at,
        } = layout;
        let tail_from = if frames_end >= frames_at + 4 + FRAME_SIZE {
            frames_end - FRAME_SIZE
        } else {
            frames_end
        };
        ReplayStream {
            url: url.to_owned(),
            head: RangeRead::open(opener.open_range(0, Some(frames_at + 4))),
            tail: RangeRead::open(opener.open_range(tail_from, custom_data_at)),
            frames: RangeRead::open(opener.open_range(frames_at + 4, Some(frames_end))),
            custom: RangeRead {
                rx: None,
                bytes: Vec::new(),
                ended: custom_data_at.is_none(),
            },
            opener,
            layout,
            stage: StreamStage::Head,
            pushed: 0,
            ready: false,
            custom_pushed: false,
        }
    }

    fn lead(&self) -> usize {
        self.layout.lead() as usize
    }

    /// The whole file, for the disk cache.
    fn whole(&self) -> Vec<u8> {
        [
            &self.head.bytes[..],
            &self.frames.bytes[..],
            self.tail.bytes.get(self.lead()..).unwrap_or(&[]),
            &self.custom.bytes[..],
        ]
        .concat()
    }
}

impl Loader {
    /// Once per frame.
    pub fn poll_replay(&mut self, player: &mut Player, net: &mut Net) {
        let Some(mut s) = self.stream.take() else {
            return;
        };
        match self.stream_step(player, &mut s) {
            Ok(true) => net.store(&s.url, &s.whole()),
            Ok(false) => self.stream = Some(s),
            Err(e) if !s.ready => {
                self.frames_to = None;
                eprintln!("Could not stream the replay ({e}), downloading it whole");
                self.mark("replayStreamFailed");
                let r = net.get(&s.url, Cache::Immutable, false);
                self.pending.insert(r, Want::Replay);
            }
            Err(e) => {
                self.frames_to = None;
                eprintln!("Replay frames stopped loading ({e})");
                player.replay_frames_done();
            }
        }
    }

    /// Ok(true): the stream is done.
    fn stream_step(&mut self, player: &mut Player, s: &mut ReplayStream) -> Result<bool, String> {
        let head = s.head.drain()?;
        let tail = s.tail.drain()?;
        let frames_end = s.frames.drain()?;
        let custom = s.custom.drain()?;
        if s.stage == StreamStage::Head {
            if !head {
                return Ok(false);
            }
            self.stream_head(player, s)?;
            s.stage = StreamStage::Tail;
        }
        if s.stage == StreamStage::Tail {
            if !tail {
                return Ok(false);
            }
            let lead = s.lead();
            if lead > 0 && s.tail.bytes.len() >= lead {
                player.replay_last_frame(&s.tail.bytes[..lead]);
            }
            player
                .replay_tail(s.tail.bytes.get(lead..).unwrap_or(&[]))
                .map_err(|e| e.0)?;
            self.mark("replayTail");
            s.stage = StreamStage::Frames;
        }
        if s.pushed < s.frames.bytes.len() {
            let last = player.replay_frames(&s.frames.bytes[s.pushed..]);
            s.pushed = s.frames.bytes.len();
            self.frames_to = Some(last);
            if !s.ready && last >= self.ready_at() {
                self.stream_ready(s);
            }
        }
        if frames_end && s.stage == StreamStage::Frames {
            player.replay_frames_done();
            self.frames_to = None;
            self.mark("framesDone");
            s.stage = StreamStage::Done;
            if !s.ready {
                self.stream_ready(s);
            }
        }
        if s.ready && !self.replay_ready {
            self.replay_done(player);
        }
        if custom && s.ready && s.layout.custom_data_at.is_some() && !s.custom_pushed {
            s.custom_pushed = true;
            if let Err(e) = player.replay_custom_data(&s.custom.bytes) {
                eprintln!("Could not load the replay custom data ({})", e.0);
            }
        }
        Ok(s.stage == StreamStage::Done
            && custom
            && (s.custom_pushed || s.layout.custom_data_at.is_none()))
    }

    fn stream_head(&mut self, player: &mut Player, s: &ReplayStream) -> Result<(), String> {
        let info = player
            .replay_head(&s.head.bytes)
            .map_err(|e| e.0)?
            .ok_or("the replay info does not fit the head request")?;
        let info: Value = serde_json::from_str(&info).unwrap_or(Value::Null);
        if info["framesAt"].as_u64() != Some(s.layout.frames_at)
            || info["framesEnd"].as_u64() != Some(s.layout.frames_end)
        {
            return Err("the replay's offsets do not match the file".into());
        }
        self.mark("replayHead");
        self.replay_info = Some(info);
        // A zip that arrived before the replay now knows the played difficulty.
        if self.map_requested {
            self.environment_from_zip(player);
        }
        Ok(())
    }

    fn stream_ready(&mut self, s: &mut ReplayStream) {
        s.ready = true;
        self.mark("replay");
        if let Some(at) = s.layout.custom_data_at {
            s.custom.rx = Some(s.opener.open_range(at, None));
        }
    }

    /// READY_AHEAD past the start time, or past the song's time for a staged switch.
    fn ready_at(&self) -> f64 {
        self.now.map_or(self.start_time, |n| n.max(self.start_time)) + READY_AHEAD
    }
}
