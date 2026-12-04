//! Media Foundation's MP4 source opens a fragmented file but reads none of its fragments: each fragment of a download
//! (BeatLeader's YouTube proxy serves fragmented files) is rewritten as a progressive file of its own.

mod box_types;
mod boxes;
mod fragment_index;
mod fragments;
mod progressive;
mod sample_entry;
mod sample_table;
#[cfg(test)]
mod tests;
mod writer;

pub(crate) use fragment_index::FragmentIndex;
#[cfg(test)]
pub(crate) use progressive::defragment;
// each platform's decoder reads its own part
#[allow(unused_imports)]
pub(crate) use sample_entry::SampleEntry;
#[allow(unused_imports)]
pub(crate) use sample_table::{progressive_track, ProgressiveTrack};

use super::CodedSample;

/// A sample as its sample table or track run holds it: times in the track's timescale.
#[derive(Clone, Copy, Default)]
struct TrackSample {
    offset: usize,
    size: u32,
    duration: u32,
    keyframe: bool,
    composition_offset: i32,
}

/// The samples' times in s, the first decode time 0, `media_start` taken off the presentation times.
fn timed(samples: &[TrackSample], timescale: f64, media_start: f64) -> Vec<CodedSample> {
    let mut dts = 0i64;
    samples
        .iter()
        .map(|s| {
            let sample = CodedSample {
                offset: s.offset,
                size: s.size as usize,
                dts: dts as f64 / timescale,
                pts: (dts + i64::from(s.composition_offset)) as f64 / timescale - media_start,
                duration: f64::from(s.duration) / timescale,
                keyframe: s.keyframe,
            };
            dts += i64::from(s.duration);
            sample
        })
        .collect()
}
