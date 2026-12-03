//! Cinema's video decoded on its own thread by the platform (Windows: Media Foundation, hardware decoding through a
//! D3D11 device where it works; macOS: VideoToolbox), seen as the page's <video> element (bsr_shell::cinema::Element):
//! play / pause / seek / rate move a media clock, frames show by their timestamps, a seek waits for the first frame
//! covering its target, a decoder that falls behind holds the clock (the element's buffering).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender};

/// A decoded RGBA frame (times in s). Dropped, its buffer goes back to its decoder's pool.
pub struct Frame {
    pub ts: f64,
    pub dur: f64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pool: Option<Pool>,
}

impl Drop for Frame {
    fn drop(&mut self) {
        if let Some(p) = self.pool.take() {
            p.give(std::mem::take(&mut self.rgba));
        }
    }
}

/// A decoder's frame buffers, reused: a fresh 3.7 MB (720p) buffer costs ~900 page faults at its first write.
#[derive(Clone, Default)]
pub struct Pool(std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>);

/// The element's queue and channel hold up to 2 x AHEAD + 1 frames.
const POOL_KEEP: usize = 2 * AHEAD + 4;

impl Pool {
    /// A buffer of `len` bytes: a free one's old contents, else zeros.
    #[cfg_attr(not(any(windows, target_vendor = "apple")), allow(dead_code))]
    fn take(&self, len: usize) -> Vec<u8> {
        if let Ok(mut g) = self.0.lock() {
            while let Some(b) = g.pop() {
                if b.len() == len {
                    STATS.0[6].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    return b;
                }
            }
        }
        vec![0u8; len]
    }

    fn give(&self, b: Vec<u8>) {
        if let Ok(mut g) = self.0.lock() {
            if g.len() < POOL_KEEP && !b.is_empty() {
                g.push(b);
            }
        }
    }
}

/// --video-bgra: Media Foundation's RGB32 swapped to RGBA, even where the video processor gives RGBA.
pub static FORCE_BGRA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg_attr(not(any(windows, target_vendor = "apple")), allow(dead_code))]
enum Cmd {
    Seek(f64, u32),
    Stop,
}

