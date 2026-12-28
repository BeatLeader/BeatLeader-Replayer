//! A WebM file's first video track (Vivify's VideoPlayer clips), for decoders that take the coded frames. Keyframes by
//! the SimpleBlock flag or a BlockGroup without ReferenceBlock; lacing none or fixed-size (video uses no other).

mod ebml;
mod element_ids;
#[cfg(test)]
mod tests;

use self::ebml::{children, float, size_at, uint, Element};
use self::element_ids::*;
use super::CodedSample;

const DEFAULT_TIMECODE_SCALE: f64 = 1_000_000.0;
const TRACK_TYPE_VIDEO: u64 = 1;
const FALLBACK_FRAME_DURATION: f64 = 1.0 / 30.0;
const SIMPLE_BLOCK_KEYFRAME: u8 = 0x80;
const LACING_NONE: u8 = 0;
const LACING_FIXED_SIZE: u8 = 2;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum VideoCodec {
    Vp8,
    Vp9,
    /// Its codec ID.
    Other(String),
}

impl VideoCodec {
    fn from_id(id: String) -> VideoCodec {
        match id.as_str() {
            "V_VP8" => VideoCodec::Vp8,
            "V_VP9" => VideoCodec::Vp9,
            _ => VideoCodec::Other(id),
        }
    }
}

/// Matroska's Colour element (ISO/IEC 23091-4 codes; None: not stated).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Colour {
    pub(crate) matrix: Option<u8>,
    pub(crate) range: Option<u8>,
    pub(crate) transfer: Option<u8>,
    pub(crate) primaries: Option<u8>,
    pub(crate) bits: Option<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Track {
    pub(crate) codec: VideoCodec,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) codec_private: Vec<u8>,
    pub(crate) colour: Colour,
    pub(crate) samples: Vec<CodedSample>,
    pub(crate) duration: f64,
}

/// The file's first video track and its frames.
pub(crate) fn demux(bytes: &[u8]) -> Result<Track, String> {
    let top = children(bytes, 0, bytes.len())?;
    if top.first().map(|e| e.id) != Some(EBML) {
        return Err("not a WebM file (no EBML header)".into());
    }
    let segment = top.iter().find(|e| e.id == SEGMENT).ok_or("no Segment")?;
    // a Segment of unknown size runs to the file's end
    let segment_end = if segment.unknown_size {
        bytes.len()
    } else {
        segment.end
    };
    let segment = children(bytes, segment.body, segment_end)?;
    let (timecode_scale, duration) = match segment.iter().find(|e| e.id == INFO) {
        Some(info) => read_info(bytes, *info)?,
        None => (DEFAULT_TIMECODE_SCALE, 0.0),
    };
    let tracks = segment.iter().find(|e| e.id == TRACKS).ok_or("no Tracks")?;
    let entry = first_video_track(bytes, *tracks)?.ok_or("no video track")?;
    let mut blocks = BlockReader {
        bytes,
        track_number: entry.number,
        timecode_scale,
        frames: Vec::new(),
    };
    for cluster in segment.iter().filter(|e| e.id == CLUSTER) {
        blocks.read_cluster(*cluster)?;
    }
    if blocks.frames.is_empty() {
        return Err("no frames".into());
    }
    let file_end = (duration > 0.0).then(|| duration * timecode_scale / 1e9);
    let samples = timed_samples(&blocks.frames, entry.default_duration, file_end);
    let duration = file_end.unwrap_or_else(|| samples.last().map_or(0.0, |s| s.pts + s.duration));
    Ok(Track {
        codec: VideoCodec::from_id(entry.codec_id),
        width: entry.width,
        height: entry.height,
        codec_private: entry.codec_private,
        colour: entry.colour,
        samples,
        duration,
    })
}

