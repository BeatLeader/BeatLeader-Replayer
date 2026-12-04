use super::box_types::{
    CHUNK_OFFSETS, CHUNK_OFFSETS_64, COMPOSITION_OFFSETS, DECODING_TIMES, HANDLER, MEDIA,
    MEDIA_INFORMATION, MOVIE, MOVIE_EXTENDS, SAMPLES_PER_CHUNK, SAMPLE_SIZES, SAMPLE_TABLE,
    SYNC_SAMPLES, TRACK, VIDEO_HANDLER,
};
use super::boxes::{be_u32, be_u64, boxes, child, descendant, find, is_version_1, BoxRange};
use super::sample_entry::SampleEntry;
use super::{timed, TrackSample};
use crate::video::container::CodedSample;

const MAX_SAMPLES: usize = 10_000_000;

/// A progressive MP4's first video track.
pub(crate) struct ProgressiveTrack {
    pub(crate) entry: SampleEntry,
    pub(crate) samples: Vec<CodedSample>,
    pub(crate) duration: f64,
}

/// The first video track of a progressive MP4, from its sample table; None for a fragmented file or one this does not
/// read.
pub(crate) fn progressive_track(bytes: &[u8]) -> Option<ProgressiveTrack> {
    let movie = find(&boxes(bytes, 0, bytes.len())?, MOVIE)?;
    let movie_boxes = boxes(bytes, movie.body, movie.end)?;
    if find(&movie_boxes, MOVIE_EXTENDS).is_some() {
        return None;
    }
    let track = movie_boxes
        .iter()
        .copied()
        .filter(|x| x.kind == TRACK)
        .find(|track| is_video(bytes, *track))?;
    let entry = SampleEntry::read(bytes, track)?;
    let table = descendant(bytes, track, &[MEDIA, MEDIA_INFORMATION, SAMPLE_TABLE])?;
    let table = boxes(bytes, table.body, table.end)?;
    let sizes = sample_sizes(bytes, find(&table, SAMPLE_SIZES)?)?;
    let count = sizes.len();
    let durations = sample_durations(bytes, find(&table, DECODING_TIMES)?, count)?;
    let composition_offsets = match find(&table, COMPOSITION_OFFSETS) {
        Some(offsets) => composition_offsets(bytes, offsets, count)?,
        None => vec![0; count],
    };
    let keyframes = match find(&table, SYNC_SAMPLES) {
        Some(sync_samples) => keyframes(bytes, sync_samples, count)?,
        None => vec![true; count],
    };
    let chunks = chunk_offsets(bytes, &table)?;
    let samples_per_chunk = samples_per_chunk(bytes, find(&table, SAMPLES_PER_CHUNK)?)?;
    let mut samples: Vec<TrackSample> = Vec::with_capacity(count);
    for (index, &chunk_start) in chunks.iter().enumerate() {
        let chunk = index as u32 + 1;
        let in_chunk = samples_per_chunk
            .iter()
            .rev()
            .find(|run| run.first_chunk <= chunk)
            .map_or(1, |run| run.samples);
        let mut offset = usize::try_from(chunk_start).ok()?;
        for _ in 0..in_chunk {
            let i = samples.len();
            if i >= count {
                break;
            }
            if offset.checked_add(sizes[i] as usize)? > bytes.len() {
                return None;
            }
            samples.push(TrackSample {
                offset,
                size: sizes[i],
                duration: durations[i],
                keyframe: keyframes[i],
                composition_offset: composition_offsets[i],
            });
            offset += sizes[i] as usize;
        }
    }
    if samples.len() < count {
        return None;
    }
    let total: u64 = samples.iter().map(|s| u64::from(s.duration)).sum();
    Some(ProgressiveTrack {
        samples: timed(&samples, entry.timescale, entry.media_start),
        duration: total as f64 / entry.timescale,
        entry,
    })
}

