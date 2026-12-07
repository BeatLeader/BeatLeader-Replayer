//! The live recording's binary sections (BSOR sections without the file's magic, `[u8 type][struct]`, little endian):
//! read, walked and batched into the player's calls.

pub use crate::info::{read_info, Incomplete, ReplayInfo};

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

fn f32_at(bytes: &[u8], at: usize) -> f32 {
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
    let mut p = start + 1;
    let need = |p: usize, n: u64| {
        if p as u64 + n > bytes.len() as u64 {
            Err(Incomplete)
        } else {
            Ok(())
        }
    };
    let count = |p: &mut usize| -> Result<u32, Incomplete> {
        need(*p, 4)?;
        let n = u32::from_le_bytes(bytes[*p..*p + 4].try_into().unwrap());
        *p += 4;
        Ok(n)
    };
    let data = match kind {
        SectionType::Info => {
            let (info, end) = read_info(bytes, p)?;
            p = end;
            SectionData::Info(info)
        }
        SectionType::End => {
            let (info, info_end) = read_info(bytes, p)?;
            p = info_end;
            need(p, 9)?;
            let data = SectionData::End {
                info,
                info_end,
                end_type: i32_at(bytes, p),
                fail_time: f32_at(bytes, p + 4),
                should_upload: bytes[p + 8] != 0,
            };
            p += 9;
            data
        }
        SectionType::Frames | SectionType::Menu => {
            let n = count(&mut p)?;
            need(p, u64::from(n) * FRAME_SIZE as u64)?;
            let records = p;
            let times = (n > 0).then(|| {
                (
                    f32_at(bytes, p),
                    f32_at(bytes, p + (n as usize - 1) * FRAME_SIZE),
                )
            });
            p += n as usize * FRAME_SIZE;
            SectionData::Frames {
                count: n,
                records,
                times,
            }
        }
        SectionType::Notes => {
            let n = count(&mut p)?;
            let records = p;
            for _ in 0..n {
                need(p, NOTE_SIZE as u64)?;
                let event_type = i32_at(bytes, p + 12);
                p += NOTE_SIZE
                    + if event_type == 0 || event_type == 1 {
                        CUT_INFO_SIZE
                    } else {
                        0
                    };
            }
            need(p, 0)?;
            SectionData::Events { count: n, records }
        }
        SectionType::Walls | SectionType::Heights | SectionType::Pauses => {
            let n = count(&mut p)?;
            let records = p;
            let size = match kind {
                SectionType::Walls => WALL_SIZE,
                SectionType::Heights => HEIGHT_SIZE,
                _ => PAUSE_SIZE,
            };
            need(p, u64::from(n) * size as u64)?;
            p += n as usize * size;
            SectionData::Events { count: n, records }
        }
    };
    Ok(Section {
        kind,
        start,
        end: p,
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
    let mut p = from;
    while p < bytes.len() {
        match read_section(bytes, p) {
            Ok(s) => {
                p = s.end;
                sections.push(s);
            }
            Err(ReadError::Incomplete) => break,
            Err(ReadError::Unknown(u)) => return Err(u),
        }
    }
    Ok(Walk { sections, used: p })
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerCall {
    /// The info struct.
    Info { bytes: Vec<u8>, info: ReplayInfo },
    /// 92-byte records.
    Frames {
        bytes: Vec<u8>,
        count: u32,
        last_time: f32,
    },
    /// One section of the kind: its type, the summed count, the records.
    Events {
        kind: SectionType,
        bytes: Vec<u8>,
        count: u32,
    },
    /// The info struct of the end section.
    End {
        bytes: Vec<u8>,
        info: ReplayInfo,
        end_type: i32,
        fail_time: f32,
        should_upload: bool,
    },
}

/// The runs merged since the last info or end.
#[derive(Default)]
struct Batch {
    frames: Vec<u8>,
    frame_count: u32,
    last_time: f32,
    /// By type byte: the summed count and the records.
    events: std::collections::BTreeMap<u8, (u32, Vec<u8>)>,
}

impl Batch {
    fn flush(&mut self, calls: &mut Vec<PlayerCall>) {
        if self.frame_count > 0 {
            calls.push(PlayerCall::Frames {
                bytes: std::mem::take(&mut self.frames),
                count: self.frame_count,
                last_time: self.last_time,
            });
        }
        self.frame_count = 0;
        for (kind, (count, records)) in std::mem::take(&mut self.events) {
            let mut section = Vec::with_capacity(5 + records.len());
            section.push(kind);
            section.extend_from_slice(&count.to_le_bytes());
            section.extend_from_slice(&records);
            calls.push(PlayerCall::Events {
                kind: SectionType::from_byte(kind).unwrap(),
                bytes: section,
                count,
            });
        }
    }
}

/// The player's calls for a walk's sections, in order. Runs of frames and of each event kind between an info and an
/// end are merged (a replay keeps the lists apart: only the order within a kind matters).
pub fn player_calls(bytes: &[u8], sections: &[Section]) -> Vec<PlayerCall> {
    let mut calls = Vec::new();
    let mut batch = Batch::default();
    for s in sections {
        match &s.data {
            SectionData::Info(info) => {
                batch.flush(&mut calls);
                calls.push(PlayerCall::Info {
                    bytes: bytes[s.body()..s.end].to_vec(),
                    info: info.clone(),
                });
            }
            SectionData::End {
                info,
                info_end,
                end_type,
                fail_time,
                should_upload,
            } => {
                batch.flush(&mut calls);
                calls.push(PlayerCall::End {
                    bytes: bytes[s.body()..*info_end].to_vec(),
                    info: info.clone(),
                    end_type: *end_type,
                    fail_time: *fail_time,
                    should_upload: *should_upload,
                });
            }
            SectionData::Frames {
                count,
                records,
                times,
            } if s.kind == SectionType::Frames && *count > 0 => {
                batch.frames.extend_from_slice(&bytes[*records..s.end]);
                batch.frame_count += count;
                if let Some((_, last)) = times {
                    batch.last_time = *last;
                }
            }
            SectionData::Events { count, records } if *count > 0 => {
                let run = batch.events.entry(s.kind.byte()).or_default();
                run.0 += count;
                run.1.extend_from_slice(&bytes[*records..s.end]);
            }
            _ => {}
        }
    }
    batch.flush(&mut calls);
    calls
}

/// A load's walk of the recording as its bytes come: how many it received, the section a message's end cut.
#[derive(Clone, Debug, Default)]
pub struct FeedBuffer {
    pub received: usize,
    carry: Vec<u8>,
}

impl FeedBuffer {
    /// `from`: the bytes' offset in the recording. The calls for the sections that end within what came (None: nothing
    /// new); an unknown section loses what was carried.
    pub fn push(
        &mut self,
        bytes: &[u8],
        from: usize,
    ) -> Result<Option<Vec<PlayerCall>>, UnknownSection> {
        if from + bytes.len() <= self.received {
            return Ok(None);
        }
        let bytes = &bytes[self.received.saturating_sub(from)..];
        self.received += bytes.len();
        let mut all = std::mem::take(&mut self.carry);
        all.extend_from_slice(bytes);
        let walk = walk_sections(&all, 0)?;
        if walk.used < all.len() {
            self.carry = all[walk.used..].to_vec();
        }
        Ok(Some(player_calls(&all, &walk.sections)))
    }
}

/// s: the streamer's clock went back this far (the game restarted).
const MENU_CLOCK_BACK: f64 = 5.0;

/// The menu movement on the menu's own clock: the first message's first frame at 1 s.
#[derive(Clone, Debug, Default)]
pub struct MenuBuffer {
    t0: Option<f64>,
    last_raw: Option<f64>,
    pub first_time: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuPush {
    /// Each menu section's records, rebased, in order.
    pub frames: Vec<Vec<u8>>,
    /// The streamer's clock went back (the game restarted): a new menu load from this message.
    pub restart: bool,
}

impl MenuBuffer {
    pub fn push(&mut self, bytes: &[u8]) -> Result<MenuPush, UnknownSection> {
        let mut out = MenuPush {
            frames: Vec::new(),
            restart: false,
        };
        for s in walk_sections(bytes, 0)?.sections {
            let SectionData::Frames {
                count,
                records,
                times: Some((first, last)),
            } = s.data
            else {
                continue;
            };
            if s.kind != SectionType::Menu || count == 0 {
                continue;
            }
            let (first, last) = (f64::from(first), f64::from(last));
            if self
                .last_raw
                .is_some_and(|raw| first < raw - MENU_CLOCK_BACK)
            {
                out.restart = true;
                return Ok(out);
            }
            let t0 = *self.t0.get_or_insert(first);
            self.last_raw = Some(last);
            out.frames.push(rebase_frames(&bytes[records..s.end], t0));
            self.first_time.get_or_insert(first - t0 + 1.0);
        }
        Ok(out)
    }
}

/// A copy with the times on the menu's own clock: the streamer's realtime seconds less `t0`, plus 1 (a replay drops
/// frames at time 0).
pub fn rebase_frames(records: &[u8], t0: f64) -> Vec<u8> {
    let mut out = records.to_vec();
    let mut p = 0;
    while p + FRAME_SIZE <= out.len() {
        let t = f64::from(f32_at(&out, p)) - t0 + 1.0;
        out[p..p + 4].copy_from_slice(&(t as f32).to_le_bytes());
        p += FRAME_SIZE;
    }
    out
}
