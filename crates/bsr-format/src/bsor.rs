//! BSOR replays (BeatLeader's open replay format): magic, version byte 1, then sections (a type byte and its
//! content, no length). Little-endian; strings are an i32 byte length and UTF-8.
//!
//! [`decode`] reads a whole file, [`BsorStream`] one pushed in chunks, [`encode`] writes one. [`decode_head`], [`FrameReader`] and
//! [`decode_tail`] serve range-request streaming (head and tail fetched first, the frames streamed in between).

use std::fmt;

mod write;

pub use write::{encode, encode_frames, encode_heights, encode_info, encode_notes};

pub const MAGIC: i32 = 0x442d_3d69;
pub const FRAME_SIZE: usize = 92;

const SECTION_INFO: u8 = 0;
const SECTION_FRAMES: u8 = 1;
const SECTION_NOTES: u8 = 2;
const SECTION_WALLS: u8 = 3;
const SECTION_HEIGHTS: u8 = 4;
const SECTION_PAUSES: u8 = 5;
const SECTION_OFFSETS: u8 = 6;
const SECTION_CUSTOM_DATA: u8 = 7;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub position: Vec3,
    pub rotation: Quat,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReplayInfo {
    pub version: String,
    pub game_version: String,
    pub timestamp: String,
    pub player_id: String,
    pub player_name: String,
    pub platform: String,
    pub tracking_system: String,
    pub hmd: String,
    pub controller: String,
    pub hash: String,
    pub song_name: String,
    pub mapper: String,
    pub difficulty: String,
    pub score: i32,
    pub mode: String,
    pub environment: String,
    pub modifiers: String,
    pub jump_distance: f32,
    pub left_handed: bool,
    pub height: f32,
    pub start_time: f32,
    pub fail_time: f32,
    pub speed: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub time: f32,
    pub fps: i32,
    pub head: Pose,
    pub left: Pose,
    pub right: Pose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteEventType {
    Good,
    Bad,
    Miss,
    Bomb,
    Other(i32),
}

impl NoteEventType {
    pub fn from_raw(v: i32) -> NoteEventType {
        match v {
            0 => NoteEventType::Good,
            1 => NoteEventType::Bad,
            2 => NoteEventType::Miss,
            3 => NoteEventType::Bomb,
            v => NoteEventType::Other(v),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NoteCutInfo {
    pub speed_ok: bool,
    pub direction_ok: bool,
    pub saber_type_ok: bool,
    pub was_cut_too_soon: bool,
    pub saber_speed: f32,
    pub saber_dir: Vec3,
    pub saber_type: i32,
    pub time_deviation: f32,
    pub cut_dir_deviation: f32,
    pub cut_point: Vec3,
    pub cut_normal: Vec3,
    pub cut_distance_to_center: f32,
    pub cut_angle: f32,
    pub before_cut_rating: f32,
    pub after_cut_rating: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteEvent {
    /// Scoring type, line index, layer, color and cut direction packed in decimal digits.
    pub note_id: i32,
    pub event_time: f32,
    pub spawn_time: f32,
    pub event_type: NoteEventType,
    /// Good and bad cuts only.
    pub cut: Option<NoteCutInfo>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WallEvent {
    pub wall_id: i32,
    pub energy: f32,
    pub time: f32,
    pub spawn_time: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeightEvent {
    pub height: f32,
    pub time: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PauseEvent {
    pub duration: i64,
    pub time: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ControllerOffsets {
    pub left: Pose,
    pub right: Pose,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CustomDataEntry {
    pub key: String,
    pub data: Vec<u8>,
}

/// Everything after the frames section.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReplaySections {
    pub notes: Vec<NoteEvent>,
    pub walls: Vec<WallEvent>,
    pub heights: Vec<HeightEvent>,
    pub pauses: Vec<PauseEvent>,
    pub controller_offsets: Option<ControllerOffsets>,
    pub custom_data: Vec<CustomDataEntry>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Replay {
    pub info: ReplayInfo,
    /// See [`push_frame`].
    pub frames: Vec<Frame>,
    pub dropped_frames: usize,
    pub notes: Vec<NoteEvent>,
    pub walls: Vec<WallEvent>,
    pub heights: Vec<HeightEvent>,
    pub pauses: Vec<PauseEvent>,
    pub controller_offsets: Option<ControllerOffsets>,
    pub custom_data: Vec<CustomDataEntry>,
}

impl Replay {
    /// The last blob with the key.
    pub fn custom_data(&self, key: &str) -> Option<&[u8]> {
        self.custom_data.iter().rev().find(|e| e.key == key).map(|e| e.data.as_slice())
    }

    pub fn heart_beat(&self) -> Option<HeartBeatQuest> {
        decode_heart_beat(self.custom_data("HeartBeatQuest")?)
    }

    pub fn eye_tracking(&self) -> Option<EyeTracking> {
        decode_eye_tracking(self.custom_data("EyeTracking")?)
    }

    pub fn tricks(&self) -> Option<TricksReplay> {
        decode_tricks(self.custom_data("reesabers:tricks-replay")?)
    }

    fn apply_sections(&mut self, s: ReplaySections) {
        self.notes = s.notes;
        self.walls = s.walls;
        self.heights = s.heights;
        self.pauses = s.pauses;
        self.controller_offsets = s.controller_offsets;
        self.custom_data = s.custom_data;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BsorError {
    NotBsor,
    Truncated,
    BadString,
    /// The range-request layout needs the frames right after the info.
    FramesNotAfterInfo,
}

impl fmt::Display for BsorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BsorError::NotBsor => write!(f, "not a BSOR replay"),
            BsorError::Truncated => write!(f, "replay data ends inside a section"),
            BsorError::BadString => write!(f, "replay string could not be read"),
            BsorError::FramesNotAfterInfo => write!(f, "frames are not after the info"),
        }
    }
}

impl std::error::Error for BsorError {}

/// Out of data (more may arrive in a stream).
#[derive(Debug)]
struct Eof;

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Reader<'a> {
        Reader { buf, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], Eof> {
        if self.remaining() < n {
            return Err(Eof);
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8, Eof> {
        Ok(self.take(1)?[0])
    }

    fn bool(&mut self) -> Result<bool, Eof> {
        Ok(self.u8()? != 0)
    }

    fn i32(&mut self) -> Result<i32, Eof> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn i64(&mut self) -> Result<i64, Eof> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn f32(&mut self) -> Result<f32, Eof> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn i32_at(&self, at: usize) -> Result<i32, Eof> {
        if at + 4 > self.buf.len() {
            return Err(Eof);
        }
        Ok(i32::from_le_bytes(self.buf[at..at + 4].try_into().unwrap()))
    }

    fn vec3(&mut self) -> Result<Vec3, Eof> {
        Ok(Vec3 { x: self.f32()?, y: self.f32()?, z: self.f32()? })
    }

    fn quat(&mut self) -> Result<Quat, Eof> {
        Ok(Quat { x: self.f32()?, y: self.f32()?, z: self.f32()?, w: self.f32()? })
    }

    fn pose(&mut self) -> Result<Pose, Eof> {
        Ok(Pose { position: self.vec3()?, rotation: self.quat()? })
    }

    /// A length outside 0..=300 is a misaligned read (early mod versions): skip one byte and try again.
    fn string(&mut self) -> Result<String, Eof> {
        loop {
            let length = self.i32_at(self.pos)?;
            if !(0..=300).contains(&length) {
                self.pos += 1;
                continue;
            }
            let bytes = self.buf.get(self.pos + 4..self.pos + 4 + length as usize).ok_or(Eof)?;
            self.pos += 4 + length as usize;
            return Ok(String::from_utf8_lossy(bytes).into_owned());
        }
    }

    /// Some mod versions wrote the player name's length in UTF-16 units: the name is extended until the next i32 is
    /// a plausible length of the platform field ("steam" 5, "oculus" 6, "oculuspc" 8).
    fn name(&mut self) -> Result<String, Eof> {
        let length = self.i32_at(self.pos)?;
        let mut extra = 0i64;
        if length > 0 {
            loop {
                let at = self.pos as i64 + 4 + length as i64 + extra;
                let v = self.i32_at(at as usize)?;
                if v == 6 || v == 5 || v == 8 {
                    break;
                }
                extra += 1;
            }
        }
        let start = self.pos + 4;
        let end = (start as i64 + length as i64 + extra).max(start as i64) as usize;
        let bytes = self.buf.get(start..end).ok_or(Eof)?;
        let name = String::from_utf8_lossy(bytes).into_owned();
        // moves by 4 + length + extra even for a negative length
        let next = self.pos as i64 + 4 + length as i64 + extra;
        if next < 0 {
            return Err(Eof);
        }
        self.pos = next as usize;
        Ok(name)
    }
}

fn read_info(r: &mut Reader) -> Result<ReplayInfo, Eof> {
    Ok(ReplayInfo {
        version: r.string()?,
        game_version: r.string()?,
        timestamp: r.string()?,
        player_id: r.string()?,
        player_name: r.name()?,
        platform: r.string()?,
        tracking_system: r.string()?,
        hmd: r.string()?,
        controller: r.string()?,
        hash: r.string()?,
        song_name: r.string()?,
        mapper: r.string()?,
        difficulty: r.string()?,
        score: r.i32()?,
        mode: r.string()?,
        environment: r.string()?,
        modifiers: r.string()?,
        jump_distance: r.f32()?,
        left_handed: r.bool()?,
        height: r.f32()?,
        start_time: r.f32()?,
        fail_time: r.f32()?,
        speed: r.f32()?,
    })
}

fn read_frame(r: &mut Reader) -> Result<Frame, Eof> {
    Ok(Frame { time: r.f32()?, fps: r.i32()?, head: r.pose()?, left: r.pose()?, right: r.pose()? })
}

fn read_note(r: &mut Reader) -> Result<NoteEvent, Eof> {
    let note_id = r.i32()?;
    let event_time = r.f32()?;
    let spawn_time = r.f32()?;
    let event_type = NoteEventType::from_raw(r.i32()?);
    let cut = if matches!(event_type, NoteEventType::Good | NoteEventType::Bad) {
        Some(NoteCutInfo {
            speed_ok: r.bool()?,
            direction_ok: r.bool()?,
            saber_type_ok: r.bool()?,
            was_cut_too_soon: r.bool()?,
            saber_speed: r.f32()?,
            saber_dir: r.vec3()?,
            saber_type: r.i32()?,
            time_deviation: r.f32()?,
            cut_dir_deviation: r.f32()?,
            cut_point: r.vec3()?,
            cut_normal: r.vec3()?,
            cut_distance_to_center: r.f32()?,
            cut_angle: r.f32()?,
            before_cut_rating: r.f32()?,
            after_cut_rating: r.f32()?,
        })
    } else {
        None
    };
    Ok(NoteEvent { note_id, event_time, spawn_time, event_type, cut })
}

fn read_wall(r: &mut Reader) -> Result<WallEvent, Eof> {
    Ok(WallEvent { wall_id: r.i32()?, energy: r.f32()?, time: r.f32()?, spawn_time: r.f32()? })
}

fn read_height(r: &mut Reader) -> Result<HeightEvent, Eof> {
    Ok(HeightEvent { height: r.f32()?, time: r.f32()? })
}

fn read_pause(r: &mut Reader) -> Result<PauseEvent, Eof> {
    Ok(PauseEvent { duration: r.i64()?, time: r.f32()? })
}

fn read_offsets(r: &mut Reader) -> Result<ControllerOffsets, Eof> {
    Ok(ControllerOffsets { left: r.pose()?, right: r.pose()? })
}

fn read_custom_entry(r: &mut Reader) -> Result<CustomDataEntry, Eof> {
    let key = r.string()?;
    let len = r.i32()?;
    let data = r.take(len.max(0) as usize)?.to_vec();
    Ok(CustomDataEntry { key, data })
}

/// Drops frames at time 0 (recorded before the song started) and frames repeating the previous time (the replayer
/// pairs frames by time).
pub fn push_frame(frames: &mut Vec<Frame>, frame: Frame) -> bool {
    if frame.time != 0.0 && frames.last().is_none_or(|last| frame.time != last.time) {
        frames.push(frame);
        true
    } else {
        false
    }
}

fn read_list<T>(r: &mut Reader, item: fn(&mut Reader) -> Result<T, Eof>) -> Result<Vec<T>, Eof> {
    let count = r.i32()?.max(0) as usize;
    let mut out = Vec::with_capacity(count.min(r.remaining() / 4 + 1));
    for _ in 0..count {
        out.push(item(r)?);
    }
    Ok(out)
}

/// A section after the frames into `s`; None for any other kind.
fn read_tail_section(r: &mut Reader, kind: u8, s: &mut ReplaySections) -> Option<Result<(), Eof>> {
    Some(match kind {
        SECTION_NOTES => read_list(r, read_note).map(|v| s.notes = v),
        SECTION_WALLS => read_list(r, read_wall).map(|v| s.walls = v),
        SECTION_HEIGHTS => read_list(r, read_height).map(|v| s.heights = v),
        SECTION_PAUSES => read_list(r, read_pause).map(|v| s.pauses = v),
        SECTION_OFFSETS => read_offsets(r).map(|o| s.controller_offsets = Some(o)),
        SECTION_CUSTOM_DATA => read_list(r, read_custom_entry).map(|v| s.custom_data = v),
        _ => return None,
    })
}

pub fn decode(bytes: &[u8]) -> Result<Replay, BsorError> {
    let mut r = Reader::new(bytes);
    let magic = r.i32().map_err(|_| BsorError::NotBsor)?;
    let version = r.u8().map_err(|_| BsorError::NotBsor)?;
    if magic != MAGIC || version != 1 {
        return Err(BsorError::NotBsor);
    }
    let mut info = None;
    let mut replay = Replay::default();
    let mut sections = ReplaySections::default();
    // at most as many sections as there are types
    for _ in 0..=SECTION_CUSTOM_DATA {
        if r.remaining() == 0 {
            break;
        }
        let kind = r.u8().map_err(|_| BsorError::Truncated)?;
        let ok = match kind {
            SECTION_INFO => read_info(&mut r).map(|i| info = Some(i)),
            // a section replaces earlier frames
            SECTION_FRAMES => r.i32().and_then(|count| {
                replay.frames = Vec::with_capacity((count.max(0) as usize).min(r.remaining() / FRAME_SIZE + 1));
                replay.dropped_frames = 0;
                for _ in 0..count.max(0) {
                    if !push_frame(&mut replay.frames, read_frame(&mut r)?) {
                        replay.dropped_frames += 1;
                    }
                }
                Ok(())
            }),
            // an unknown section cannot be skipped (no length)
            _ => match read_tail_section(&mut r, kind, &mut sections) {
                Some(ok) => ok,
                None => break,
            },
        };
        ok.map_err(|_| BsorError::Truncated)?;
    }
    replay.info = info.ok_or(BsorError::Truncated)?;
    replay.apply_sections(sections);
    Ok(replay)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FramesLayout {
    /// The frame count's offset.
    pub frames_at: usize,
    pub frame_count: usize,
    pub frames_end: usize,
}

impl FramesLayout {
    pub fn frames_start(&self) -> usize {
        self.frames_at + 4
    }
}

/// The info and the frames' byte range; `Ok(None)` while the head is incomplete.
pub fn decode_head(bytes: &[u8]) -> Result<Option<(ReplayInfo, FramesLayout)>, BsorError> {
    let mut r = Reader::new(bytes);
    let head = (|| -> Result<Result<(ReplayInfo, FramesLayout), BsorError>, Eof> {
        if r.i32()? != MAGIC || r.u8()? != 1 || r.u8()? != SECTION_INFO {
            return Ok(Err(BsorError::NotBsor));
        }
        let info = read_info(&mut r)?;
        if r.u8()? != SECTION_FRAMES {
            return Ok(Err(BsorError::FramesNotAfterInfo));
        }
        let frames_at = r.pos;
        let frame_count = r.i32()?.max(0) as usize;
        Ok(Ok((info, FramesLayout { frames_at, frame_count, frames_end: frames_at + 4 + frame_count * FRAME_SIZE })))
    })();
    match head {
        Ok(Ok(v)) => Ok(Some(v)),
        Ok(Err(e)) => Err(e),
        Err(Eof) => {
            if bytes.len() >= 5 && (i32::from_le_bytes(bytes[0..4].try_into().unwrap()) != MAGIC || bytes[4] != 1) {
                Err(BsorError::NotBsor)
            } else {
                Ok(None)
            }
        }
    }
}

/// Frames from a stream of frame records, chunked anyhow.
#[derive(Default)]
pub struct FrameReader {
    pending: Vec<u8>,
    pub dropped: usize,
}

impl FrameReader {
    pub fn new() -> FrameReader {
        FrameReader::default()
    }

    /// Returns how many frames were kept.
    pub fn push(&mut self, bytes: &[u8], frames: &mut Vec<Frame>) -> usize {
        let before = frames.len();
        let feed = |chunk: &[u8], frames: &mut Vec<Frame>, dropped: &mut usize| {
            for rec in chunk.chunks_exact(FRAME_SIZE) {
                let frame = read_frame(&mut Reader::new(rec)).unwrap();
                if !push_frame(frames, frame) {
                    *dropped += 1;
                }
            }
        };
        let mut bytes = bytes;
        if !self.pending.is_empty() {
            let need = FRAME_SIZE - self.pending.len();
            let n = need.min(bytes.len());
            self.pending.extend_from_slice(&bytes[..n]);
            bytes = &bytes[n..];
            if self.pending.len() < FRAME_SIZE {
                return 0;
            }
            let rec = std::mem::take(&mut self.pending);
            feed(&rec, frames, &mut self.dropped);
        }
        let whole = bytes.len() - bytes.len() % FRAME_SIZE;
        feed(&bytes[..whole], frames, &mut self.dropped);
        self.pending.extend_from_slice(&bytes[whole..]);
        frames.len() - before
    }
}

/// `bytes` starts at `FramesLayout::frames_end`.
pub fn decode_tail(bytes: &[u8]) -> Result<ReplaySections, BsorError> {
    let mut r = Reader::new(bytes);
    let mut s = ReplaySections::default();
    for _ in 0..=SECTION_CUSTOM_DATA {
        if r.remaining() == 0 {
            break;
        }
        let kind = r.u8().map_err(|_| BsorError::Truncated)?;
        let Some(ok) = read_tail_section(&mut r, kind, &mut s) else { break };
        ok.map_err(|_| BsorError::Truncated)?;
    }
    Ok(s)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListKind {
    Notes,
    Walls,
    Heights,
    Pauses,
    CustomData,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StreamState {
    Header,
    SectionType,
    Info,
    FrameCount,
    Frames { remaining: usize },
    ListCount(ListKind),
    List { kind: ListKind, remaining: usize },
    Offsets,
    Done,
}

/// Sequential streaming decoder: push the file's bytes in order, any chunking. Decodes per record, so a push costs
/// O(pushed bytes).
pub struct BsorStream {
    pending: Vec<u8>,
    pos: usize,
    /// File offset of `pending[0]`.
    offset: usize,
    state: StreamState,
    sections_read: usize,
    info: Option<ReplayInfo>,
    frames: Vec<Frame>,
    dropped_frames: usize,
    sections: ReplaySections,
    error: Option<BsorError>,
}

impl Default for BsorStream {
    fn default() -> Self {
        Self::new()
    }
}

impl BsorStream {
    pub fn new() -> BsorStream {
        BsorStream {
            pending: Vec::new(),
            pos: 0,
            offset: 0,
            state: StreamState::Header,
            sections_read: 0,
            info: None,
            frames: Vec::new(),
            dropped_frames: 0,
            sections: ReplaySections::default(),
            error: None,
        }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<(), BsorError> {
        if let Some(e) = &self.error {
            return Err(e.clone());
        }
        if self.state == StreamState::Done {
            return Ok(());
        }
        self.pending.extend_from_slice(bytes);
        let result = self.process();
        if self.pos > 0 && (self.pos == self.pending.len() || self.pos >= 64 * 1024) {
            self.pending.drain(..self.pos);
            self.offset += self.pos;
            self.pos = 0;
        }
        if let Err(e) = &result {
            self.error = Some(e.clone());
        }
        result
    }

    pub fn info(&self) -> Option<&ReplayInfo> {
        self.info.as_ref()
    }

    pub fn bytes_received(&self) -> usize {
        self.offset + self.pending.len()
    }

    /// Fails when the data stopped inside a section.
    pub fn finish(self) -> Result<Replay, BsorError> {
        if let Some(e) = self.error {
            return Err(e);
        }
        match self.state {
            StreamState::Done | StreamState::SectionType if self.pos == self.pending.len() => {}
            StreamState::Header => return Err(BsorError::NotBsor),
            _ => return Err(BsorError::Truncated),
        }
        let info = self.info.ok_or(BsorError::Truncated)?;
        let mut replay = Replay { info, frames: self.frames, dropped_frames: self.dropped_frames, ..Default::default() };
        replay.apply_sections(self.sections);
        Ok(replay)
    }

    /// Runs one record decoder over the pending bytes; on Eof nothing is consumed.
    fn step<T>(&mut self, f: impl FnOnce(&mut Reader) -> Result<T, Eof>) -> Option<T> {
        let mut r = Reader::new(&self.pending[self.pos..]);
        match f(&mut r) {
            Ok(v) => {
                self.pos += r.pos;
                Some(v)
            }
            Err(Eof) => None,
        }
    }

    fn process(&mut self) -> Result<(), BsorError> {
        loop {
            match self.state {
                StreamState::Header => {
                    let Some((magic, version)) = self.step(|r| Ok((r.i32()?, r.u8()?))) else { return Ok(()) };
                    if magic != MAGIC || version != 1 {
                        return Err(BsorError::NotBsor);
                    }
                    self.state = StreamState::SectionType;
                }
                StreamState::SectionType => {
                    if self.sections_read > SECTION_CUSTOM_DATA as usize {
                        self.state = StreamState::Done;
                        continue;
                    }
                    let Some(kind) = self.step(|r| r.u8()) else { return Ok(()) };
                    self.sections_read += 1;
                    self.state = match kind {
                        SECTION_INFO => StreamState::Info,
                        SECTION_FRAMES => StreamState::FrameCount,
                        SECTION_NOTES => StreamState::ListCount(ListKind::Notes),
                        SECTION_WALLS => StreamState::ListCount(ListKind::Walls),
                        SECTION_HEIGHTS => StreamState::ListCount(ListKind::Heights),
                        SECTION_PAUSES => StreamState::ListCount(ListKind::Pauses),
                        SECTION_OFFSETS => StreamState::Offsets,
                        SECTION_CUSTOM_DATA => StreamState::ListCount(ListKind::CustomData),
                        _ => StreamState::Done,
                    };
                }
                StreamState::Info => {
                    let Some(info) = self.step(read_info) else { return Ok(()) };
                    self.info = Some(info);
                    self.state = StreamState::SectionType;
                }
                StreamState::FrameCount => {
                    let Some(count) = self.step(|r| r.i32()) else { return Ok(()) };
                    let count = count.max(0) as usize;
                    self.frames.clear();
                    self.dropped_frames = 0;
                    self.frames.reserve(count.min(1 << 20));
                    self.state = StreamState::Frames { remaining: count };
                }
                StreamState::Frames { remaining } => {
                    let avail = (self.pending.len() - self.pos) / FRAME_SIZE;
                    let n = avail.min(remaining);
                    let mut r = Reader::new(&self.pending[self.pos..self.pos + n * FRAME_SIZE]);
                    for _ in 0..n {
                        if !push_frame(&mut self.frames, read_frame(&mut r).unwrap()) {
                            self.dropped_frames += 1;
                        }
                    }
                    self.pos += n * FRAME_SIZE;
                    if n == remaining {
                        self.state = StreamState::SectionType;
                    } else {
                        self.state = StreamState::Frames { remaining: remaining - n };
                        return Ok(());
                    }
                }
                StreamState::ListCount(kind) => {
                    let Some(count) = self.step(|r| r.i32()) else { return Ok(()) };
                    let count = count.max(0) as usize;
                    let s = &mut self.sections;
                    match kind {
                        ListKind::Notes => s.notes.clear(),
                        ListKind::Walls => s.walls.clear(),
                        ListKind::Heights => s.heights.clear(),
                        ListKind::Pauses => s.pauses.clear(),
                        ListKind::CustomData => s.custom_data.clear(),
                    }
                    self.state = if count == 0 { StreamState::SectionType } else { StreamState::List { kind, remaining: count } };
                }
                StreamState::List { kind, remaining } => {
                    let got = match kind {
                        ListKind::Notes => self.step(read_note).map(|v| self.sections.notes.push(v)),
                        ListKind::Walls => self.step(read_wall).map(|v| self.sections.walls.push(v)),
                        ListKind::Heights => self.step(read_height).map(|v| self.sections.heights.push(v)),
                        ListKind::Pauses => self.step(read_pause).map(|v| self.sections.pauses.push(v)),
                        ListKind::CustomData => self.step(read_custom_entry).map(|v| self.sections.custom_data.push(v)),
                    };
                    if got.is_none() {
                        return Ok(());
                    }
                    self.state = if remaining == 1 { StreamState::SectionType } else { StreamState::List { kind, remaining: remaining - 1 } };
                }
                StreamState::Offsets => {
                    let Some(o) = self.step(read_offsets) else { return Ok(()) };
                    self.sections.controller_offsets = Some(o);
                    self.state = StreamState::SectionType;
                }
                StreamState::Done => {
                    self.pos = self.pending.len();
                    return Ok(());
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeartBeatFrame {
    pub time: f32,
    pub heartrate: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeartBeatQuest {
    pub frames: Vec<HeartBeatFrame>,
    pub device: String,
}

/// "HeartBeatQuest" version 1.
pub fn decode_heart_beat(data: &[u8]) -> Option<HeartBeatQuest> {
    let mut r = Reader::new(data);
    (|| -> Result<Option<HeartBeatQuest>, Eof> {
        if r.i32()? != 1 {
            return Ok(None);
        }
        let count = r.i32()?.max(0) as usize;
        let mut frames = Vec::with_capacity(count.min(r.remaining() / 8 + 1));
        for _ in 0..count {
            frames.push(HeartBeatFrame { time: r.f32()?, heartrate: r.i32()? });
        }
        Ok(Some(HeartBeatQuest { frames, device: r.string()? }))
    })()
    .ok()
    .flatten()
}

/// SteamVR eye tracking arrives about 60 ms after its head pose; the decoded sample times are as recorded.
pub const EYE_TRACKING_LATENCY: f32 = 0.06;

const EYE_GAZE: u8 = 1;
const EYE_LEFT_CLOSED: u8 = 2;
const EYE_RIGHT_CLOSED: u8 = 4;
const EYE_GAZE_FROM_OPENXR: u8 = 8;
const EYE_TRACKING_VERSION: u8 = 2;
const EYE_SAMPLE_SIZE: usize = 4 + 1 + 3 * 4 + 2 * 4;

#[derive(Clone, Debug, PartialEq)]
pub struct GazeSample {
    pub time: f32,
    pub direction: Vec3,
    pub from_openxr: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EyelidSample {
    pub time: f32,
    pub left: f32,
    pub right: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EyeTracking {
    pub source: String,
    pub runtime: String,
    pub gaze_pose_prediction: f32,
    pub gaze: Vec<GazeSample>,
    pub eyelids: Vec<EyelidSample>,
}

/// "EyeTracking" version 2. An eyelid sample with one eye missing takes the other eye's value for it.
pub fn decode_eye_tracking(data: &[u8]) -> Option<EyeTracking> {
    let mut r = Reader::new(data);
    (|| -> Result<Option<EyeTracking>, Eof> {
        if r.u8()? != EYE_TRACKING_VERSION {
            return Ok(None);
        }
        let source = r.string()?;
        let runtime = r.string()?;
        let gaze_pose_prediction = r.f32()?;
        let count = r.i32()?;
        if count < 0 || count as usize * EYE_SAMPLE_SIZE > r.remaining() {
            return Ok(None);
        }
        let mut out = EyeTracking { source, runtime, gaze_pose_prediction, gaze: Vec::new(), eyelids: Vec::new() };
        for _ in 0..count {
            let time = r.f32()?;
            let flags = r.u8()?;
            let direction = r.vec3()?;
            let left_closed = r.f32()?;
            let right_closed = r.f32()?;
            if flags & EYE_GAZE != 0 {
                out.gaze.push(GazeSample { time, direction, from_openxr: flags & EYE_GAZE_FROM_OPENXR != 0 });
            }
            let has_left = flags & EYE_LEFT_CLOSED != 0;
            let has_right = flags & EYE_RIGHT_CLOSED != 0;
            if has_left || has_right {
                out.eyelids.push(EyelidSample {
                    time,
                    left: if has_left { left_closed } else { right_closed },
                    right: if has_right { right_closed } else { left_closed },
                });
            }
        }
        Ok(Some(out))
    })()
    .ok()
    .flatten()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrickFrame {
    pub song_time: f32,
    pub pose: Pose,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TricksReplay {
    pub version: i32,
    /// Segments of frames.
    pub left: Vec<Vec<TrickFrame>>,
    pub right: Vec<Vec<TrickFrame>>,
}

const TRICKS_MAGIC: i32 = 1_630_166_513;

/// "reesabers:tricks-replay".
pub fn decode_tricks(data: &[u8]) -> Option<TricksReplay> {
    let mut r = Reader::new(data);
    fn hand(r: &mut Reader) -> Result<Vec<Vec<TrickFrame>>, Eof> {
        let segments = r.i32()?.max(0) as usize;
        let mut out = Vec::with_capacity(segments.min(r.remaining() / 4 + 1));
        for _ in 0..segments {
            let frames = r.i32()?.max(0) as usize;
            let mut seg = Vec::with_capacity(frames.min(r.remaining() / 32 + 1));
            for _ in 0..frames {
                seg.push(TrickFrame { song_time: r.f32()?, pose: r.pose()? });
            }
            out.push(seg);
        }
        Ok(out)
    }
    (|| -> Result<Option<TricksReplay>, Eof> {
        if r.i32()? != TRICKS_MAGIC {
            return Ok(None);
        }
        let version = r.i32()?;
        let left = hand(&mut r)?;
        let right = hand(&mut r)?;
        Ok(Some(TricksReplay { version, left, right }))
    })()
    .ok()
    .flatten()
}

/// AddTricksToReplay: each trick frame overrides the saber pose of the last replay frame at or before its song time.
/// Per-frame (left, right) overrides.
pub fn trick_poses(frames: &[Frame], tricks: &TricksReplay) -> (Vec<Option<Pose>>, Vec<Option<Pose>>) {
    fn hand(frames: &[Frame], segments: &[Vec<TrickFrame>]) -> Vec<Option<Pose>> {
        let mut out = vec![None; frames.len()];
        if frames.is_empty() {
            return out;
        }
        let mut index = 0;
        for trick in segments.iter().flatten() {
            while index < frames.len() - 1 && frames[index + 1].time <= trick.song_time {
                index += 1;
            }
            out[index] = Some(trick.pose);
        }
        out
    }
    (hand(frames, &tricks.left), hand(frames, &tricks.right))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_str(out: &mut Vec<u8>, s: &str) {
        out.extend_from_slice(&(s.len() as i32).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }

    fn sample() -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&MAGIC.to_le_bytes());
        b.push(1);
        b.push(SECTION_INFO);
        for s in ["0.9.0", "1.40.8", "1700000000", "76561198000000000"] {
            put_str(&mut b, s);
        }
        // name length written short (2 instead of 4 bytes)
        b.extend_from_slice(&2i32.to_le_bytes());
        b.extend_from_slice("Né".as_bytes());
        b.extend_from_slice(b"x");
        put_str(&mut b, "steam");
        for s in ["Oculus", "Quest 3", "Touch", "ABCDEF", "Song", "Mapper", "ExpertPlus"] {
            put_str(&mut b, s);
        }
        b.extend_from_slice(&123456i32.to_le_bytes());
        for s in ["Standard", "DefaultEnvironment", ""] {
            put_str(&mut b, s);
        }
        b.extend_from_slice(&18.0f32.to_le_bytes());
        b.push(0);
        for f in [1.8f32, 0.0, 0.0, 1.0] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        b.push(SECTION_FRAMES);
        b.extend_from_slice(&3i32.to_le_bytes());
        for t in [0.0f32, 0.5, 0.5] {
            b.extend_from_slice(&t.to_le_bytes());
            b.extend_from_slice(&[0u8; FRAME_SIZE - 4]);
        }
        b.push(SECTION_NOTES);
        b.extend_from_slice(&2i32.to_le_bytes());
        for (ty, extra) in [(0i32, 72usize), (2, 0)] {
            b.extend_from_slice(&30500i32.to_le_bytes());
            b.extend_from_slice(&1.0f32.to_le_bytes());
            b.extend_from_slice(&0.5f32.to_le_bytes());
            b.extend_from_slice(&ty.to_le_bytes());
            b.extend(std::iter::repeat_n(0u8, extra));
        }
        b.push(SECTION_PAUSES);
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&5i64.to_le_bytes());
        b.extend_from_slice(&2.0f32.to_le_bytes());
        b.push(SECTION_CUSTOM_DATA);
        b.extend_from_slice(&1i32.to_le_bytes());
        put_str(&mut b, "HeartBeatQuest");
        let mut hb = Vec::new();
        hb.extend_from_slice(&1i32.to_le_bytes());
        hb.extend_from_slice(&1i32.to_le_bytes());
        hb.extend_from_slice(&3.0f32.to_le_bytes());
        hb.extend_from_slice(&90i32.to_le_bytes());
        put_str(&mut hb, "band");
        b.extend_from_slice(&(hb.len() as i32).to_le_bytes());
        b.extend_from_slice(&hb);
        b
    }

    #[test]
    fn whole_decode() {
        let r = decode(&sample()).unwrap();
        assert_eq!(r.info.player_name, "Néx");
        assert_eq!(r.info.platform, "steam");
        assert_eq!(r.info.score, 123456);
        assert_eq!(r.info.height, 1.8);
        assert_eq!(r.frames.len(), 1);
        assert_eq!(r.dropped_frames, 2);
        assert_eq!(r.notes.len(), 2);
        assert!(r.notes[0].cut.is_some() && r.notes[1].cut.is_none());
        assert_eq!(r.pauses, vec![PauseEvent { duration: 5, time: 2.0 }]);
        let hb = r.heart_beat().unwrap();
        assert_eq!((hb.frames[0].heartrate, hb.device.as_str()), (90, "band"));
    }

    #[test]
    fn stream_matches_whole() {
        let bytes = sample();
        let whole = decode(&bytes).unwrap();
        for chunk in 1..=bytes.len() {
            let mut s = BsorStream::new();
            for c in bytes.chunks(chunk) {
                s.push(c).unwrap();
            }
            assert_eq!(s.finish().unwrap(), whole, "chunk {chunk}");
        }
    }

    #[test]
    fn head_frames_tail() {
        let bytes = sample();
        let whole = decode(&bytes).unwrap();
        assert_eq!(decode_head(&bytes[..20]).unwrap(), None);
        let (info, layout) = decode_head(&bytes).unwrap().unwrap();
        assert_eq!(info, whole.info);
        let mut frames = Vec::new();
        let mut fr = FrameReader::new();
        for c in bytes[layout.frames_start()..layout.frames_end].chunks(7) {
            fr.push(c, &mut frames);
        }
        assert_eq!(frames, whole.frames);
        let tail = decode_tail(&bytes[layout.frames_end..]).unwrap();
        assert_eq!(tail.notes, whole.notes);
        assert_eq!(tail.custom_data, whole.custom_data);
    }
}