#[cfg_attr(not(any(windows, target_vendor = "apple")), allow(dead_code))]
enum Ev {
    Opened {
        width: u32,
        height: u32,
        duration: f64,
        hardware: bool,
    },
    Frame(u32, Frame),
    End(u32),
    Failed(String),
    /// The host refused the video (its answer's text): no retry (cinema.js proxyReason).
    Refused(String),
    /// A streamed input's download ended: where from, the status, ms, bytes.
    Downloaded(&'static str, Option<u16>, f64, usize),
}

/// A file's bytes, a local file, or a download as it arrives (a fragmented MP4 decodes while the rest downloads).
#[cfg_attr(not(any(windows, target_vendor = "apple")), allow(dead_code))]
pub enum Input {
    #[cfg_attr(not(windows), allow(dead_code))]
    Bytes(Vec<u8>),
    File(PathBuf),
    /// The opener makes range requests for far seeks.
    Stream(Receiver<crate::net::Stream>, Option<crate::net::Opener>),
    /// A Vivify VideoClip's bytes and its container ("mp4", "webm").
    Clip(Vec<u8>, String),
}

pub struct VideoElement {
    cmd: Sender<Cmd>,
    ev: Receiver<Ev>,
    gen: u32,
    pub width: u32,
    pub height: u32,
    pub duration: f64,
    pub hardware: bool,
    pub ready: bool,
    pub failed: Option<String>,
    pub refused: Option<String>,
    paused: bool,
    rate: f64,
    time: f64,
    seeking: Option<f64>,
    ended: bool,
    eos: bool,
    stalled: bool,
    queue: VecDeque<Frame>,
    last_ts: Option<f64>,
    /// Frames handed out, decoded (stats).
    pub shown: u64,
    pub decoded: u64,
    /// Ev::Downloaded's values.
    pub downloaded: Option<(&'static str, Option<u16>, f64, usize)>,
}

/// Frames decoded ahead of the clock.
const AHEAD: usize = 3;

/// The decode threads' totals (all videos of the process): ns in ReadSample, the buffer's lock, the copy out of it, a
/// fragment's setup; then counts: frames, frames copied without a swap, buffers reused from the pool.
pub struct Stats([std::sync::atomic::AtomicU64; 7]);

pub static STATS: Stats = Stats([const { std::sync::atomic::AtomicU64::new(0) }; 7]);

impl Stats {
    #[cfg_attr(not(any(windows, target_vendor = "apple")), allow(dead_code))]
    pub fn add(&self, part: usize, d: std::time::Duration) {
        self.0[part].fetch_add(d.as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        if part == 2 {
            self.0[4].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    pub fn json(&self) -> serde_json::Value {
        let ms = |k: usize| {
            (self.0[k].load(std::sync::atomic::Ordering::Relaxed) as f64 / 1e4).round() / 100.0
        };
        let n = |k: usize| self.0[k].load(std::sync::atomic::Ordering::Relaxed);
        serde_json::json!({"readSampleMs": ms(0), "lockMs": ms(1), "copyMs": ms(2), "fragmentMs": ms(3), "frames": n(4), "rgbaFrames": n(5), "reused": n(6)})
    }
}

impl VideoElement {
    pub fn open(input: Input) -> VideoElement {
        let (cmd, cmd_rx) = channel();
        let (ev_tx, ev) = sync_channel(AHEAD + 1);
        let _ = std::thread::Builder::new()
            .name("video decode".into())
            .spawn(move || decode(input, cmd_rx, ev_tx));
        VideoElement {
            cmd,
            ev,
            gen: 0,
            width: 0,
            height: 0,
            duration: 0.0,
            hardware: false,
            ready: false,
            failed: None,
            refused: None,
            paused: true,
            rate: 1.0,
            time: 0.0,
            seeking: None,
            ended: false,
            eos: false,
            stalled: false,
            queue: VecDeque::new(),
            last_ts: None,
            shown: 0,
            decoded: 0,
            downloaded: None,
        }
    }

    /// The shown frame's time.
    pub fn last_frame(&self) -> Option<f64> {
        self.last_ts
    }

    pub fn aspect(&self) -> Option<f64> {
        (self.ready && self.width > 0 && self.height > 0)
            .then(|| f64::from(self.width) / f64::from(self.height))
    }

    /// The element's state for the sync rules.
    pub fn element(&self, youtube: bool, preload_auto: bool) -> bsr_shell::cinema::Element {
        bsr_shell::cinema::Element {
            youtube,
            ready: self.ready,
            playing: !self.paused,
            seeking: self.seeking.is_some(),
            ended: self.ended,
            buffered: !self.stalled,
            preload_auto,
            time: self.seeking.unwrap_or(self.time),
        }
    }

    pub fn play(&mut self) {
        // a <video> at its end replays from 0 on play()
        if self.ended {
            self.seek(0.0);
        }
        self.paused = false;
    }

    pub fn pause(&mut self) {
        self.paused = true;
    }

    /// HTMLMediaElement.currentTime = t (at least 0).
    pub fn seek(&mut self, t: f64) {
        let t = t.max(0.0);
        self.gen += 1;
        let _ = self.cmd.send(Cmd::Seek(t, self.gen));
        self.seeking = Some(t);
        self.time = t;
        self.queue.clear();
        self.ended = false;
        self.eos = false;
        self.stalled = false;
    }

    /// playbackRate (cinema.js VideoSource.rate's clamp).
    pub fn rate(&mut self, r: f64) {
        self.rate = r.clamp(0.0625, 16.0);
    }

    fn pull(&mut self) {
        while self.queue.len() < AHEAD {
            match self.ev.try_recv() {
                Ok(Ev::Opened {
                    width,
                    height,
                    duration,
                    hardware,
                }) => {
                    self.width = width;
                    self.height = height;
                    self.duration = duration;
                    self.hardware = hardware;
                    self.ready = true;
                }
                Ok(Ev::Frame(g, f)) => {
                    self.decoded += 1;
                    if g == self.gen {
                        self.queue.push_back(f);
                    }
                }
                Ok(Ev::End(g)) => {
                    if g == self.gen {
                        self.eos = true;
                    }
                }
                Ok(Ev::Failed(e)) => self.failed = Some(e),
                Ok(Ev::Refused(e)) => {
                    self.refused = Some(e.clone());
                    self.failed = Some(e);
                }
                Ok(Ev::Downloaded(from, status, ms, bytes)) => {
                    self.downloaded = Some((from, status, ms, bytes))
                }
                Err(_) => break,
            }
        }
    }

    /// `dt` s of wall time passed: the clock moved, the newer frame to show now (None: the shown one stays).
    pub fn tick(&mut self, dt: f64) -> Option<Frame> {
        self.pull();
        let mut landed = None;
        if let Some(target) = self.seeking {
            // the seek landed: its first frame covers the target
            if !self.queue.is_empty() || self.eos {
                self.seeking = None;
                self.time = target;
                landed = self.queue.pop_front();
            } else {
                return None;
            }
        } else if !self.paused && self.ready {
            let last = self.queue.back().map(|f| f.ts + f.dur).or(self.last_ts);
            // a decoder behind the clock: the element buffers, its time holds
            self.stalled =
                !self.eos && self.queue.is_empty() && last.is_some_and(|l| self.time >= l);
            if !self.stalled {
                self.time += dt * self.rate;
            }
            if self.eos
                && self.queue.is_empty()
                && self.duration > 0.0
                && self.time >= self.duration.min(last.unwrap_or(self.duration))
            {
                self.ended = true;
                self.paused = true;
                self.time = self.time.min(self.duration.max(last.unwrap_or(0.0)));
            }
        }
        // the newest frame at or before the clock
        let mut out = landed;
        while self.queue.front().is_some_and(|f| f.ts <= self.time + 1e-4) {
            out = self.queue.pop_front();
        }
        // the first frame shows from the start, as a loaded element's poster frame
        if out.is_none() && self.last_ts.is_none() {
            out = self.queue.pop_front();
        }
        if let Some(f) = &out {
            self.last_ts = Some(f.ts);
            self.shown += 1;
        }
        self.pull();
        out
    }
}

impl Drop for VideoElement {
    fn drop(&mut self) {
        let _ = self.cmd.send(Cmd::Stop);
        // the thread may wait on a full channel: drain it so it sees the stop
        while self.ev.try_recv().is_ok() {}
    }
}

/// Why this platform shows no video. Linux guarantees no system decoder (FFmpeg, VA-API, GStreamer are optional).
pub const NO_DECODER: Option<&str> = if cfg!(any(windows, target_vendor = "apple")) {
    None
} else if cfg!(target_os = "linux") {
    Some("no video on Linux yet: this build has no video decoder")
} else {
    Some("no video decoder on this platform yet")
};

#[cfg(not(any(windows, target_vendor = "apple")))]
fn decode(_input: Input, _cmd: Receiver<Cmd>, ev: SyncSender<Ev>) {
    let _ = ev.send(Ev::Failed(NO_DECODER.unwrap_or_default().into()));
}

#[cfg(windows)]
fn decode(input: Input, cmd: Receiver<Cmd>, ev: SyncSender<Ev>) {
    // hardware decoding first, then software
    decode_modes(input, cmd, ev, &[true, false]);
}

#[cfg(target_vendor = "apple")]
fn decode(input: Input, cmd: Receiver<Cmd>, ev: SyncSender<Ev>) {
    let ev2 = ev.clone();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        vt::decode(input, cmd, ev)
    }));
    if let Err(p) = r {
        panicked(&ev2, p);
    }
}

#[cfg(target_vendor = "apple")]
#[path = "video_apple.rs"]
mod vt;

/// A decode thread's panic, reported to the element.
#[cfg(any(windows, target_vendor = "apple"))]
fn panicked(ev: &SyncSender<Ev>, p: Box<dyn std::any::Any + Send>) {
    let why = p
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_default();
    let _ = ev.send(Ev::Failed(format!("the decoder stopped ({why})")));
}

/// B G R X rows to R G B A (alpha 255), a word at a time (vectorized by the compiler).
#[cfg(any(windows, target_vendor = "apple"))]
fn bgrx_to_rgba(src: &[u8], dst: &mut [u8]) {
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let v = u32::from_le_bytes([s[0], s[1], s[2], s[3]]);
        let o = ((v >> 16) & 0xff) | (v & 0xff00) | ((v & 0xff) << 16) | 0xff00_0000;
        d.copy_from_slice(&o.to_le_bytes());
    }
}

/// A platform's decoder for [`stream`]: `open` makes fragment `k` of `index` a segment (`data` holds its samples: the
/// download's or a range request's bytes; `head` is the file's start with the movie header); `whole` decodes a file
/// that turns out not to be fragmented.
#[cfg(any(windows, target_vendor = "apple"))]
trait Fragments {
    type Seg: Segment;
    fn open(
        &mut self,
        index: &crate::mp4::Fragmented,
        head: &[u8],
        data: &[u8],
        k: usize,
    ) -> Result<Self::Seg, String>;
    fn whole(&mut self, bytes: Vec<u8>, cmd: Receiver<Cmd>, ev: &SyncSender<Ev>);
}

/// A fragment (or a whole track) being decoded, its frames on its own timeline.
#[cfg(any(windows, target_vendor = "apple"))]
trait Segment {
    fn size(&self) -> (u32, u32);
    fn hardware(&self) -> bool;
    /// The next frames from the one covering `t` on (the caller skips the frames before it).
    fn seek(&mut self, t: f64);
    /// The next frame, skipping the frames that end before `skip` (cleared at the first one kept); Ok(None) at the end.
    fn next(&mut self, skip: &mut Option<f64>) -> Result<Option<Frame>, String>;
}

/// A frame to the element, waiting while its channel is full; a command meanwhile drops the frame and is returned.
/// Err: the element is gone.
#[cfg(any(windows, target_vendor = "apple"))]
fn send_frame(ev: &SyncSender<Ev>, cmd: &Receiver<Cmd>, mut msg: Ev) -> Result<Option<Cmd>, ()> {
    use std::sync::mpsc::TrySendError;
    loop {
        match ev.try_send(msg) {
            Ok(()) => return Ok(None),
            Err(TrySendError::Disconnected(_)) => return Err(()),
            Err(TrySendError::Full(m)) => {
                msg = m;
                if let Ok(c) = cmd.recv_timeout(std::time::Duration::from_millis(4)) {
                    return Ok(Some(c));
                }
            }
        }
    }
}

/// A seek this far past the download makes a range request from its fragment's sidx subsegment, as a <video> does.
#[cfg(any(windows, target_vendor = "apple"))]
const RANGE_AHEAD: u64 = 2 << 20;

/// A download decoded as it arrives (BeatLeader's YouTube proxy serves fragmented MP4s, which Media Foundation's MP4
/// source does not read): fragments indexed as their bytes come, each decoded as a segment of its own with its frames
/// moved onto the video's timeline; a seek opens the fragment holding its target once its bytes are in. A file that is
/// not fragmented decodes whole once it is in.
#[cfg(any(windows, target_vendor = "apple"))]
fn stream<F: Fragments>(
    rx: Receiver<crate::net::Stream>,
    opener: Option<crate::net::Opener>,
    cmd: Receiver<Cmd>,
    ev: &SyncSender<Ev>,
    dec: &mut F,
) {
    use crate::mp4::Fragmented;
    use crate::net::Stream;
    let (mut buf, mut index, mut done) = (Vec::<u8>::new(), Fragmented::default(), false);
    // fragments go by time: the next one is the one after `next_at` (s)
    let (mut gen, mut target, mut next_at, mut ended, mut opened) =
        (0u32, None::<f64>, 0.0f64, false, false);
    // a far seek's range request: its news, its bytes (from file offset `shift`), their index, its start
    let mut range: Option<(Receiver<Stream>, Vec<u8>, Fragmented, std::time::Instant)> = None;
    // the fragment being read: its start (s), its segment
    let mut cur: Option<(f64, F::Seg)> = None;
    let mut skip: Option<f64> = None;
    loop {
        // the download's news (waiting for bytes when nothing can decode)
        let waiting = cur.is_none() && !done && range.is_none();
        let mut first = true;
        loop {
            let got = if waiting && first {
                rx.recv_timeout(std::time::Duration::from_millis(5)).ok()
            } else {
                rx.try_recv().ok()
            };
            first = false;
            match got {
                Some(Stream::Data(d)) => buf.extend_from_slice(&d),
                Some(Stream::Done {
                    from,
                    status,
                    ms,
                    bytes,
                }) => {
                    done = true;
                    let _ = ev.send(Ev::Downloaded(from, status, ms, bytes));
                }
                Some(Stream::Failed {
                    status,
                    message,
                    refusal,
                }) => {
                    let why = match status {
                        Some(404) => "the proxy has no such video".to_owned(),
                        Some(s) if !(200..300).contains(&s) => format!("HTTP {s} ({message})"),
                        _ => message,
                    };
                    let _ = ev.send(match refusal {
                        Some(r) => Ev::Refused(r),
                        None => Ev::Failed(why),
                    });
                    return;
                }
                None => break,
            }
        }
        if let Err(e) = index.feed(&buf) {
            let _ = ev.send(Ev::Failed(format!("the video cannot be read ({e})")));
            return;
        }
        // the range's news; dropped once the download reached its bytes, or on its failure
        if let Some((rrx, rbuf, ridx, _)) = &mut range {
            let mut drop_it = false;
            while let Ok(m) = rrx.try_recv() {
                match m {
                    Stream::Data(d) => rbuf.extend_from_slice(&d),
                    Stream::Done { .. } => {}
                    Stream::Failed { message, .. } => {
                        eprintln!(
                            "video: the range request failed ({message}): waiting for the download"
                        );
                        drop_it = true;
                        break;
                    }
                }
            }
            if !drop_it && ridx.feed(rbuf).is_err() {
                drop_it = true;
            }
            if drop_it || buf.len() as u64 >= ridx.shift + rbuf.len() as u64 {
                range = None;
            }
        }
        if index.progressive {
            // not fragmented: the whole file, once it is in
            if !done {
                if let Ok(Cmd::Stop) = cmd.try_recv() {
                    return;
                }
                continue;
            }
            dec.whole(std::mem::take(&mut buf), cmd, ev);
            return;
        }
        // the commands: a stop, the latest seek
        let mut c = if ended && cur.is_none() && done {
            cmd.recv().ok().or(Some(Cmd::Stop))
        } else {
            cmd.try_recv().ok()
        };
        while let Some(x) = c {
            match x {
                Cmd::Stop => return,
                Cmd::Seek(t, g) => {
                    gen = g;
                    target = Some(t);
                    cur = None;
                    ended = false;
                }
            }
            c = cmd.try_recv().ok();
        }
        // a seek far past the download: a range request from its subsegment
        if let (Some(t), Some(op)) = (target, opener.as_ref()) {
            let have = index.frags.iter().any(|f| t < f.end)
                || range
                    .as_ref()
                    .is_some_and(|r| r.2.frags.iter().any(|f| t >= f.start - 1e-3 && t < f.end));
            if !have && !done {
                if let Some(&(_, _, off, _)) =
                    index.sidx.iter().find(|s| t < s.1).or(index.sidx.last())
                {
                    let coming = range.as_ref().is_some_and(|r| {
                        off >= r.2.shift && off <= r.2.shift + r.1.len() as u64 + RANGE_AHEAD
                    });
                    if off > buf.len() as u64 + RANGE_AHEAD && !coming {
                        println!(
                            "{}",
                            serde_json::json!({"event": "videoRange", "t": t, "from": off, "downloaded": buf.len()})
                        );
                        range = Some((
                            op.open(off),
                            Vec::new(),
                            index.range(off),
                            std::time::Instant::now(),
                        ));
                    }
                }
            }
        }
        // the fragment holding the seek's target, else the next one by time (the download's or the range's)
        if cur.is_none() {
            let in_range = |t: f64, by_end: bool| {
                range.as_ref().and_then(|r| {
                    r.2.frags.iter().position(|f| {
                        if by_end {
                            f.end > t + 1e-4
                        } else {
                            t >= f.start - 1e-3 && t < f.end
                        }
                    })
                })
            };
            let pick: Option<(bool, usize)> = match target {
                Some(t) => index
                    .frags
                    .iter()
                    .position(|f| t < f.end)
                    .map(|k| (false, k))
                    .or_else(|| in_range(t, false).map(|k| (true, k)))
                    .or_else(|| {
                        (done && !index.frags.is_empty()).then(|| (false, index.frags.len() - 1))
                    }),
                None => index
                    .frags
                    .iter()
                    .position(|f| f.end > next_at + 1e-4)
                    .map(|k| (false, k))
                    .or_else(|| in_range(next_at, true).map(|k| (true, k))),
            };
            let Some((from_range, k)) = pick else {
                if done
                    && target.is_none()
                    && index.frags.last().is_none_or(|f| next_at >= f.end - 1e-4)
                    && !ended
                {
                    ended = true;
                    if ev.send(Ev::End(gen)).is_err() {
                        return;
                    }
                }
                continue;
            };
            let seg_at = std::time::Instant::now();
            let seg = match (&range, from_range) {
                (Some((_, rbuf, ridx, at)), true) => {
                    if ridx.frags.len() == 1 && k == 0 {
                        println!(
                            "{}",
                            serde_json::json!({"event": "videoRangeFirst", "ms": (at.elapsed().as_secs_f64() * 10000.0).round() / 10.0, "start": ridx.frags[0].start})
                        );
                    }
                    dec.open(ridx, &buf, rbuf, k)
                }
                _ => dec.open(&index, &buf, &buf, k),
            };
            let mut r = match seg {
                Ok(r) => r,
                Err(e) => {
                    let _ = ev.send(Ev::Failed(e));
                    return;
                }
            };
            let (f_start, f_end) = match (&range, from_range) {
                (Some((_, _, ridx, _)), true) => (ridx.frags[k].start, ridx.frags[k].end),
                _ => (index.frags[k].start, index.frags[k].end),
            };
            STATS.add(3, seg_at.elapsed());
            if !opened {
                opened = true;
                let duration = if index.duration > 0.0 {
                    index.duration
                } else {
                    index.frags.last().map_or(0.0, |f| f.end)
                };
                let (width, height) = r.size();
                if ev
                    .send(Ev::Opened {
                        width,
                        height,
                        duration,
                        hardware: r.hardware(),
                    })
                    .is_err()
                {
                    return;
                }
            }
            let start = f_start;
            if let Some(t) = target.take() {
                r.seek(t - start);
                skip = Some(t - start);
            }
            cur = Some((start, r));
            next_at = f_end;
        }
        let Some((start, r)) = &mut cur else { continue };
        let start = *start;
        match r.next(&mut skip) {
            Ok(Some(mut f)) => {
                f.ts += start;
                match send_frame(ev, &cmd, Ev::Frame(gen, f)) {
                    Err(()) => return,
                    Ok(Some(Cmd::Stop)) => return,
                    Ok(Some(Cmd::Seek(t, g))) => {
                        gen = g;
                        target = Some(t);
                        cur = None;
                        ended = false;
                    }
                    Ok(None) => {}
                }
            }
            // this fragment's end: on to the next
            Ok(None) => cur = None,
            Err(e) => {
                let _ = ev.send(Ev::Failed(e));
                return;
            }
        }
    }
}

#[cfg(windows)]
fn decode_modes(input: Input, cmd: Receiver<Cmd>, ev: SyncSender<Ev>, modes: &[bool]) {
    use windows::Win32::Media::MediaFoundation::{
        MFShutdown, MFStartup, MFSTARTUP_NOSOCKET, MF_VERSION,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    let ev2 = ev.clone();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) {
            let _ = ev.send(Ev::Failed(format!("Media Foundation: {e}")));
            return;
        }
        let input = match input {
            Input::Stream(rx, opener) => {
                stream(rx, opener, cmd, &ev, &mut mf::MfFragments::new(modes));
                let _ = MFShutdown();
                CoUninitialize();
                return;
            }
            other => other,
        };
        let mut last = None;
        let mut reader = None;
        for &hw in modes {
            match mf::Reader::open(&input, hw) {
                Ok(r) => {
                    reader = Some(r);
                    break;
                }
                Err(e) => last = Some(e),
            }
        }
        match reader {
            Some(r) => r.run(cmd, ev),
            None => {
                let _ = ev.send(Ev::Failed(format!(
                    "the video cannot be opened ({})",
                    last.map_or_else(String::new, |e| e.to_string())
                )));
            }
        }
        let _ = MFShutdown();
        CoUninitialize();
    }));
    if let Err(p) = r {
        panicked(&ev2, p);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// `BSR_TEST_VIDEO=<mp4> cargo test --release -p bsr-app -- --ignored decodes`: each decoder mode (hardware /
    /// software) on each kind of input: the open, the first frames, a seek's landing.
    #[test]
    #[ignore]
    fn decodes_a_file() {
        let path =
            PathBuf::from(std::env::var("BSR_TEST_VIDEO").expect("BSR_TEST_VIDEO names an MP4"));
        for hw in [true, false] {
            for bytes in ["file", "bytes", "remux", "stream"] {
                let input = match bytes {
                    "file" => Input::File(path.clone()),
                    "bytes" => Input::Bytes(std::fs::read(&path).unwrap()),
                    // ~4.3 MB/s, a typical link to the proxy
                    "stream" => {
                        let raw = std::fs::read(&path).unwrap();
                        let (tx, rx) = channel();
                        std::thread::spawn(move || {
                            for c in raw.chunks(256 << 10) {
                                if tx.send(crate::net::Stream::Data(c.to_vec())).is_err() {
                                    return;
                                }
                                std::thread::sleep(Duration::from_millis(60));
                            }
                            let _ = tx.send(crate::net::Stream::Done {
                                from: "test",
                                status: Some(200),
                                ms: 0.0,
                                bytes: raw.len(),
                            });
                        });
                        Input::Stream(rx, None)
                    }
                    _ => {
                        let raw = std::fs::read(&path).unwrap();
                        let t = Instant::now();
                        let out = crate::mp4::defragment(&raw).expect("a fragmented MP4");
                        println!(
                            "defragment: {} -> {} bytes in {:?}",
                            raw.len(),
                            out.len(),
                            t.elapsed()
                        );
                        Input::Bytes(out)
                    }
                };
                let (cmd, cmd_rx) = channel();
                let (ev_tx, ev) = sync_channel(8);
                let t0 = Instant::now();
                std::thread::spawn(move || decode_modes(input, cmd_rx, ev_tx, &[hw]));
                let mut log = Vec::new();
                let mut frames = 0;
                let mut seeked = false;
                while t0.elapsed() < Duration::from_secs(15) {
                    match ev.recv_timeout(Duration::from_millis(100)) {
                        Ok(Ev::Opened {
                            width,
                            height,
                            duration,
                            hardware,
                        }) => log.push(format!(
                            "opened {width}x{height} {duration:.2} s hw {hardware} at {:?}",
                            t0.elapsed()
                        )),
                        Ok(Ev::Frame(g, f)) => {
                            frames += 1;
                            if frames <= 2 || g == 1 {
                                log.push(format!(
                                    "frame gen {g} ts {:.3} dur {:.3} px0 {:?} at {:?}",
                                    f.ts,
                                    f.dur,
                                    &f.rgba[..4],
                                    t0.elapsed()
                                ));
                            }
                            if g == 1 {
                                break;
                            }
                            if frames == 3 && !seeked {
                                seeked = true;
                                let _ = cmd.send(Cmd::Seek(60.0, 1));
                            }
                        }
                        Ok(Ev::End(g)) => log.push(format!("end gen {g}")),
                        Ok(Ev::Downloaded(..)) => {
                            log.push(format!("downloaded at {:?}", t0.elapsed()))
                        }
                        Ok(Ev::Failed(e) | Ev::Refused(e)) => {
                            log.push(format!("failed: {e}"));
                            break;
                        }
                        Err(_) => {}
                    }
                }
                let _ = cmd.send(Cmd::Stop);
                println!(
                    "hw {hw} bytes {bytes}: {} frames in {:?}: {}",
                    frames,
                    t0.elapsed(),
                    log.join(" | ")
                );
            }
        }
    }

    /// `BSR_TEST_VIDEO=<mp4> cargo test --release -p bsr-app -- --ignored orders`: the RGBA output (ABGR32) and RGB32
    /// swapped give the same frames, hardware and software.
    #[test]
    #[ignore]
    fn orders_agree() {
        use std::sync::atomic::Ordering::Relaxed;
        use windows::Win32::Media::MediaFoundation::{MFStartup, MFSTARTUP_NOSOCKET, MF_VERSION};
        let path =
            PathBuf::from(std::env::var("BSR_TEST_VIDEO").expect("BSR_TEST_VIDEO names an MP4"));
        let raw = std::fs::read(&path).unwrap();
        let bytes = crate::mp4::defragment(&raw).unwrap_or(raw);
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).unwrap();
        }
        for hw in [true, false] {
            let mut got = Vec::new();
            for force in [false, true] {
                FORCE_BGRA.store(force, Relaxed);
                let r = unsafe { mf::Reader::open(&Input::Bytes(bytes.clone()), hw) }
                    .expect("the reader opens");
                let mut skip = Some(10.0);
                let first = unsafe { r.next(&mut skip) }.unwrap().expect("a frame");
                let (copy0, n0) = (STATS.0[2].load(Relaxed), STATS.0[4].load(Relaxed));
                let mut kept = Vec::new();
                for _ in 0..60 {
                    match unsafe { r.next(&mut None) }.unwrap() {
                        // some frames alive at once, as in the element's queue
                        Some(f) => {
                            kept.push(f);
                            if kept.len() > 6 {
                                kept.remove(0);
                            }
                        }
                        None => break,
                    }
                }
                let n = (STATS.0[4].load(Relaxed) - n0).max(1);
                let copy_ms = (STATS.0[2].load(Relaxed) - copy0) as f64 / 1e6 / n as f64;
                let alpha = first.rgba.chunks_exact(4).map(|p| p[3]).min();
                // the colour values' span: 16-235 or 0-255
                let rgb = first.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]);
                let (lo, hi) = rgb.fold((255u8, 0u8), |(lo, hi), v| (lo.min(v), hi.max(v)));
                println!("hw {hw} force_bgra {force}: rgba_out {} {}x{} first ts {:.3} alpha min {alpha:?} rgb {lo}..{hi} px0 {:?}; copy {copy_ms:.3} ms per frame over {n}", r.rgba_out, r.width, r.height, first.ts, &first.rgba[..4]);
                got.push((r.rgba_out, first.ts, first.rgba.clone()));
            }
            FORCE_BGRA.store(false, Relaxed);
            let (a, b) = (&got[0], &got[1]);
            let max = a.2.iter().zip(&b.2).map(|(x, y)| x.abs_diff(*y)).max();
            let differ = a.2.iter().zip(&b.2).filter(|(x, y)| x != y).count();
            println!(
                "hw {hw}: rgba_out {} vs {}: same ts {}, {differ} bytes of {} differ (max {max:?})",
                a.0,
                b.0,
                a.1 == b.1,
                a.2.len()
            );
            assert_eq!(a.1, b.1);
            assert!(max.unwrap_or(0) <= 2, "the two orders give other pixels");
        }
    }
}

