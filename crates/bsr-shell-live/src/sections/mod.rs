//! The live recording's sections: BSOR sections without the file's magic, `[u8 type][struct]`, little endian.

mod buffers;
mod calls;
mod info;

pub use buffers::{rebase_frames, FeedBuffer, MenuBuffer, MenuPush};
pub use calls::{player_calls, PlayerCall};
pub use info::{read_info, Incomplete, ReplayInfo};

pub const FRAME_SIZE: usize = 92;
const NOTE_SIZE: usize = 16;
const CUT_INFO_SIZE: usize = 72;
const WALL_SIZE: usize = 16;
const HEIGHT_SIZE: usize = 8;
const PAUSE_SIZE: usize = 12;

pub const END_TYPES: [&str; 6] = ["Unknown", "Clear", "Fail", "Restart", "Quit", "Practice"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SectionType {
    Info,
    Frames,
    Notes,
    Walls,
    Heights,
    Pauses,
    End,
    Menu,
}

impl SectionType {
    pub fn from_byte(byte: u8) -> Option<SectionType> {
        Some(match byte {
            0 => SectionType::Info,
            1 => SectionType::Frames,
            2 => SectionType::Notes,
            3 => SectionType::Walls,
            4 => SectionType::Heights,
            5 => SectionType::Pauses,
            99 => SectionType::End,
            100 => SectionType::Menu,
            _ => return None,
        })
    }

    pub fn byte(self) -> u8 {
        match self {
            SectionType::Info => 0,
            SectionType::Frames => 1,
            SectionType::Notes => 2,
            SectionType::Walls => 3,
            SectionType::Heights => 4,
            SectionType::Pauses => 5,
            SectionType::End => 99,
            SectionType::Menu => 100,
        }
    }
}

pub fn end_type_name(end_type: i32) -> &'static str {
    usize::try_from(end_type)
        .ok()
        .and_then(|k| END_TYPES.get(k))
        .copied()
        .unwrap_or("Unknown")
}

/// A section type the protocol does not have: nothing after it can be read (a section has no length).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownSection {
    pub kind: u8,
    pub at: usize,
}

impl std::fmt::Display for UnknownSection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown live section type {} at {}", self.kind, self.at)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadError {
    Incomplete,
    Unknown(UnknownSection),
}

impl From<Incomplete> for ReadError {
    fn from(_: Incomplete) -> ReadError {
        ReadError::Incomplete
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SectionData {
    Info(ReplayInfo),
    End {
        info: ReplayInfo,
        /// The offset after the info struct.
        info_end: usize,
        end_type: i32,
        fail_time: f32,
        should_upload: bool,
    },
    /// Frames or menu movement: the first and last records' times when there are any.
    Frames {
        count: u32,
        records: usize,
        times: Option<(f32, f32)>,
    },
    Events {
        count: u32,
        records: usize,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub kind: SectionType,
    pub start: usize,
    pub end: usize,
    pub data: SectionData,
}

impl Section {
    /// The struct's first byte.
    pub fn body(&self) -> usize {
        self.start + 1
    }

    pub fn count(&self) -> Option<u32> {
        match self.data {
            SectionData::Frames { count, .. } | SectionData::Events { count, .. } => Some(count),
            _ => None,
        }
    }

    pub fn records(&self) -> Option<usize> {
        match self.data {
            SectionData::Frames { records, .. } | SectionData::Events { records, .. } => {
                Some(records)
            }
            _ => None,
        }
    }
}

pub(super) fn f32_at(bytes: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn i32_at(bytes: &[u8], at: usize) -> i32 {
    i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn read_section(bytes: &[u8], start: usize) -> Result<Section, ReadError> {
    if start >= bytes.len() {
        return Err(ReadError::Incomplete);
    }
    let byte = bytes[start];
    let kind = SectionType::from_byte(byte).ok_or(ReadError::Unknown(UnknownSection {
        kind: byte,
        at: start,
    }))?;
    let mut at = start + 1;
    let need = |at: usize, n: u64| {
        if at as u64 + n > bytes.len() as u64 {
            Err(Incomplete)
        } else {
            Ok(())
        }
    };
    let count = |at: &mut usize| -> Result<u32, Incomplete> {
        need(*at, 4)?;
        let n = u32::from_le_bytes(bytes[*at..*at + 4].try_into().unwrap());
        *at += 4;
        Ok(n)
    };
    let data = match kind {
        SectionType::Info => {
            let (info, end) = read_info(bytes, at)?;
            at = end;
            SectionData::Info(info)
        }
        SectionType::End => {
            let (info, info_end) = read_info(bytes, at)?;
            at = info_end;
            need(at, 9)?;
            let data = SectionData::End {
                info,
                info_end,
                end_type: i32_at(bytes, at),
                fail_time: f32_at(bytes, at + 4),
                should_upload: bytes[at + 8] != 0,
            };
            at += 9;
            data
        }
        SectionType::Frames | SectionType::Menu => {
            let n = count(&mut at)?;
            need(at, u64::from(n) * FRAME_SIZE as u64)?;
            let records = at;
            let times = (n > 0).then(|| {
                (
                    f32_at(bytes, at),
                    f32_at(bytes, at + (n as usize - 1) * FRAME_SIZE),
                )
            });
            at += n as usize * FRAME_SIZE;
            SectionData::Frames {
                count: n,
                records,
                times,
            }
        }
        SectionType::Notes => {
            let n = count(&mut at)?;
            let records = at;
            for _ in 0..n {
                need(at, NOTE_SIZE as u64)?;
                let event_type = i32_at(bytes, at + 12);
                at += NOTE_SIZE
                    + if event_type == 0 || event_type == 1 {
                        CUT_INFO_SIZE
                    } else {
                        0
                    };
            }
            need(at, 0)?;
            SectionData::Events { count: n, records }
        }
        SectionType::Walls | SectionType::Heights | SectionType::Pauses => {
            let n = count(&mut at)?;
            let records = at;
            let size = match kind {
                SectionType::Walls => WALL_SIZE,
                SectionType::Heights => HEIGHT_SIZE,
                _ => PAUSE_SIZE,
            };
            need(at, u64::from(n) * size as u64)?;
            at += n as usize * size;
            SectionData::Events { count: n, records }
        }
    };
    Ok(Section {
        kind,
        start,
        end: at,
        data,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Walk {
    pub sections: Vec<Section>,
    /// The offset of the first incomplete section (the rest waits for more bytes).
    pub used: usize,
}

pub fn walk_sections(bytes: &[u8], from: usize) -> Result<Walk, UnknownSection> {
    let mut sections = Vec::new();
    let mut at = from;
    while at < bytes.len() {
        match read_section(bytes, at) {
            Ok(section) => {
                at = section.end;
                sections.push(section);
            }
            Err(ReadError::Incomplete) => break,
            Err(ReadError::Unknown(unknown)) => return Err(unknown),
        }
    }
    Ok(Walk { sections, used: at })
}
