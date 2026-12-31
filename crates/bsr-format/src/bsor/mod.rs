//! BSOR (BeatLeader's open replay format): magic, version byte 1, then sections of a type byte and their content (no
//! length). Little-endian; strings are an i32 byte length and UTF-8.

mod custom_data;
mod decode;
mod stream;
mod write;

use std::fmt;

pub(crate) use custom_data::decode_heart_beat;
pub use custom_data::{
    decode_eye_tracking, decode_tricks, trick_poses, EyeTracking, EyelidSample, GazeSample,
    HeartBeatFrame, HeartBeatQuest, TrickFrame, TricksReplay,
};
pub use decode::{decode, decode_head, decode_tail, FrameReader, FramesLayout};
pub use stream::BsorStream;
pub use write::{encode, encode_info};
pub(crate) use write::{encode_frames, encode_heights, encode_notes};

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
    pub frames: Vec<Frame>,
    pub dropped_frames: usize,
    /// The dropped frames that repeat a song time: the game goes on cutting while its song clock stalls.
    pub repeated_frames: Vec<Frame>,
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
        self.custom_data
            .iter()
            .rev()
            .find(|e| e.key == key)
            .map(|e| e.data.as_slice())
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

    fn apply_sections(&mut self, sections: ReplaySections) {
        self.notes = sections.notes;
        self.walls = sections.walls;
        self.heights = sections.heights;
        self.pauses = sections.pauses;
        self.controller_offsets = sections.controller_offsets;
        self.custom_data = sections.custom_data;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BsorError {
    NotBsor,
    Truncated,
    BadString,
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
        let bytes = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(bytes)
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
        Ok(Vec3 {
            x: self.f32()?,
            y: self.f32()?,
            z: self.f32()?,
        })
    }

    fn quat(&mut self) -> Result<Quat, Eof> {
        Ok(Quat {
            x: self.f32()?,
            y: self.f32()?,
            z: self.f32()?,
            w: self.f32()?,
        })
    }

    fn pose(&mut self) -> Result<Pose, Eof> {
        Ok(Pose {
            position: self.vec3()?,
            rotation: self.quat()?,
        })
    }

    /// A length outside 0..=300 is a misaligned read (early mod versions): skip one byte and try again.
    fn string(&mut self) -> Result<String, Eof> {
        loop {
            let length = self.i32_at(self.pos)?;
            if !(0..=300).contains(&length) {
                self.pos += 1;
                continue;
            }
            let bytes = self
                .buf
                .get(self.pos + 4..self.pos + 4 + length as usize)
                .ok_or(Eof)?;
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

fn read_info(reader: &mut Reader) -> Result<ReplayInfo, Eof> {
    Ok(ReplayInfo {
        version: reader.string()?,
        game_version: reader.string()?,
        timestamp: reader.string()?,
        player_id: reader.string()?,
        player_name: reader.name()?,
        platform: reader.string()?,
        tracking_system: reader.string()?,
        hmd: reader.string()?,
        controller: reader.string()?,
        hash: reader.string()?,
        song_name: reader.string()?,
        mapper: reader.string()?,
        difficulty: reader.string()?,
        score: reader.i32()?,
        mode: reader.string()?,
        environment: reader.string()?,
        modifiers: reader.string()?,
        jump_distance: reader.f32()?,
        left_handed: reader.bool()?,
        height: reader.f32()?,
        start_time: reader.f32()?,
        fail_time: reader.f32()?,
        speed: reader.f32()?,
    })
}

fn read_frame(reader: &mut Reader) -> Result<Frame, Eof> {
    Ok(Frame {
        time: reader.f32()?,
        fps: reader.i32()?,
        head: reader.pose()?,
        left: reader.pose()?,
        right: reader.pose()?,
    })
}

fn read_note(reader: &mut Reader) -> Result<NoteEvent, Eof> {
    let note_id = reader.i32()?;
    let event_time = reader.f32()?;
    let spawn_time = reader.f32()?;
    let event_type = NoteEventType::from_raw(reader.i32()?);
    let cut = if matches!(event_type, NoteEventType::Good | NoteEventType::Bad) {
        Some(NoteCutInfo {
            speed_ok: reader.bool()?,
            direction_ok: reader.bool()?,
            saber_type_ok: reader.bool()?,
            was_cut_too_soon: reader.bool()?,
            saber_speed: reader.f32()?,
            saber_dir: reader.vec3()?,
            saber_type: reader.i32()?,
            time_deviation: reader.f32()?,
            cut_dir_deviation: reader.f32()?,
            cut_point: reader.vec3()?,
            cut_normal: reader.vec3()?,
            cut_distance_to_center: reader.f32()?,
            cut_angle: reader.f32()?,
            before_cut_rating: reader.f32()?,
            after_cut_rating: reader.f32()?,
        })
    } else {
        None
    };
    Ok(NoteEvent {
        note_id,
        event_time,
        spawn_time,
        event_type,
        cut,
    })
}

fn read_wall(reader: &mut Reader) -> Result<WallEvent, Eof> {
    Ok(WallEvent {
        wall_id: reader.i32()?,
        energy: reader.f32()?,
        time: reader.f32()?,
        spawn_time: reader.f32()?,
    })
}

fn read_height(reader: &mut Reader) -> Result<HeightEvent, Eof> {
    Ok(HeightEvent {
        height: reader.f32()?,
        time: reader.f32()?,
    })
}

fn read_pause(reader: &mut Reader) -> Result<PauseEvent, Eof> {
    Ok(PauseEvent {
        duration: reader.i64()?,
        time: reader.f32()?,
    })
}

fn read_offsets(reader: &mut Reader) -> Result<ControllerOffsets, Eof> {
    Ok(ControllerOffsets {
        left: reader.pose()?,
        right: reader.pose()?,
    })
}

fn read_custom_entry(reader: &mut Reader) -> Result<CustomDataEntry, Eof> {
    let key = reader.string()?;
    let len = reader.i32()?;
    let data = reader.take(len.max(0) as usize)?.to_vec();
    Ok(CustomDataEntry { key, data })
}

/// Drops frames at time 0 (recorded before the song started) and frames repeating the previous time (the replayer
/// pairs frames by time).
pub(crate) fn push_frame(frames: &mut Vec<Frame>, repeated: &mut Vec<Frame>, frame: Frame) -> bool {
    if frame.time == 0.0 {
        return false;
    }
    if frames.last().is_some_and(|last| frame.time == last.time) {
        repeated.push(frame);
        return false;
    }
    frames.push(frame);
    true
}

#[cfg(test)]
mod tests;
