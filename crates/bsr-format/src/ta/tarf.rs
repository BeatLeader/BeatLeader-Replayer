//! TARF v1 recordings (TournamentAssistant's TARF/README.md and protocols/tarf.proto): "TARF", a u16 major version
//! and two reserved bytes, then records of a 16-byte head (type, codec, two reserved bytes, the stored and decoded
//! lengths, the decoded payload's CRC-32) and their payload: one header first, motion blocks, event batches, at most
//! one footer last. Complete records of an interrupted recording stay playable; a corrupt complete record fails with
//! its offset. The recording becomes a BSOR replay for the player.

use std::cmp::Ordering;
use std::fmt;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_number, js_round, to_int32};
use crc::{Crc, CRC_32_ISO_HDLC};
use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};

use super::packed_json::{self, PackedJsonError};
use super::schema::tarf::{
    Color, ColorScheme, Completion, ControllerOffset, Event, EventBatch, Footer, Header,
    MapFileEncoding, MotionBlock, MotionEncoding, NoteEvent, Quaternion, ReplaySource, Vector3,
    WallEvent,
};
use super::wire::{self, signed, Reader, WireError, MAX_SAFE};
use super::{bsor_modifiers, bsor_platform, js_f32, quat, vec3};
use crate::bsor::{self, NoteCutInfo, NoteEventType, Pose, Replay, ReplayInfo};

// Real recordings: records under 16 KB (240-frame motion blocks); a second holds 29 frames, 10 events, 0.3 records.
/// An embedded map as large as a map zip (64 MiB) and metadata.
const MAX_HEADER: usize = 65 << 20;
const MAX_RECORD: usize = 1 << 20;
/// The most a recording decodes to, its records and its map's files together; a larger file cannot be one.
pub const MAX_DECODED: usize = 128 << 20;
const MAX_RECORDS: usize = 1 << 17;
const MAX_FRAMES: usize = 1 << 19;
const MAX_EVENTS: usize = 1 << 17;
const RECORD_HEAD: usize = 16;
const HEADER: u8 = 1;
const MOTION: u8 = 2;
const EVENTS: u8 = 3;
const FOOTER: u8 = 4;
const STORED: u8 = 0;
const DEFLATED: u8 = 1;
/// A motion frame's values: its time (µs), fps, then the head's, the left and the right hand's position (x, y, z)
/// and rotation (x, y, z, w) as multiples of the motion encoding's steps.
const FRAME_VALUES: usize = 23;
const DIFFICULTIES: [&str; 6] = ["", "Easy", "Normal", "Hard", "Expert", "ExpertPlus"];
const CUSTOM_DATA: &str = "bsor.custom-data/";
const CRC32: Crc<u32> = Crc::<u32>::new(&CRC_32_ISO_HDLC);
const INFLATE_CHUNK: usize = 1 << 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TarfError {
    InvalidHeader,
    MajorVersion(u16),
    TooManyRecords,
    RecordTooLarge(usize),
    TooMuchDecoded,
    InflateTooLarge,
    InflateInvalid,
    InflateTruncated,
    InflateTrailing,
    Codec(u8),
    Checksum(usize),
    HeaderNotFirst,
    AfterFooter,
    SecondHeader,
    MotionOutOfSequence,
    TooManyFrames,
    TooManyEvents,
    NoHeader,
    MotionEncoding,
    MotionTruncated,
    MotionTrailing,
    MotionBeyondExactRange,
    Wire(WireError),
    PackedJson(PackedJsonError),
}

