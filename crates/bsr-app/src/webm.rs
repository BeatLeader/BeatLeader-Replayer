//! A WebM (Matroska) file's first video track read without a crate, for decoders that take the coded frames
//! (VideoToolbox; Vivify's VideoPlayer clips are WebM): Info, Tracks, then every Cluster's SimpleBlocks and BlockGroups
//! of that track (a Cluster of unknown size ends at the next top-level element); keyframes by the SimpleBlock flag or a
//! BlockGroup without ReferenceBlock. Lacing: none or fixed-size (video never uses the others). Also the VP9 keyframe
//! header's colour config, which a VP9 decoder's configuration needs.

#![allow(dead_code)]

use crate::mp4::VSample;

/// Matroska's Colour element (ISO/IEC 23091-4 codes; None: not stated).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Colour {
    pub matrix: Option<u8>,
    pub range: Option<u8>,
    pub transfer: Option<u8>,
    pub primaries: Option<u8>,
    pub bits: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub private: Vec<u8>,
    pub colour: Colour,
    pub samples: Vec<VSample>,
    pub duration: f64,
}

const EBML: u32 = 0x1A45_DFA3;
const SEGMENT: u32 = 0x1853_8067;
const INFO: u32 = 0x1549_A966;
const TIMECODE_SCALE: u32 = 0x2A_D7B1;
const DURATION: u32 = 0x4489;
const TRACKS: u32 = 0x1654_AE6B;
const TRACK_ENTRY: u32 = 0xAE;
const TRACK_NUMBER: u32 = 0xD7;
const TRACK_TYPE: u32 = 0x83;
const CODEC_ID: u32 = 0x86;
const CODEC_PRIVATE: u32 = 0x63A2;
const DEFAULT_DURATION: u32 = 0x23_E383;
const VIDEO: u32 = 0xE0;
const PIXEL_WIDTH: u32 = 0xB0;
const PIXEL_HEIGHT: u32 = 0xBA;
const COLOUR: u32 = 0x55B0;
const CLUSTER: u32 = 0x1F43_B675;
const TIMECODE: u32 = 0xE7;
const SIMPLE_BLOCK: u32 = 0xA3;
const BLOCK_GROUP: u32 = 0xA0;
const BLOCK: u32 = 0xA1;
const BLOCK_DURATION: u32 = 0x9B;
const REFERENCE_BLOCK: u32 = 0xFB;
/// The Segment's children: where a Cluster of unknown size ends.
const TOP: [u32; 8] = [
    0x114D_9B74,
    INFO,
    TRACKS,
    CLUSTER,
    0x1C53_BB6B,
    0x1254_C367,
    0x1043_A770,
    0x1941_A469,
];

/// An element ID at `i` (its marker bits kept, as the IDs are written): (id, its length).
fn id_at(b: &[u8], i: usize) -> Option<(u32, usize)> {
    let first = *b.get(i)?;
    let len = first.leading_zeros() as usize + 1;
    if len > 4 {
        return None;
    }
    let mut v = 0u32;
    for k in 0..len {
        v = (v << 8) | u32::from(*b.get(i + k)?);
    }
    Some((v, len))
}

/// A data size at `i`: (the size, None when "unknown" (all ones), its length).
fn size_at(b: &[u8], i: usize) -> Option<(Option<u64>, usize)> {
    let first = *b.get(i)?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 {
        return None;
    }
    let mut v = u64::from(first) & (0xff >> len);
    let mut ones = v == (0xff >> len);
    for k in 1..len {
        let x = *b.get(i + k)?;
        ones &= x == 0xff;
        v = (v << 8) | u64::from(x);
    }
    Some((if ones { None } else { Some(v) }, len))
}

/// An element: its ID, its payload's start and end (an unknown size: `to`).
#[derive(Clone, Copy, Debug)]
struct El {
    id: u32,
    body: usize,
    end: usize,
    unknown: bool,
}

fn el_at(b: &[u8], i: usize, to: usize) -> Option<El> {
    let (id, il) = id_at(b, i)?;
    let (size, sl) = size_at(b, i + il)?;
    let body = i + il + sl;
    let end = match size {
        Some(s) => body.checked_add(usize::try_from(s).ok()?)?,
        None => to,
    };
    if end > to || body > to {
        return None;
    }
    Some(El {
        id,
        body,
        end,
        unknown: size.is_none(),
    })
}