#[cfg(windows)]
mod mf {
    use super::{Cmd, Ev, Frame, Input};
    use std::sync::mpsc::{Receiver, SyncSender};
    use windows::core::{Interface, HSTRING, PCWSTR};
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11Multithread, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
    };
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::UI::Shell::SHCreateMemStream;

    /// A D3D11 device (video support, multithread-protected) and its DXGI device manager, shared by a decoder's
    /// segment readers.
    pub struct Hw {
        _device: ID3D11Device,
        manager: IMFDXGIDeviceManager,
    }

    impl Hw {
        pub unsafe fn new() -> windows::core::Result<Hw> {
            unsafe {
                let mut d: Option<ID3D11Device> = None;
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut d),
                    None,
                    None,
                )?;
                let d = d.ok_or_else(windows::core::Error::empty)?;
                if let Ok(m) = d.cast::<ID3D11Multithread>() {
                    let _ = m.SetMultithreadProtected(true);
                }
                let mut token = 0u32;
                let mut manager: Option<IMFDXGIDeviceManager> = None;
                MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
                let manager = manager.ok_or_else(windows::core::Error::empty)?;
                manager.ResetDevice(&d, token)?;
                Ok(Hw {
                    _device: d,
                    manager,
                })
            }
        }
    }

    pub struct Reader {
        reader: IMFSourceReader,
        pub width: u32,
        pub height: u32,
        duration: f64,
        pub hardware: bool,
        /// R G B A in memory (ABGR32), else B G R X (RGB32, swapped here).
        pub rgba_out: bool,
        // a whole file's reader keeps its own hardware device alive
        _hw: Option<Hw>,
    }

    const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

    /// mfapi.h's MFVideoFormat_ABGR32 (D3DFMT_A8B8G8R8: R G B A in memory; Windows 10+), missing from the windows crate.
    #[allow(non_upper_case_globals)]
    const MFVideoFormat_ABGR32: windows::core::GUID =
        windows::core::GUID::from_u128(0x00000020_0000_0010_8000_00aa00389b71);

    thread_local! {
        /// One video per decode thread.
        static POOL: super::Pool = super::Pool::default();
    }

    static OUT_LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    impl Reader {
        pub unsafe fn open(input: &Input, hardware: bool) -> windows::core::Result<Reader> {
            unsafe {
                let hw = if hardware { Some(Hw::new()?) } else { None };
                let mut r = Self::open_with(input, hw.as_ref())?;
                r._hw = hw;
                Ok(r)
            }
        }

        /// `hw` None: software decoding.
        pub unsafe fn open_with(input: &Input, hw: Option<&Hw>) -> windows::core::Result<Reader> {
            unsafe {
                let mut attrs: Option<IMFAttributes> = None;
                MFCreateAttributes(&mut attrs, 4)?;
                let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
                let hardware = hw.is_some();
                if let Some(h) = hw {
                    attrs.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &h.manager)?;
                    attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
                    attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
                } else {
                    attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
                }
                let reader = match input {
                    Input::File(p) => {
                        MFCreateSourceReaderFromURL(&HSTRING::from(p.as_os_str()), &attrs)?
                    }
                    Input::Bytes(b) | Input::Clip(b, _) => {
                        let stream =
                            SHCreateMemStream(Some(b)).ok_or_else(windows::core::Error::empty)?;
                        let bs = MFCreateMFByteStreamOnStream(&stream)?;
                        // the source resolver's content type: MP4 unless a Vivify clip says WebM
                        let mime = match input {
                            Input::Clip(_, kind) if kind.eq_ignore_ascii_case("webm") => {
                                "video/webm\0"
                            }
                            _ => "video/mp4\0",
                        };
                        if let Ok(a) = bs.cast::<IMFAttributes>() {
                            let mime: Vec<u16> = mime.encode_utf16().collect();
                            let _ = a.SetString(&MF_BYTESTREAM_CONTENT_TYPE, PCWSTR(mime.as_ptr()));
                        }
                        MFCreateSourceReaderFromByteStream(&bs, &attrs)?
                    }
                    Input::Stream(..) => return Err(windows::core::Error::empty()),
                };
                reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
                reader.SetStreamSelection(VIDEO, true)?;
                // RGBA where the video processor gives it (the hardware path's D3D11 one), else RGB32
                let output = |subtype: &windows::core::GUID,
                              full_range: bool|
                 -> windows::core::Result<IMFMediaType> {
                    let t = MFCreateMediaType()?;
                    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                    t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                    if full_range {
                        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_0_255.0 as u32)?;
                    }
                    Ok(t)
                };
                let force_bgra = super::FORCE_BGRA.load(std::sync::atomic::Ordering::Relaxed);
                let mut rgba_out = false;
                if !force_bgra {
                    // the full 0-255 range, as RGB32 gives by default: the D3D11 video processor's ABGR32 is 16-235
                    // without it
                    rgba_out = reader
                        .SetCurrentMediaType(VIDEO, None, &output(&MFVideoFormat_ABGR32, true)?)
                        .is_ok();
                }
                if !rgba_out {
                    reader.SetCurrentMediaType(
                        VIDEO,
                        None,
                        &output(&MFVideoFormat_RGB32, false)?,
                    )?;
                }
                let cur = reader.GetCurrentMediaType(VIDEO)?;
                rgba_out = rgba_out
                    && cur
                        .GetGUID(&MF_MT_SUBTYPE)
                        .is_ok_and(|g| g == MFVideoFormat_ABGR32);
                let size = cur.GetUINT64(&MF_MT_FRAME_SIZE)?;
                let (width, height) = ((size >> 32) as u32, size as u32);
                let duration = reader
                    .GetPresentationAttribute(
                        MF_SOURCE_READER_MEDIASOURCE.0 as u32,
                        &MF_PD_DURATION,
                    )
                    .ok()
                    .and_then(|p: PROPVARIANT| u64::try_from(&p).ok())
                    .map_or(0.0, |d| d as f64 / 1e7);
                Ok(Reader {
                    reader,
                    width,
                    height,
                    duration,
                    hardware,
                    rgba_out,
                    _hw: None,
                })
            }
        }

        /// SetCurrentPosition in s.
        pub unsafe fn seek(&self, t: f64) -> windows::core::Result<()> {
            unsafe {
                let pv = PROPVARIANT::from((t.max(0.0) * 1e7).round() as i64);
                self.reader
                    .SetCurrentPosition(&windows::core::GUID::zeroed(), &pv)
            }
        }

        /// As Segment::next, on the file's own timeline.
        pub unsafe fn next(&self, skip: &mut Option<f64>) -> windows::core::Result<Option<Frame>> {
            unsafe {
                loop {
                    let (mut flags, mut ts) = (0u32, 0i64);
                    let mut sample: Option<IMFSample> = None;
                    let read_at = std::time::Instant::now();
                    self.reader.ReadSample(
                        VIDEO,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut ts),
                        Some(&mut sample),
                    )?;
                    if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                        return Err(windows::core::Error::new(
                            windows::core::HRESULT(-1),
                            format!("the stream failed (flags {flags:#x})"),
                        ));
                    }
                    if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                        return Ok(None);
                    }
                    let Some(sample) = sample else { continue };
                    super::STATS.add(0, read_at.elapsed());
                    let t = ts as f64 / 1e7;
                    let dur = sample
                        .GetSampleDuration()
                        .map_or(1.0 / 30.0, |d| d as f64 / 1e7);
                    if let Some(s) = *skip {
                        if t + dur <= s + 1e-4 {
                            continue;
                        }
                        *skip = None;
                    }
                    return self.frame(&sample, t, dur).map(Some);
                }
            }
        }

        unsafe fn frame(
            &self,
            sample: &IMFSample,
            ts: f64,
            dur: f64,
        ) -> windows::core::Result<Frame> {
            unsafe {
                let pool = POOL.with(super::Pool::clone);
                let rgba = self.pixels(sample, &pool)?;
                Ok(Frame {
                    ts,
                    dur,
                    width: self.width,
                    height: self.height,
                    rgba,
                    pool: Some(pool),
                })
            }
        }

        /// A sample's pixels as RGBA rows, read by the 2D buffer's pitch.
        unsafe fn pixels(
            &self,
            sample: &IMFSample,
            pool: &super::Pool,
        ) -> windows::core::Result<Vec<u8>> {
            unsafe {
                let (w, h) = (self.width as usize, self.height as usize);
                let lock_at = std::time::Instant::now();
                let mut out = pool.take(w * h * 4);
                let buf = sample.ConvertToContiguousBuffer()?;
                let rgba_out = self.rgba_out;
                let copy = |p: *const u8, pitch: isize, out: &mut Vec<u8>| {
                    // the lock's wait (the frame's way from the GPU) apart from the copy
                    super::STATS.add(1, lock_at.elapsed());
                    let sw = std::time::Instant::now();
                    if rgba_out && pitch == (w * 4) as isize {
                        out.copy_from_slice(std::slice::from_raw_parts(p, w * h * 4));
                    } else {
                        for y in 0..h {
                            let row =
                                std::slice::from_raw_parts(p.offset(pitch * y as isize), w * 4);
                            let o = &mut out[y * w * 4..(y + 1) * w * 4];
                            if rgba_out {
                                o.copy_from_slice(row);
                            } else {
                                super::bgrx_to_rgba(row, o);
                            }
                        }
                    }
                    super::STATS.add(2, sw.elapsed());
                    if rgba_out {
                        super::STATS.0[5].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    // the process's first frame: its order and its first row's alpha
                    if !OUT_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                        let a = out[..w * 4].chunks_exact(4).map(|p| p[3]);
                        let (lo, hi) = a.fold((255u8, 0u8), |(lo, hi), x| (lo.min(x), hi.max(x)));
                        println!(
                            "{}",
                            serde_json::json!({"event": "videoOut", "order": if rgba_out { "rgba" } else { "bgrx" }, "pitch": pitch, "width": w, "alpha": [lo, hi], "px0": &out[..4]})
                        );
                    }
                };
                if let Ok(b2) = buf.cast::<IMF2DBuffer>() {
                    let mut p = std::ptr::null_mut();
                    let mut pitch = 0i32;
                    b2.Lock2D(&mut p, &mut pitch)?;
                    copy(p, pitch as isize, &mut out);
                    b2.Unlock2D()?;
                } else {
                    let mut p = std::ptr::null_mut();
                    let mut len = 0u32;
                    buf.Lock(&mut p, None, Some(&mut len))?;
                    if (len as usize) >= w * h * 4 {
                        copy(p, (w * 4) as isize, &mut out);
                    }
                    buf.Unlock()?;
                }
                Ok(out)
            }
        }

        /// The decode loop, until Stop or the element is gone.
        pub unsafe fn run(self, cmd: Receiver<Cmd>, ev: SyncSender<Ev>) {
            unsafe {
                if ev
                    .send(Ev::Opened {
                        width: self.width,
                        height: self.height,
                        duration: self.duration,
                        hardware: self.hardware,
                    })
                    .is_err()
                {
                    return;
                }
                let (mut gen, mut skip, mut ended) = (0u32, None::<f64>, false);
                loop {
                    // the commands first (a stop, the latest seek)
                    let next = if ended {
                        match cmd.recv() {
                            Ok(c) => Some(c),
                            // the element is gone
                            Err(_) => return,
                        }
                    } else {
                        cmd.try_recv().ok()
                    };
                    let mut c = next;
                    while let Some(x) = c {
                        match x {
                            Cmd::Stop => return,
                            Cmd::Seek(t, g) => {
                                if let Err(e) = self.seek(t) {
                                    let _ = ev.send(Ev::Failed(format!("seek: {e}")));
                                    return;
                                }
                                gen = g;
                                skip = Some(t);
                                ended = false;
                            }
                        }
                        c = cmd.try_recv().ok();
                    }
                    if ended {
                        continue;
                    }
                    let (mut flags, mut ts) = (0u32, 0i64);
                    let mut sample: Option<IMFSample> = None;
                    let read_at = std::time::Instant::now();
                    if let Err(e) = self.reader.ReadSample(
                        VIDEO,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut ts),
                        Some(&mut sample),
                    ) {
                        let _ = ev.send(Ev::Failed(format!("decode: {e}")));
                        return;
                    }
                    if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                        let _ =
                            ev.send(Ev::Failed(format!("the stream failed (flags {flags:#x})")));
                        return;
                    }
                    if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                        ended = true;
                        if ev.send(Ev::End(gen)).is_err() {
                            return;
                        }
                        continue;
                    }
                    let Some(sample) = sample else { continue };
                    super::STATS.add(0, read_at.elapsed());
                    let t = ts as f64 / 1e7;
                    let dur = sample
                        .GetSampleDuration()
                        .map_or(1.0 / 30.0, |d| d as f64 / 1e7);
                    // a seek's frames that end before its target are not converted
                    if let Some(s) = skip {
                        if t + dur <= s + 1e-4 {
                            continue;
                        }
                        skip = None;
                    }
                    let frame = match self.frame(&sample, t, dur) {
                        Ok(f) => f,
                        Err(e) => {
                            let _ = ev.send(Ev::Failed(format!("frame: {e}")));
                            return;
                        }
                    };
                    match super::send_frame(&ev, &cmd, Ev::Frame(gen, frame)) {
                        Err(()) | Ok(Some(Cmd::Stop)) => return,
                        Ok(Some(Cmd::Seek(t, g))) => {
                            if self.seek(t).is_err() {
                                return;
                            }
                            gen = g;
                            skip = Some(t);
                        }
                        Ok(None) => {}
                    }
                }
            }
        }
    }

    /// Each fragment as a progressive file of its own, read on one hardware device shared by the fragments' readers
    /// (software without one); a file that is not fragmented whole, hardware first.
    pub struct MfFragments {
        hw: Option<Hw>,
        modes: Vec<bool>,
    }

    impl MfFragments {
        pub fn new(modes: &[bool]) -> MfFragments {
            // SAFETY: a D3D11 device made on this thread (COM and Media Foundation started by the caller)
            let hw = if modes.contains(&true) {
                unsafe { Hw::new() }.ok()
            } else {
                None
            };
            MfFragments {
                hw,
                modes: modes.to_vec(),
            }
        }
    }

    impl super::Fragments for MfFragments {
        type Seg = Reader;

        fn open(
            &mut self,
            index: &crate::mp4::Fragmented,
            head: &[u8],
            data: &[u8],
            k: usize,
        ) -> Result<Reader, String> {
            let seg = index
                .segment_of(head, data, k)
                .ok_or_else(|| format!("fragment {k} cannot be read"))?;
            let input = Input::Bytes(seg);
            // SAFETY: readers on this thread's Media Foundation, the shared device alive with self
            unsafe {
                self.hw
                    .as_ref()
                    .and_then(|h| Reader::open_with(&input, Some(h)).ok())
                    .map(Ok)
                    .unwrap_or_else(|| Reader::open_with(&input, None))
            }
            .map_err(|e| format!("fragment {k}: {e}"))
        }

        fn whole(&mut self, bytes: Vec<u8>, cmd: Receiver<Cmd>, ev: &SyncSender<Ev>) {
            let input = Input::Bytes(bytes);
            // SAFETY: as above
            match self
                .modes
                .iter()
                .find_map(|&h| unsafe { Reader::open(&input, h) }.ok())
            {
                Some(r) => unsafe { r.run(cmd, ev.clone()) },
                None => {
                    let _ = ev.send(Ev::Failed("the video cannot be opened".into()));
                }
            }
        }
    }

    impl super::Segment for Reader {
        fn size(&self) -> (u32, u32) {
            (self.width, self.height)
        }

        fn hardware(&self) -> bool {
            self.hardware
        }

        fn seek(&mut self, t: f64) {
            // SAFETY: the reader's own source, on its thread
            let _ = unsafe { Reader::seek(self, t) };
        }

        fn next(&mut self, skip: &mut Option<f64>) -> Result<Option<Frame>, String> {
            // SAFETY: as above
            unsafe { Reader::next(self, skip) }.map_err(|e| format!("decode: {e}"))
        }
    }
}