impl fmt::Display for TarfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TarfError::InvalidHeader => write!(f, "invalid TARF header"),
            TarfError::MajorVersion(v) => write!(f, "unsupported TARF major version {v}"),
            TarfError::TooManyRecords => write!(f, "TARF has more than {MAX_RECORDS} records"),
            TarfError::RecordTooLarge(at) => write!(f, "TARF record at {at} is too large"),
            TarfError::TooMuchDecoded => {
                write!(f, "TARF decodes to more than {} MiB", MAX_DECODED >> 20)
            }
            TarfError::InflateTooLarge => write!(f, "decoded TARF data is too large"),
            // the browsers' DecompressionStream errors, as Chrome words them
            TarfError::InflateInvalid => write!(f, "The compressed data was not valid"),
            TarfError::InflateTruncated => write!(f, "Compressed input was truncated."),
            TarfError::InflateTrailing => write!(f, "Junk found after end of compressed data."),
            TarfError::Codec(c) => write!(f, "unsupported TARF codec {c}"),
            TarfError::Checksum(at) => {
                write!(
                    f,
                    "TARF record at {at} failed length or checksum validation"
                )
            }
            TarfError::HeaderNotFirst => write!(f, "TARF must start with a header"),
            TarfError::AfterFooter => write!(f, "TARF has records after its footer"),
            TarfError::SecondHeader => write!(f, "TARF has more than one header"),
            TarfError::MotionOutOfSequence => write!(f, "TARF motion blocks are out of sequence"),
            TarfError::TooManyFrames => write!(f, "TARF has more than {MAX_FRAMES} motion frames"),
            TarfError::TooManyEvents => write!(f, "TARF has more than {MAX_EVENTS} events"),
            TarfError::NoHeader => write!(f, "TARF has no complete header"),
            TarfError::MotionEncoding => write!(f, "TARF motion encoding is missing or invalid"),
            TarfError::MotionTruncated => write!(f, "truncated TARF motion block"),
            TarfError::MotionTrailing => write!(f, "TARF motion block has trailing bytes"),
            TarfError::MotionBeyondExactRange => {
                write!(f, "TARF motion prediction exceeds exact browser range")
            }
            TarfError::Wire(e) => e.fmt(f),
            TarfError::PackedJson(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for TarfError {}

impl From<WireError> for TarfError {
    fn from(e: WireError) -> TarfError {
        TarfError::Wire(e)
    }
}

impl From<PackedJsonError> for TarfError {
    fn from(e: PackedJsonError) -> TarfError {
        TarfError::PackedJson(e)
    }
}

/// A file of the recording's embedded map.
#[derive(Clone, Debug, PartialEq)]
pub struct MapFile {
    pub name: String,
    pub data: Vec<u8>,
}

/// A parsed recording.
#[derive(Clone, Debug)]
pub struct Tarf {
    pub header: Header,
    pub footer: Option<Footer>,
    /// By time; equal times in the recording's order.
    pub events: Vec<Event>,
    /// What the BSOR bytes hold.
    pub replay: Replay,
    /// It ends before its footer.
    pub interrupted: bool,
    /// The embedded map's files in the recording's order (a name repeated keeps its first place and its last
    /// bytes); None without them, or when one is in an encoding of a newer writer (the map then comes by its hash).
    pub map_files: Option<Vec<MapFile>>,
}

impl Tarf {
    /// The replay as a BSOR file.
    pub fn bsor(&self) -> Vec<u8> {
        bsor::encode(&self.replay)
    }

    /// The recorded color scheme as the page's JSON, keyed as a replay header's colors (`environment0`,
    /// `environment0Boost`), which the color settings read; None without one.
    pub fn colors_json(&self) -> Option<String> {
        self.header.colors.as_ref().map(colors_json)
    }

    /// The JSON text of the HitScoreVisualizer config the player had selected; None without one.
    pub fn hsv_json(&self) -> Option<&str> {
        self.header.hsv.as_ref().map(|hsv| hsv.json.as_str())
    }
}

struct Budget {
    left: usize,
}

impl Budget {
    fn spend(&mut self, n: usize) -> Result<(), TarfError> {
        if n > self.left {
            return Err(TarfError::TooMuchDecoded);
        }
        self.left -= n;
        Ok(())
    }
}

fn u32_at(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

/// Raw deflate, at most `limit` bytes of it; nothing may follow its end.
fn inflate_raw(data: &[u8], limit: usize) -> Result<Vec<u8>, TarfError> {
    let mut state = InflateState::new_boxed(DataFormat::Raw);
    let mut chunk = vec![0; INFLATE_CHUNK];
    let mut out = Vec::new();
    let mut input = data;
    loop {
        let step = inflate(&mut state, input, &mut chunk, MZFlush::None);
        input = &input[step.bytes_consumed..];
        if out.len() + step.bytes_written > limit {
            return Err(TarfError::InflateTooLarge);
        }
        out.extend_from_slice(&chunk[..step.bytes_written]);
        match step.status {
            Ok(MZStatus::StreamEnd) if input.is_empty() => return Ok(out),
            Ok(MZStatus::StreamEnd) => return Err(TarfError::InflateTrailing),
            Ok(_) if step.bytes_consumed == 0 && step.bytes_written == 0 => {
                return Err(TarfError::InflateTruncated)
            }
            Ok(_) => {}
            Err(MZError::Buf) => return Err(TarfError::InflateTruncated),
            Err(_) => return Err(TarfError::InflateInvalid),
        }
    }
}

/// A recording from its bytes.
pub fn parse(bytes: &[u8]) -> Result<Tarf, TarfError> {
    if bytes.len() < 8 || &bytes[..4] != b"TARF" {
        return Err(TarfError::InvalidHeader);
    }
    let major = u16::from_le_bytes([bytes[4], bytes[5]]);
    if major != 1 {
        return Err(TarfError::MajorVersion(major));
    }
    let mut header: Option<Header> = None;
    let mut footer: Option<Footer> = None;
    let mut interrupted = false;
    let mut frames = Vec::new();
    let mut events = Vec::new();
    let mut budget = Budget { left: MAX_DECODED };
    let mut records = 0;
    let mut at = 8;
    while at < bytes.len() {
        if bytes.len() - at < RECORD_HEAD {
            interrupted = true;
            break;
        }
        records += 1;
        if records > MAX_RECORDS {
            return Err(TarfError::TooManyRecords);
        }
        let kind = bytes[at];
        let codec = bytes[at + 1];
        let stored = u32_at(bytes, at + 4);
        let decoded = u32_at(bytes, at + 8);
        let checksum = u32_at(bytes, at + 12) as u32;
        let limit = if kind == HEADER {
            MAX_HEADER
        } else {
            MAX_RECORD
        };
        if stored > limit || decoded > limit {
            return Err(TarfError::RecordTooLarge(at));
        }
        if stored > bytes.len() - at - RECORD_HEAD {
            interrupted = true;
            break;
        }
        budget.spend(decoded)?;
        let raw = &bytes[at + RECORD_HEAD..at + RECORD_HEAD + stored];
        let inflated;
        let payload = match codec {
            STORED => raw,
            DEFLATED => {
                inflated = inflate_raw(raw, decoded)?;
                &inflated[..]
            }
            other => return Err(TarfError::Codec(other)),
        };
        if payload.len() != decoded || CRC32.checksum(payload) != checksum {
            return Err(TarfError::Checksum(at));
        }
        if header.is_none() && kind != HEADER {
            return Err(TarfError::HeaderNotFirst);
        }
        if footer.is_some() {
            return Err(TarfError::AfterFooter);
        }
        match kind {
            HEADER if header.is_some() => return Err(TarfError::SecondHeader),
            HEADER => header = Some(wire::decode(payload)?),
            MOTION => {
                let block: MotionBlock = wire::decode(payload)?;
                if block.first_frame_index as usize != frames.len() {
                    return Err(TarfError::MotionOutOfSequence);
                }
                if frames.len() + block.frame_count as usize > MAX_FRAMES {
                    return Err(TarfError::TooManyFrames);
                }
                let encoding = header.as_ref().and_then(|h| h.motion_encoding.as_ref());
                motion_frames(&block, encoding, &mut frames)?;
            }
            EVENTS => {
                let batch: EventBatch = wire::decode(payload)?;
                if events.len() + batch.events.len() > MAX_EVENTS {
                    return Err(TarfError::TooManyEvents);
                }
                events.extend(batch.events);
            }
            FOOTER => footer = Some(wire::decode(payload)?),
            _ => {}
        }
        at += RECORD_HEAD + stored;
    }
    let header = header.ok_or(TarfError::NoHeader)?;
    // Array.prototype.sort with (a, b) => Number(a.timeUs) - Number(b.timeUs): stable
    events.sort_by(|a, b| {
        (a.time_us as f64 - b.time_us as f64)
            .partial_cmp(&0.0)
            .unwrap_or(Ordering::Equal)
    });
    let info = info(&header, footer.as_ref());
    let files = header.map.as_ref().map_or(&[][..], |m| &m.files[..]);
    let map_files = map_files(files, &mut budget)?;
    let replay = replay(info, frames, &events, &header);
    Ok(Tarf {
        interrupted: interrupted || footer.is_none(),
        header,
        footer,
        events,
        replay,
        map_files,
    })
}

/// JavaScript's Number.isSafeInteger.
fn safe_integer(v: f64) -> bool {
    v.trunc() == v && v.abs() <= MAX_SAFE as f64
}

/// A block's frames: each value predicted from the two frames before it in the block (a straight line), plus its
/// zigzag residual.
fn motion_frames(
    block: &MotionBlock,
    encoding: Option<&MotionEncoding>,
    frames: &mut Vec<bsor::Frame>,
) -> Result<(), TarfError> {
    let encoding = encoding
        .filter(|e| e.position_step_nm > 0 && e.rotation_step_nano > 0)
        .ok_or(TarfError::MotionEncoding)?;
    // Each frame needs at least 23 bytes, even when every residual is zero.
    if block.frame_count as usize > block.frames.len() / FRAME_VALUES {
        return Err(TarfError::MotionTruncated);
    }
    let mut reader = Reader::new(&block.frames);
    let mut previous: Option<[f64; FRAME_VALUES]> = None;
    let mut before: Option<[f64; FRAME_VALUES]> = None;
    for _ in 0..block.frame_count {
        let mut values = [0.0; FRAME_VALUES];
        for (k, value) in values.iter_mut().enumerate() {
            let predicted = match (previous, before) {
                (Some(last), Some(second)) => 2.0 * last[k] - second[k],
                (Some(last), None) => last[k],
                _ => 0.0,
            };
            *value = predicted + signed(reader.varint()?)? as f64;
        }
        if !values.iter().all(|&v| safe_integer(v)) {
            return Err(TarfError::MotionBeyondExactRange);
        }
        frames.push(frame(&values, encoding));
        before = previous;
        previous = Some(values);
    }
    if reader.at != block.frames.len() {
        return Err(TarfError::MotionTrailing);
    }
    Ok(())
}

/// V8's Math.hypot (the page ran in Chrome and node): the squares of the magnitudes scaled by the largest, summed with
/// Kahan's compensation. Firefox's can differ in the last bit.
fn hypot(values: &[f64]) -> f64 {
    let max = values.iter().fold(0.0, |max: f64, v| max.max(v.abs()));
    if max == f64::INFINITY {
        return f64::INFINITY;
    }
    if values.iter().any(|v| v.is_nan()) {
        return f64::NAN;
    }
    if max == 0.0 {
        return 0.0;
    }
    let mut sum = 0.0;
    let mut compensation = 0.0;
    for v in values {
        let n = v.abs() / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}

fn frame(values: &[f64; FRAME_VALUES], encoding: &MotionEncoding) -> bsor::Frame {
    let p = f64::from(encoding.position_step_nm) / 1e9;
    let q = f64::from(encoding.rotation_step_nano) / 1e9;
    let pose = |start: usize| {
        let mut rotation = [0.0; 4];
        for (i, r) in rotation.iter_mut().enumerate() {
            *r = values[start + 3 + i] * q;
        }
        let length = hypot(&rotation);
        if length > 0.0 {
            for r in &mut rotation {
                *r /= length;
            }
        }
        Pose {
            position: bsor::Vec3 {
                x: js_f32(values[start] * p),
                y: js_f32(values[start + 1] * p),
                z: js_f32(values[start + 2] * p),
            },
            rotation: bsor::Quat {
                x: js_f32(rotation[0]),
                y: js_f32(rotation[1]),
                z: js_f32(rotation[2]),
                w: js_f32(rotation[3]),
            },
        }
    };
    bsor::Frame {
        time: js_f32(values[0] / 1e6),
        fps: to_int32(values[1]),
        head: pose(2),
        left: pose(9),
        right: pose(16),
    }
}

/// BSOR's ReplayInfo of the recording.
fn info(header: &Header, footer: Option<&Footer>) -> ReplayInfo {
    let player = header.player.clone().unwrap_or_default();
    let map = header.map.clone().unwrap_or_default();
    let settings = header.settings.clone().unwrap_or_default();
    // Practice is for practice plays only, yet writers also send the neutral {startTime: 0, songSpeed: 1}.
    let practice = settings
        .practice
        .as_ref()
        .filter(|p| p.start_time > 0.0 || p.song_speed != 1.0);
    let version = match &header.recorder {
        Some(r) if r.source == ReplaySource::Bsor => r.source_version.clone(),
        recorder => {
            let version = recorder.as_ref().map_or("", |r| r.source_version.as_str());
            format!("TARF {}", if version.is_empty() { "1" } else { version })
        }
    };
    let height = settings.player_height;
    let fail_time = match footer {
        Some(f) if f.completion == Completion::Failed => f.end_time_us.unwrap_or(0) as f64 / 1e6,
        _ => 0.0,
    };
    ReplayInfo {
        version,
        game_version: player.game_version,
        timestamp: js_number((header.recorded_at_unix_ms as f64 / 1000.0).floor()),
        player_id: player.id,
        player_name: player.name,
        platform: bsor_platform(&player.platform).to_owned(),
        tracking_system: player.tracking_system,
        hmd: player.hmd,
        controller: player.controller,
        hash: if map.hash.is_empty() {
            map.level_id
        } else {
            map.hash
        },
        song_name: map.song_name,
        mapper: map.mapper,
        difficulty: usize::try_from(map.difficulty.value())
            .ok()
            .and_then(|i| DIFFICULTIES.get(i))
            .filter(|name| !name.is_empty())
            .unwrap_or(&"ExpertPlus")
            .to_string(),
        mode: if map.characteristic.is_empty() {
            "Standard".to_owned()
        } else {
            map.characteristic
        },
        environment: map.environment,
        modifiers: bsor_modifiers(&settings.modifiers),
        score: footer.and_then(|f| f.final_score).unwrap_or(0),
        jump_distance: js_f32(settings.jump_distance.map_or(0.0, f64::from)),
        left_handed: settings.left_handed,
        height: if height == 0.0 || height.is_nan() {
            1.7
        } else {
            height
        },
        start_time: js_f32(practice.map_or(0.0, |p| f64::from(p.start_time))),
        fail_time: js_f32(fail_time),
        speed: practice
            .map(|p| p.song_speed)
            .filter(|s| s.is_finite() && *s > 0.0)
            .unwrap_or(0.0),
    }
}

fn vector(v: Option<&Vector3>) -> bsor::Vec3 {
    v.map_or_else(bsor::Vec3::default, |v| vec3(v.x, v.y, v.z))
}

fn rotation(q: &Quaternion) -> bsor::Quat {
    quat(q.x, q.y, q.z, q.w)
}

/// A good, bad, missed or bomb note's record.
fn note(e: &NoteEvent, time: f64) -> bsor::NoteEvent {
    let kind = e.kind.value();
    let identity = e.note.as_ref();
    let note_id = identity.map_or(0, |n| {
        n.bsor_note_id.unwrap_or_else(|| {
            // Structured identities match by time, cell, color and direction (the loaded map supplies scoring types).
            to_int32(
                f64::from(n.line_index) * 1000.0
                    + f64::from(n.line_layer) * 100.0
                    + f64::from(n.color_type) * 10.0
                    + f64::from(n.cut_direction),
            )
        })
    });
    let cut = matches!(kind, 1 | 2).then(|| {
        let c = e.cut.as_ref();
        let f = |value: fn(&super::schema::tarf::NoteCut) -> f32| {
            c.map_or(0.0, |c| js_f32(f64::from(value(c))))
        };
        NoteCutInfo {
            speed_ok: c.and_then(|c| c.speed_ok).unwrap_or(true),
            direction_ok: c.is_some_and(|c| c.direction_ok),
            // `cut.saberType === note.colorType`, either absent being undefined
            saber_type_ok: c
                .and_then(|c| c.saber_type_ok)
                .unwrap_or(match (c, identity) {
                    (Some(c), Some(n)) => c.saber_type == n.color_type,
                    (None, None) => true,
                    _ => false,
                }),
            was_cut_too_soon: c.and_then(|c| c.was_cut_too_soon).unwrap_or(false),
            saber_speed: f(|c| c.saber_speed),
            saber_dir: vector(c.and_then(|c| c.saber_direction.as_ref())),
            saber_type: c.map_or(0, |c| c.saber_type),
            time_deviation: c
                .and_then(|c| c.time_deviation)
                .map_or(0.0, |t| js_f32(f64::from(t))),
            cut_dir_deviation: f(|c| c.cut_direction_deviation),
            cut_point: vector(c.and_then(|c| c.cut_point.as_ref())),
            cut_normal: vector(c.and_then(|c| c.cut_normal.as_ref())),
            cut_distance_to_center: f(|c| c.cut_distance_to_center),
            cut_angle: f(|c| c.cut_angle),
            before_cut_rating: f(|c| c.before_cut_rating),
            after_cut_rating: f(|c| c.after_cut_rating),
        }
    });
    bsor::NoteEvent {
        note_id,
        event_time: js_f32(time),
        spawn_time: identity.map_or(0.0, |n| js_f32(f64::from(n.time))),
        event_type: NoteEventType::from_raw(kind - 1),
        cut,
    }
}

fn wall(e: &WallEvent, time: f64) -> bsor::WallEvent {
    let identity = e.wall.as_ref();
    let wall_id = identity.map_or(0, |w| match (w.bsor_wall_id, w.line_index, w.width) {
        (Some(id), _, _) => id,
        (None, Some(line), Some(width)) => to_int32(
            f64::from(line) * 100.0
                + f64::from(w.line_layer.unwrap_or(0)) * 10.0
                + f64::from(width),
        ),
        // NaN || 0
        _ => 0,
    });
    bsor::WallEvent {
        wall_id,
        energy: js_f32(f64::from(e.energy)),
        time: js_f32(time),
        spawn_time: identity.map_or(0.0, |w| js_f32(f64::from(w.time))),
    }
}

fn offsets(header: &Header) -> Option<bsor::ControllerOffsets> {
    let o = header.controller_offsets.as_ref()?;
    let pose = |offset: &ControllerOffset| -> Option<Pose> {
        Some(Pose {
            position: vector(offset.position.as_ref()),
            rotation: rotation(offset.quaternion.as_ref()?),
        })
    };
    Some(bsor::ControllerOffsets {
        left: pose(o.left.as_ref()?)?,
        right: pose(o.right.as_ref()?)?,
    })
}

fn replay(info: ReplayInfo, frames: Vec<bsor::Frame>, events: &[Event], header: &Header) -> Replay {
    let mut replay = Replay {
        info,
        frames,
        controller_offsets: offsets(header),
        ..Replay::default()
    };
    for e in events {
        let time = e.time_us as f64 / 1e6;
        if let Some(n) = e.note.as_ref().filter(|n| matches!(n.kind.value(), 1..=4)) {
            replay.notes.push(note(n, time));
        } else if let Some(w) = &e.wall {
            replay.walls.push(wall(w, time));
        } else if let Some(h) = &e.height {
            replay.heights.push(bsor::HeightEvent {
                height: js_f32(f64::from(h.height)),
                time: js_f32(time),
            });
        } else if let Some(p) = &e.pause {
            replay.pauses.push(bsor::PauseEvent {
                duration: js_round(p.duration_ms as f64 / 1000.0) as i64,
                time: js_f32(time),
            });
        }
    }
    replay.custom_data = header
        .source_extensions
        .iter()
        .filter(|e| e.version == 1)
        .filter_map(|e| {
            Some(bsor::CustomDataEntry {
                key: e.id.strip_prefix(CUSTOM_DATA)?.to_owned(),
                data: e.payload.clone(),
            })
        })
        .collect();
    replay
}

fn map_files(
    files: &[super::schema::tarf::MapFile],
    budget: &mut Budget,
) -> Result<Option<Vec<MapFile>>, TarfError> {
    let mut out: Vec<MapFile> = Vec::new();
    for file in files {
        let data = match file.encoding {
            MapFileEncoding::Stored => file.data.clone(),
            MapFileEncoding::Deflate | MapFileEncoding::PackedJson => {
                let mut data = inflate_raw(&file.data, budget.left)?;
                if file.encoding == MapFileEncoding::PackedJson {
                    data = packed_json::unpack(&data, budget.left as u64)?.into_bytes();
                }
                budget.spend(data.len())?;
                data
            }
            // a newer writer's: the map by its hash instead
            _ => return Ok(None),
        };
        match out.iter_mut().find(|f| f.name == file.name) {
            Some(f) => f.data = data,
            None => out.push(MapFile {
                name: file.name.clone(),
                data,
            }),
        }
    }
    Ok((!out.is_empty()).then_some(out))
}

fn colors_json(colors: &ColorScheme) -> String {
    let color = |c: &Color| {
        Json::Obj(
            [("r", c.r), ("g", c.g), ("b", c.b), ("a", c.a)]
                .into_iter()
                .map(|(k, v)| (k.to_owned(), Json::Num(f64::from(v))))
                .collect(),
        )
    };
    let mut object: Vec<(String, Json)> = [
        ("saberA", &colors.saber_a),
        ("saberB", &colors.saber_b),
        ("obstacle", &colors.obstacle),
        ("environment0", &colors.environment_0),
        ("environment1", &colors.environment_1),
        ("environmentWhite", &colors.environment_white),
        ("environment0Boost", &colors.environment_0_boost),
        ("environment1Boost", &colors.environment_1_boost),
        ("environmentWhiteBoost", &colors.environment_white_boost),
    ]
    .into_iter()
    .filter_map(|(key, c)| Some((key.to_owned(), color(c.as_ref()?))))
    .collect();
    if let Some(boost) = colors.supports_environment_boost {
        object.push(("supportsEnvironmentBoost".to_owned(), Json::Bool(boost)));
    }
    Json::Obj(object).stringify()
}
