use super::box_types::{
    MOVIE_EXTENDS, TRACK, TRACK_EXTENDS, TRACK_FRAGMENT, TRACK_FRAGMENT_DECODE_TIME,
    TRACK_FRAGMENT_HEADER, TRACK_RUN,
};
use super::boxes::{be_u32, be_u64, boxes, child, find, is_version_1, versioned_u64, BoxRange};
use super::TrackSample;

const FLAGS_MASK: u32 = 0x00ff_ffff;
const SAMPLE_IS_NOT_SYNC: u32 = 0x0001_0000;

mod fragment_header_flags {
    pub(super) const BASE_DATA_OFFSET: u32 = 0x1;
    pub(super) const SAMPLE_DESCRIPTION_INDEX: u32 = 0x2;
    pub(super) const DEFAULT_DURATION: u32 = 0x8;
    pub(super) const DEFAULT_SIZE: u32 = 0x10;
    pub(super) const DEFAULT_FLAGS: u32 = 0x20;
}

mod track_run_flags {
    pub(super) const DATA_OFFSET: u32 = 0x1;
    pub(super) const FIRST_SAMPLE_FLAGS: u32 = 0x4;
    pub(super) const DURATION: u32 = 0x100;
    pub(super) const SIZE: u32 = 0x200;
    pub(super) const FLAGS: u32 = 0x400;
    pub(super) const COMPOSITION_OFFSET: u32 = 0x800;
}

/// What a track's fragment samples are when their run or fragment header does not say.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct SampleDefaults {
    pub(super) duration: u32,
    pub(super) size: u32,
    pub(super) flags: u32,
}

/// A fragmented movie's one track and its defaults; None: not fragmented, or not one track.
pub(super) fn fragmented_track(
    bytes: &[u8],
    movie: BoxRange,
) -> Option<(BoxRange, SampleDefaults)> {
    let movie_boxes = boxes(bytes, movie.body, movie.end)?;
    let extends = find(&movie_boxes, MOVIE_EXTENDS)?;
    let tracks: Vec<BoxRange> = movie_boxes
        .iter()
        .copied()
        .filter(|x| x.kind == TRACK)
        .collect();
    if tracks.len() != 1 {
        return None;
    }
    let track_extends = child(bytes, extends, TRACK_EXTENDS)?;
    // after the version / flags, the track ID and the default sample description index
    let defaults = SampleDefaults {
        duration: be_u32(bytes, track_extends.body + 12)?,
        size: be_u32(bytes, track_extends.body + 16)?,
        flags: be_u32(bytes, track_extends.body + 20)?,
    };
    Some((tracks[0], defaults))
}

pub(super) struct MovieFragment {
    pub(super) samples: Vec<TrackSample>,
    /// The base media decode time, when the fragment states it.
    pub(super) decode_time: Option<u64>,
}

/// A movie fragment's samples, their offsets into `bytes`, which start at file offset `buffer_offset`.
pub(super) fn read_movie_fragment(
    bytes: &[u8],
    fragment: BoxRange,
    defaults: SampleDefaults,
    buffer_offset: u64,
) -> Option<MovieFragment> {
    let mut samples = Vec::new();
    let mut decode_time = None;
    for track_fragment in boxes(bytes, fragment.body, fragment.end)?
        .into_iter()
        .filter(|x| x.kind == TRACK_FRAGMENT)
    {
        if let Some(time) = child(bytes, track_fragment, TRACK_FRAGMENT_DECODE_TIME) {
            decode_time = versioned_u64(bytes, is_version_1(bytes, time), time.body + 4);
        }
        let track_boxes = boxes(bytes, track_fragment.body, track_fragment.end)?;
        let header = find(&track_boxes, TRACK_FRAGMENT_HEADER)?;
        let (base, defaults) =
            read_fragment_header(bytes, header, fragment, defaults, buffer_offset)?;
        for run in track_boxes.iter().filter(|x| x.kind == TRACK_RUN) {
            read_track_run(bytes, *run, base, defaults, &mut samples)?;
        }
    }
    Some(MovieFragment {
        samples,
        decode_time,
    })
}

/// The data's base offset in `bytes` (an explicit one is a file offset; else the fragment's start) and the
/// fragment's sample defaults.
fn read_fragment_header(
    bytes: &[u8],
    header: BoxRange,
    fragment: BoxRange,
    mut defaults: SampleDefaults,
    buffer_offset: u64,
) -> Option<(u64, SampleDefaults)> {
    use fragment_header_flags::*;
    let flags = be_u32(bytes, header.body)? & FLAGS_MASK;
    // after the version / flags and the track ID
    let mut at = header.body + 8;
    let mut base = fragment.start as u64;
    if flags & BASE_DATA_OFFSET != 0 {
        base = be_u64(bytes, at)?.checked_sub(buffer_offset)?;
        at += 8;
    }
    if flags & SAMPLE_DESCRIPTION_INDEX != 0 {
        at += 4;
    }
    if flags & DEFAULT_DURATION != 0 {
        defaults.duration = be_u32(bytes, at)?;
        at += 4;
    }
    if flags & DEFAULT_SIZE != 0 {
        defaults.size = be_u32(bytes, at)?;
        at += 4;
    }
    if flags & DEFAULT_FLAGS != 0 {
        defaults.flags = be_u32(bytes, at)?;
    }
    Some((base, defaults))
}

fn read_track_run(
    bytes: &[u8],
    run: BoxRange,
    base: u64,
    defaults: SampleDefaults,
    samples: &mut Vec<TrackSample>,
) -> Option<()> {
    use track_run_flags::*;
    let version_and_flags = be_u32(bytes, run.body)?;
    let (version, flags) = (version_and_flags >> 24, version_and_flags & FLAGS_MASK);
    let count = be_u32(bytes, run.body + 4)? as usize;
    let mut at = run.body + 8;
    let mut data = base;
    if flags & DATA_OFFSET != 0 {
        data = (base as i64 + i64::from(be_u32(bytes, at)? as i32)) as u64;
        at += 4;
    }
    let mut first_sample_flags = None;
    if flags & FIRST_SAMPLE_FLAGS != 0 {
        first_sample_flags = Some(be_u32(bytes, at)?);
        at += 4;
    }
    let mut offset = usize::try_from(data).ok()?;
    for k in 0..count {
        let mut sample = TrackSample {
            duration: defaults.duration,
            size: defaults.size,
            ..TrackSample::default()
        };
        let mut sample_flags = if k == 0 {
            first_sample_flags.unwrap_or(defaults.flags)
        } else {
            defaults.flags
        };
        if flags & DURATION != 0 {
            sample.duration = be_u32(bytes, at)?;
            at += 4;
        }
        if flags & SIZE != 0 {
            sample.size = be_u32(bytes, at)?;
            at += 4;
        }
        if flags & FLAGS != 0 {
            sample_flags = be_u32(bytes, at)?;
            at += 4;
        }
        if flags & COMPOSITION_OFFSET != 0 {
            let composition_offset = be_u32(bytes, at)?;
            sample.composition_offset = if version == 0 {
                composition_offset.min(i32::MAX as u32) as i32
            } else {
                composition_offset as i32
            };
            at += 4;
        }
        sample.keyframe = sample_flags & SAMPLE_IS_NOT_SYNC == 0;
        sample.offset = offset;
        offset = offset.checked_add(sample.size as usize)?;
        if offset > bytes.len() {
            return None;
        }
        samples.push(sample);
    }
    Some(())
}