fn uint(b: &[u8], e: El) -> u64 {
    b[e.body..e.end]
        .iter()
        .take(8)
        .fold(0u64, |v, x| (v << 8) | u64::from(*x))
}

fn float(b: &[u8], e: El) -> f64 {
    match e.end - e.body {
        4 => f64::from(f32::from_be_bytes(
            b[e.body..e.end].try_into().unwrap_or([0; 4]),
        )),
        8 => f64::from_be_bytes(b[e.body..e.end].try_into().unwrap_or([0; 8])),
        _ => 0.0,
    }
}

/// The children of `b[from..to]` (an unknown-sized child ends where the next top-level element starts).
fn children(b: &[u8], from: usize, to: usize) -> Result<Vec<El>, String> {
    let mut out = Vec::new();
    let mut i = from;
    while i < to {
        let Some(mut e) = el_at(b, i, to) else {
            // a file cut short: what came before it
            break;
        };
        if e.unknown {
            e.end = next_top(b, e.body, to);
        }
        out.push(e);
        if e.end <= i {
            return Err(format!("a broken element at {i}"));
        }
        i = e.end;
    }
    Ok(out)
}

/// Where an unknown-sized element's content ends: the next top-level element's start inside it, else `to`.
fn next_top(b: &[u8], from: usize, to: usize) -> usize {
    let mut i = from;
    while i < to {
        let Some(e) = el_at(b, i, to) else { return to };
        if TOP.contains(&e.id) {
            return i;
        }
        // a child of unknown size: its own content goes to the same end
        i = if e.unknown { e.body } else { e.end };
    }
    to
}