fn is_video(bytes: &[u8], track: BoxRange) -> bool {
    let handler = child(bytes, track, MEDIA).and_then(|media| child(bytes, media, HANDLER));
    // after the version / flags and the pre-defined word
    handler.and_then(|h| bytes.get(h.body + 8..h.body + 12)) == Some(&VIDEO_HANDLER[..])
}

/// One size for all, else each sample's.
fn sample_sizes(bytes: &[u8], sizes: BoxRange) -> Option<Vec<u32>> {
    let fixed = be_u32(bytes, sizes.body + 4)?;
    let count = be_u32(bytes, sizes.body + 8)? as usize;
    if count == 0 || count > MAX_SAMPLES {
        return None;
    }
    if fixed != 0 {
        return Some(vec![fixed; count]);
    }
    (0..count)
        .map(|i| be_u32(bytes, sizes.body + 12 + 4 * i))
        .collect()
}

/// Runs of (count, duration); samples past the runs last as the last run's.
fn sample_durations(bytes: &[u8], times: BoxRange, count: usize) -> Option<Vec<u32>> {
    let mut durations = Vec::with_capacity(count);
    for k in 0..be_u32(bytes, times.body + 4)? as usize {
        let run = be_u32(bytes, times.body + 8 + 8 * k)?;
        let duration = be_u32(bytes, times.body + 12 + 8 * k)?;
        durations.extend(std::iter::repeat_n(
            duration,
            (run as usize).min(count - durations.len().min(count)),
        ));
    }
    durations.resize(count, durations.last().copied().unwrap_or(1));
    Some(durations)
}

/// Runs of (count, offset); version 1 offsets are signed.
fn composition_offsets(bytes: &[u8], offsets: BoxRange, count: usize) -> Option<Vec<i32>> {
    let signed = is_version_1(bytes, offsets);
    let mut out = vec![0i32; count];
    let mut i = 0;
    for k in 0..be_u32(bytes, offsets.body + 4)? as usize {
        let run = be_u32(bytes, offsets.body + 8 + 8 * k)?;
        let offset = be_u32(bytes, offsets.body + 12 + 8 * k)?;
        let offset = if signed {
            offset as i32
        } else {
            offset.min(i32::MAX as u32) as i32
        };
        let filled = (run as usize).min(count - i);
        out[i..i + filled].fill(offset);
        i += filled;
    }
    Some(out)
}

/// The listed samples (numbered from 1) are the keyframes.
fn keyframes(bytes: &[u8], sync_samples: BoxRange, count: usize) -> Option<Vec<bool>> {
    let mut keyframes = vec![false; count];
    for k in 0..be_u32(bytes, sync_samples.body + 4)? as usize {
        let number = be_u32(bytes, sync_samples.body + 8 + 4 * k)? as usize;
        if (1..=count).contains(&number) {
            keyframes[number - 1] = true;
        }
    }
    Some(keyframes)
}

fn chunk_offsets(bytes: &[u8], table: &[BoxRange]) -> Option<Vec<u64>> {
    if let Some(offsets) = find(table, CHUNK_OFFSETS) {
        return (0..be_u32(bytes, offsets.body + 4)? as usize)
            .map(|k| be_u32(bytes, offsets.body + 8 + 4 * k).map(u64::from))
            .collect();
    }
    let offsets = find(table, CHUNK_OFFSETS_64)?;
    (0..be_u32(bytes, offsets.body + 4)? as usize)
        .map(|k| be_u64(bytes, offsets.body + 8 + 8 * k))
        .collect()
}

struct ChunkRun {
    /// Numbered from 1.
    first_chunk: u32,
    samples: u32,
}

fn samples_per_chunk(bytes: &[u8], runs: BoxRange) -> Option<Vec<ChunkRun>> {
    (0..be_u32(bytes, runs.body + 4)? as usize)
        .map(|k| {
            Some(ChunkRun {
                first_chunk: be_u32(bytes, runs.body + 8 + 12 * k)?,
                samples: be_u32(bytes, runs.body + 12 + 12 * k)?,
            })
        })
        .collect()
}