/// The timecode scale (ns per tick) and the duration in ticks.
fn read_info(bytes: &[u8], info: Element) -> Result<(f64, f64), String> {
    let mut timecode_scale = DEFAULT_TIMECODE_SCALE;
    let mut duration = 0.0;
    for element in children(bytes, info.body, info.end)? {
        match element.id {
            TIMECODE_SCALE => timecode_scale = uint(bytes, element) as f64,
            DURATION => duration = float(bytes, element),
            _ => {}
        }
    }
    Ok((timecode_scale, duration))
}

#[derive(Default)]
struct TrackEntry {
    number: u64,
    track_type: u64,
    /// s
    default_duration: f64,
    codec_id: String,
    codec_private: Vec<u8>,
    width: u32,
    height: u32,
    colour: Colour,
}

fn first_video_track(bytes: &[u8], tracks: Element) -> Result<Option<TrackEntry>, String> {
    for entry in children(bytes, tracks.body, tracks.end)?
        .into_iter()
        .filter(|e| e.id == TRACK_ENTRY)
    {
        let entry = read_track_entry(bytes, entry)?;
        if entry.track_type == TRACK_TYPE_VIDEO {
            return Ok(Some(entry));
        }
    }
    Ok(None)
}

fn read_track_entry(bytes: &[u8], entry: Element) -> Result<TrackEntry, String> {
    let mut track = TrackEntry::default();
    let mut default_duration_ns = 0u64;
    for element in children(bytes, entry.body, entry.end)? {
        let payload = &bytes[element.body..element.end];
        match element.id {
            TRACK_NUMBER => track.number = uint(bytes, element),
            TRACK_TYPE => track.track_type = uint(bytes, element),
            CODEC_ID => {
                track.codec_id = String::from_utf8_lossy(payload)
                    .trim_end_matches('\0')
                    .to_owned()
            }
            CODEC_PRIVATE => track.codec_private = payload.to_vec(),
            DEFAULT_DURATION => default_duration_ns = uint(bytes, element),
            VIDEO => read_video(bytes, element, &mut track)?,
            _ => {}
        }
    }
    track.default_duration = default_duration_ns as f64 / 1e9;
    Ok(track)
}

fn read_video(bytes: &[u8], video: Element, track: &mut TrackEntry) -> Result<(), String> {
    for element in children(bytes, video.body, video.end)? {
        match element.id {
            PIXEL_WIDTH => track.width = uint(bytes, element) as u32,
            PIXEL_HEIGHT => track.height = uint(bytes, element) as u32,
            COLOUR => read_colour(bytes, element, &mut track.colour)?,
            _ => {}
        }
    }
    Ok(())
}

fn read_colour(bytes: &[u8], colour_element: Element, colour: &mut Colour) -> Result<(), String> {
    for element in children(bytes, colour_element.body, colour_element.end)? {
        let code = Some(uint(bytes, element).min(255) as u8);
        match element.id {
            MATRIX_COEFFICIENTS => colour.matrix = code,
            BITS_PER_CHANNEL => colour.bits = code,
            RANGE => colour.range = code,
            TRANSFER_CHARACTERISTICS => colour.transfer = code,
            PRIMARIES => colour.primaries = code,
            _ => {}
        }
    }
    Ok(())
}

struct BlockFrame {
    pts: f64,
    offset: usize,
    size: usize,
    keyframe: bool,
    /// A BlockGroup's BlockDuration.
    duration: Option<f64>,
}

enum BlockKind {
    /// Its flags tell a keyframe.
    Simple,
    Grouped {
        keyframe: bool,
    },
}

/// The one track's frames from the clusters' blocks.
struct BlockReader<'a> {
    bytes: &'a [u8],
    track_number: u64,
    timecode_scale: f64,
    frames: Vec<BlockFrame>,
}