/// The file's first video track and its frames.
pub fn demux(b: &[u8]) -> Result<Track, String> {
    let top = children(b, 0, b.len())?;
    if top.first().map(|e| e.id) != Some(EBML) {
        return Err("not a WebM file (no EBML header)".into());
    }
    let seg = top.iter().find(|e| e.id == SEGMENT).ok_or("no Segment")?;
    // the Segment's own size may be unknown: its children run to the file's end
    let seg_end = if seg.unknown { b.len() } else { seg.end };
    let kids = children(b, seg.body, seg_end)?;
    let mut scale = 1_000_000.0f64;
    let mut duration = 0.0;
    if let Some(info) = kids.iter().find(|e| e.id == INFO) {
        for e in children(b, info.body, info.end)? {
            match e.id {
                TIMECODE_SCALE => scale = uint(b, e) as f64,
                DURATION => duration = float(b, e),
                _ => {}
            }
        }
    }
    let tracks = kids.iter().find(|e| e.id == TRACKS).ok_or("no Tracks")?;
    let mut track = Track::default();
    let mut number = None;
    let mut default_duration = 0.0;
    for entry in children(b, tracks.body, tracks.end)?
        .into_iter()
        .filter(|e| e.id == TRACK_ENTRY)
    {
        let mut t = Track::default();
        let (mut num, mut kind, mut dd) = (0u64, 0u64, 0u64);
        for e in children(b, entry.body, entry.end)? {
            match e.id {
                TRACK_NUMBER => num = uint(b, e),
                TRACK_TYPE => kind = uint(b, e),
                CODEC_ID => {
                    t.codec = String::from_utf8_lossy(&b[e.body..e.end])
                        .trim_end_matches('\0')
                        .to_owned()
                }
                CODEC_PRIVATE => t.private = b[e.body..e.end].to_vec(),
                DEFAULT_DURATION => dd = uint(b, e),
                VIDEO => {
                    for v in children(b, e.body, e.end)? {
                        match v.id {
                            PIXEL_WIDTH => t.width = uint(b, v) as u32,
                            PIXEL_HEIGHT => t.height = uint(b, v) as u32,
                            COLOUR => {
                                for c in children(b, v.body, v.end)? {
                                    let x = Some(uint(b, c).min(255) as u8);
                                    match c.id {
                                        0x55B1 => t.colour.matrix = x,
                                        0x55B2 => t.colour.bits = x,
                                        0x55B9 => t.colour.range = x,
                                        0x55BA => t.colour.transfer = x,
                                        0x55BB => t.colour.primaries = x,
                                        _ => {}
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        if kind == 1 {
            number = Some(num);
            default_duration = dd as f64 / 1e9;
            track = t;
            break;
        }
    }
    let number = number.ok_or("no video track")?;
    let secs = |tc: i64| tc as f64 * scale / 1e9;
    // the frames: (pts, offset, size, key, a stated duration)
    let mut frames: Vec<(f64, usize, usize, bool, Option<f64>)> = Vec::new();
    let block = |b: &[u8],
                 body: usize,
                 end: usize,
                 cluster: i64,
                 simple: bool,
                 key_group: bool,
                 dur: Option<f64>,
                 frames: &mut Vec<(f64, usize, usize, bool, Option<f64>)>|
     -> Result<(), String> {
        let (tn, tl) = size_at(b, body).ok_or("a broken block")?;
        if tn != Some(number) {
            return Ok(());
        }
        let at = body + tl;
        let rel = i16::from_be_bytes(
            b.get(at..at + 2)
                .ok_or("a broken block")?
                .try_into()
                .unwrap_or([0; 2]),
        );
        let flags = *b.get(at + 2).ok_or("a broken block")?;
        let key = if simple { flags & 0x80 != 0 } else { key_group };
        let pts = secs(cluster + i64::from(rel));
        let data = at + 3;
        match (flags >> 1) & 3 {
            0 => frames.push((pts, data, end - data, key, dur)),
            // fixed-size lacing: the count, then equal frames
            2 => {
                let n = usize::from(*b.get(data).ok_or("a broken lace")?) + 1;
                let each = (end - data - 1) / n;
                for k in 0..n {
                    frames.push((pts, data + 1 + k * each, each, key && k == 0, None));
                }
            }
            l => return Err(format!("a laced block (lacing {l}) is not read")),
        }
        Ok(())
    };
    for c in kids.iter().filter(|e| e.id == CLUSTER) {
        let mut tc = 0i64;
        for e in children(b, c.body, c.end)? {
            match e.id {
                TIMECODE => tc = uint(b, e) as i64,
                SIMPLE_BLOCK => block(b, e.body, e.end, tc, true, false, None, &mut frames)?,
                BLOCK_GROUP => {
                    let g = children(b, e.body, e.end)?;
                    let refs = g.iter().any(|x| x.id == REFERENCE_BLOCK);
                    let dur = g
                        .iter()
                        .find(|x| x.id == BLOCK_DURATION)
                        .map(|x| secs(uint(b, *x) as i64));
                    if let Some(bl) = g.iter().find(|x| x.id == BLOCK) {
                        block(b, bl.body, bl.end, tc, false, !refs, dur, &mut frames)?;
                    }
                }
                _ => {}
            }
        }
    }
    if frames.is_empty() {
        return Err("no frames".into());
    }
    // each frame lasts until the next one starts (the last: its stated duration, the track's default, else 1/30 s)
    let n = frames.len();
    track.samples = (0..n)
        .map(|i| {
            let (pts, offset, size, sync, dur) = frames[i];
            let next = frames.get(i + 1).map(|f| f.0 - pts).filter(|d| *d > 0.0);
            let dur = dur
                .filter(|d| *d > 0.0)
                .or(next)
                .unwrap_or(if default_duration > 0.0 {
                    default_duration
                } else {
                    1.0 / 30.0
                });
            VSample {
                offset,
                size,
                dts: pts,
                pts,
                dur,
                sync,
            }
        })
        .collect();
    track.duration = if duration > 0.0 {
        duration * scale / 1e9
    } else {
        track.samples.last().map_or(0.0, |s| s.pts + s.dur)
    };
    Ok(track)
}

/// A VP9 keyframe's uncompressed header: what a decoder's VPCodecConfigurationRecord holds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vp9Config {
    pub profile: u8,
    pub bit_depth: u8,
    /// 0 unknown, 1 BT.601, 2 BT.709, 3 SMPTE-170, 4 SMPTE-240, 5 BT.2020, 6 reserved, 7 sRGB
    pub color_space: u8,
    pub full_range: bool,
    pub subsampling_x: bool,
    pub subsampling_y: bool,
    pub width: u32,
    pub height: u32,
}

/// The header of a VP9 frame that is a shown or hidden keyframe (None for an inter frame, a frame showing an
/// existing one, or bytes that are not VP9).
pub fn vp9_keyframe(frame: &[u8]) -> Option<Vp9Config> {
    let mut r = Bits { b: frame, i: 0 };
    if r.f(2)? != 2 {
        return None;
    }
    let low = r.f(1)?;
    let high = r.f(1)?;
    let profile = (high << 1 | low) as u8;
    if profile == 3 {
        r.f(1)?;
    }
    if r.f(1)? == 1 {
        // show_existing_frame
        return None;
    }
    let frame_type = r.f(1)?;
    let _show = r.f(1)?;
    let _error_resilient = r.f(1)?;
    if frame_type != 0 {
        return None;
    }
    if r.f(8)? != 0x49 || r.f(8)? != 0x83 || r.f(8)? != 0x42 {
        return None;
    }
    let bit_depth = if profile >= 2 {
        if r.f(1)? == 1 {
            12
        } else {
            10
        }
    } else {
        8
    };
    let color_space = r.f(3)? as u8;
    let (full_range, sx, sy) = if color_space != 7 {
        let range = r.f(1)? == 1;
        if profile == 1 || profile == 3 {
            let sx = r.f(1)? == 1;
            let sy = r.f(1)? == 1;
            r.f(1)?;
            (range, sx, sy)
        } else {
            (range, true, true)
        }
    } else {
        if profile == 1 || profile == 3 {
            r.f(1)?;
        }
        (true, false, false)
    };
    let width = r.f(16)? + 1;
    let height = r.f(16)? + 1;
    Some(Vp9Config {
        profile,
        bit_depth,
        color_space,
        full_range,
        subsampling_x: sx,
        subsampling_y: sy,
        width,
        height,
    })
}

/// Most significant bit first.
struct Bits<'a> {
    b: &'a [u8],
    i: usize,
}

impl Bits<'_> {
    fn f(&mut self, n: u32) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..n {
            let byte = *self.b.get(self.i / 8)?;
            v = (v << 1) | u32::from((byte >> (7 - self.i % 8)) & 1);
            self.i += 1;
        }
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(id: u32, body: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        let idb = id.to_be_bytes();
        let skip = idb.iter().position(|x| *x != 0).unwrap_or(3);
        v.extend_from_slice(&idb[skip..]);
        // an 8-byte size (0x01 marker), as muxers write sizes they patch later
        v.push(0x01);
        v.extend_from_slice(&(body.len() as u64).to_be_bytes()[1..]);
        v.extend_from_slice(body);
        v
    }

    fn unknown(id: u32, body: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        let idb = id.to_be_bytes();
        let skip = idb.iter().position(|x| *x != 0).unwrap_or(3);
        v.extend_from_slice(&idb[skip..]);
        v.push(0xff);
        v.extend_from_slice(body);
        v
    }

    fn simple(track: u8, rel: i16, key: bool, fill: u8, n: usize) -> Vec<u8> {
        let mut b = vec![0x80 | track];
        b.extend_from_slice(&rel.to_be_bytes());
        b.push(if key { 0x80 } else { 0 });
        b.extend(std::iter::repeat_n(fill, n));
        el(SIMPLE_BLOCK, &b)
    }

    /// A file of two tracks (audio first), a Cluster of known size with two SimpleBlocks and a BlockGroup, then one of
    /// unknown size before the Cues: the video track's frames, their times by TimecodeScale (1 ms), their keyframes.
    #[test]
    fn reads_the_video_frames() {
        let ebml = el(EBML, &el(0x4282, b"webm"));
        let info = el(
            INFO,
            &[
                el(TIMECODE_SCALE, &[0x0f, 0x42, 0x40]),
                el(DURATION, &1000.0f64.to_be_bytes()),
            ]
            .concat(),
        );
        let audio = el(
            TRACK_ENTRY,
            &[
                el(TRACK_NUMBER, &[1]),
                el(TRACK_TYPE, &[2]),
                el(CODEC_ID, b"A_OPUS"),
            ]
            .concat(),
        );
        let colour = el(COLOUR, &[el(0x55B1, &[1]), el(0x55B9, &[1])].concat());
        let video = el(
            TRACK_ENTRY,
            &[
                el(TRACK_NUMBER, &[2]),
                el(TRACK_TYPE, &[1]),
                el(CODEC_ID, b"V_VP9"),
                el(
                    VIDEO,
                    &[
                        el(PIXEL_WIDTH, &[0x05, 0x00]),
                        el(PIXEL_HEIGHT, &[0x02, 0xd0]),
                        colour,
                    ]
                    .concat(),
                ),
            ]
            .concat(),
        );
        let tracks = el(TRACKS, &[audio, video].concat());
        let group = el(
            BLOCK_GROUP,
            &[
                el(BLOCK, &[&[0x82u8, 0, 66, 0][..], &[30u8; 4][..]].concat()),
                el(REFERENCE_BLOCK, &[0xdf]),
            ]
            .concat(),
        );
        let c1 = el(
            CLUSTER,
            &[
                el(TIMECODE, &[0]),
                simple(2, 0, true, 10, 5),
                simple(1, 0, true, 99, 3),
                simple(2, 33, false, 20, 6),
                group,
            ]
            .concat(),
        );
        let c2 = unknown(
            CLUSTER,
            &[
                el(TIMECODE, &[0x03, 0xe8]),
                simple(2, 0, true, 40, 2),
                simple(2, 33, false, 50, 3),
            ]
            .concat(),
        );
        let cues = el(0x1C53_BB6B, &[0u8; 4]);
        let seg = el(SEGMENT, &[info, tracks, c1, c2, cues].concat());
        let file = [ebml, seg].concat();
        let t = demux(&file).unwrap();
        assert_eq!((t.codec.as_str(), t.width, t.height), ("V_VP9", 1280, 720));
        assert_eq!(
            (t.colour.matrix, t.colour.range, t.colour.primaries),
            (Some(1), Some(1), None)
        );
        assert!((t.duration - 1.0).abs() < 1e-9);
        let got: Vec<(f64, bool, usize)> =
            t.samples.iter().map(|s| (s.pts, s.sync, s.size)).collect();
        assert_eq!(
            got,
            vec![
                (0.0, true, 5),
                (0.033, false, 6),
                (0.066, false, 4),
                (1.0, true, 2),
                (1.033, false, 3)
            ]
        );
        let fills = [10u8, 20, 30, 40, 50];
        for (s, f) in t.samples.iter().zip(fills) {
            assert!(file[s.offset..s.offset + s.size].iter().all(|x| *x == f));
        }
        // each lasts until the next (the last: 1/30 s, nothing else stated)
        assert!(
            (t.samples[2].dur - 0.934).abs() < 1e-9 && (t.samples[4].dur - 1.0 / 30.0).abs() < 1e-9
        );
        assert!(demux(b"not a webm").is_err());
    }

    /// A profile 0 keyframe header (BT.709, studio range, 1280 x 720) and an inter frame.
    #[test]
    fn reads_a_vp9_keyframe_header() {
        // frame marker 10, profile 0 (0, 0), show_existing 0, key 0, show 1, error_res 0 | sync code | cs 2 (010), range
        // 0, width-1 1279, height-1 719
        let mut bits = String::from("10000010");
        bits += "010010011000001101000010";
        bits += "0100";
        bits += &format!("{:016b}{:016b}", 1279, 719);
        while bits.len() % 8 != 0 {
            bits.push('0');
        }
        let bytes: Vec<u8> = bits
            .as_bytes()
            .chunks(8)
            .map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 2).unwrap())
            .collect();
        let c = vp9_keyframe(&bytes).unwrap();
        assert_eq!(
            c,
            Vp9Config {
                profile: 0,
                bit_depth: 8,
                color_space: 2,
                full_range: false,
                subsampling_x: true,
                subsampling_y: true,
                width: 1280,
                height: 720
            }
        );
        // an inter frame (frame_type 1)
        assert!(vp9_keyframe(&[0b1000_0110, 0]).is_none());
    }
}