impl BlockReader<'_> {
    fn seconds(&self, ticks: i64) -> f64 {
        ticks as f64 * self.timecode_scale / 1e9
    }

    fn read_cluster(&mut self, cluster: Element) -> Result<(), String> {
        let mut cluster_time = 0i64;
        for element in children(self.bytes, cluster.body, cluster.end)? {
            match element.id {
                TIMECODE => cluster_time = uint(self.bytes, element) as i64,
                SIMPLE_BLOCK => self.read_block(element, cluster_time, BlockKind::Simple, None)?,
                BLOCK_GROUP => self.read_block_group(element, cluster_time)?,
                _ => {}
            }
        }
        Ok(())
    }

    fn read_block_group(&mut self, group: Element, cluster_time: i64) -> Result<(), String> {
        let group_elements = children(self.bytes, group.body, group.end)?;
        let referenced = group_elements.iter().any(|e| e.id == REFERENCE_BLOCK);
        let duration = group_elements
            .iter()
            .find(|e| e.id == BLOCK_DURATION)
            .map(|e| self.seconds(uint(self.bytes, *e) as i64));
        if let Some(block) = group_elements.iter().find(|e| e.id == BLOCK) {
            let kind = BlockKind::Grouped {
                keyframe: !referenced,
            };
            self.read_block(*block, cluster_time, kind, duration)?;
        }
        Ok(())
    }

    /// The track number, the time relative to the cluster's, the flags, then the frame data.
    fn read_block(
        &mut self,
        block: Element,
        cluster_time: i64,
        kind: BlockKind,
        duration: Option<f64>,
    ) -> Result<(), String> {
        let bytes = self.bytes;
        let (track_number, number_length) = size_at(bytes, block.body).ok_or("a broken block")?;
        if track_number != Some(self.track_number) {
            return Ok(());
        }
        let at = block.body + number_length;
        let relative_time = crate::bytes::get_array(bytes, at)
            .map(i16::from_be_bytes)
            .ok_or("a broken block")?;
        let flags = *bytes.get(at + 2).ok_or("a broken block")?;
        let keyframe = match kind {
            BlockKind::Simple => flags & SIMPLE_BLOCK_KEYFRAME != 0,
            BlockKind::Grouped { keyframe } => keyframe,
        };
        let pts = self.seconds(cluster_time + i64::from(relative_time));
        let data = at + 3;
        let data_size = block.end.checked_sub(data);
        match (flags >> 1) & 3 {
            LACING_NONE => self.frames.push(BlockFrame {
                pts,
                offset: data,
                size: data_size.ok_or("a broken block")?,
                keyframe,
                duration,
            }),
            LACING_FIXED_SIZE => {
                let count = usize::from(*bytes.get(data).ok_or("a broken lace")?) + 1;
                let each = data_size
                    .and_then(|size| size.checked_sub(1))
                    .ok_or("a broken lace")?
                    / count;
                for k in 0..count {
                    self.frames.push(BlockFrame {
                        pts,
                        offset: data + 1 + k * each,
                        size: each,
                        keyframe: keyframe && k == 0,
                        duration: None,
                    });
                }
            }
            lacing => return Err(format!("a laced block (lacing {lacing}) is not read")),
        }
        Ok(())
    }
}

/// Each frame lasts until the next one starts; the last its stated duration, else the track's default, else until the
/// file's Duration, else 1/30 s.
fn timed_samples(
    frames: &[BlockFrame],
    default_duration: f64,
    file_end: Option<f64>,
) -> Vec<CodedSample> {
    frames
        .iter()
        .enumerate()
        .map(|(i, frame)| {
            let until_next = frames
                .get(i + 1)
                .map(|next| next.pts - frame.pts)
                .filter(|d| *d > 0.0);
            let duration = frame
                .duration
                .filter(|d| *d > 0.0)
                .or(until_next)
                .or((default_duration > 0.0).then_some(default_duration))
                .or(file_end
                    .filter(|_| i + 1 == frames.len())
                    .map(|end| end - frame.pts)
                    .filter(|d| *d > 0.0))
                .unwrap_or(FALLBACK_FRAME_DURATION);
            CodedSample {
                offset: frame.offset,
                size: frame.size,
                dts: frame.pts,
                pts: frame.pts,
                duration,
                keyframe: frame.keyframe,
            }
        })
        .collect()
}
