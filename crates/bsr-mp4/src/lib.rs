//! MP4 files of H.264, HEVC, VP9 or AV1 video and AAC or Opus audio, written in place: the caller writes each
//! sample's bytes at the offset this returns, then the patches of `finish`. And an MP4's video
//! track read back sample by sample ([`demux`]).

pub mod demux;
mod presentation_delay;
mod sample_entry;
#[cfg(test)]
mod tests;

use std::{fmt, num::NonZeroU32, time::Duration};

use shiguredo_mp4::{
    boxes::SampleEntry,
    mux::{estimate_maximum_moov_box_size, Mp4FileMuxer, Mp4FileMuxerOptions, MuxError, Sample},
    Encode, TrackKind,
};

#[derive(Debug)]
pub enum Error {
    Config(&'static str),
    Box(shiguredo_mp4::Error),
    Mux(MuxError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Config(reason) => f.write_str(reason),
            Self::Box(error) => write!(f, "{error}"),
            Self::Mux(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<shiguredo_mp4::Error> for Error {
    fn from(error: shiguredo_mp4::Error) -> Self {
        Self::Box(error)
    }
}

impl From<MuxError> for Error {
    fn from(error: MuxError) -> Self {
        Self::Mux(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub struct Video<'a> {
    /// WebCodecs' codec string: avc1 / avc3, hvc1 / hev1, vp09 or av01.
    pub codec: &'a str,
    /// The encoder's `decoderConfig.description`: an AVC (format "avc") or HEVC (format "hevc") decoder
    /// configuration record; none for VP9 and AV1.
    pub config: &'a [u8],
    /// The first sample: an H.264 one's parameter sets replace the record's (Firefox's records double each one's NAL
    /// header); VP9's frame header and AV1's sequence header are read from it.
    pub keyframe: &'a [u8],
    pub width: u16,
    pub height: u16,
    pub timescale: u32,
    /// What the encoder made, as the file says it (`colr`, `vpcC`): the stream's own flags may differ by encoder.
    pub colour: Colour,
}

/// ISO/IEC 23091-2 code points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colour {
    pub primaries: u8,
    pub transfer: u8,
    pub matrix: u8,
    pub full_range: bool,
}

impl Colour {
    pub const BT709: Colour = Colour {
        primaries: 1,
        transfer: 1,
        matrix: 1,
        full_range: false,
    };
}

pub enum Audio<'a> {
    /// An AAC-LC AudioSpecificConfig.
    Aac { config: &'a [u8], bitrate: u32 },
    /// An Opus identification header ("OpusHead"), whose pre-skip the file keeps.
    Opus { head: &'a [u8] },
}

const AUDIO_TIMESCALE: NonZeroU32 = NonZeroU32::new(48_000).expect("non-zero");

pub struct Mp4Writer {
    muxer: Mp4FileMuxer,
    /// Where the next sample goes.
    position: u64,
    /// The B-frames' delay: the most a sample is shown before it is decoded.
    delay: i64,
    /// Each track's sample entry until its first sample takes it.
    video_entry: Option<SampleEntry>,
    audio_entry: Option<SampleEntry>,
    video_timescale: NonZeroU32,
}

impl Mp4Writer {
    /// `samples` = the expected sample count of each track: with room for their tables
    /// the index goes before the media ("fast start"), otherwise after it.
    pub fn new(
        video: &Video,
        audio: Option<&Audio>,
        samples: &[usize],
        created: Duration,
    ) -> Result<Self> {
        let video_timescale =
            NonZeroU32::new(video.timescale).ok_or(Error::Config("the video timescale is 0"))?;
        let video_entry = sample_entry::video(video)?;
        let audio_entry = audio.map(sample_entry::audio).transpose()?;
        let muxer = Mp4FileMuxer::with_options(Mp4FileMuxerOptions {
            reserved_moov_box_size: estimate_maximum_moov_box_size(samples),
            creation_timestamp: created,
            ..Default::default()
        })?;
        Ok(Self {
            position: muxer.initial_boxes_bytes().len() as u64,
            delay: 0,
            muxer,
            video_entry: Some(video_entry),
            audio_entry,
            video_timescale,
        })
    }

    /// The bytes at offset 0, written before any sample.
    pub fn head(&self) -> &[u8] {
        self.muxer.initial_boxes_bytes()
    }

    /// Adds a video sample of `size` bytes (H.264 and HEVC: length-prefixed NAL units) in decode order; returns where
    /// to write it. `composition_offset` = presentation - decode time, non-zero with B-frames.
    pub fn video(
        &mut self,
        size: usize,
        duration: u32,
        keyframe: bool,
        composition_offset: i32,
    ) -> Result<u64> {
        self.delay = self.delay.max(-i64::from(composition_offset));
        let sample = Sample {
            track_kind: TrackKind::Video,
            sample_entry: self.video_entry.take(),
            keyframe,
            timescale: self.video_timescale,
            duration,
            composition_time_offset: (composition_offset != 0).then_some(composition_offset.into()),
            data_offset: self.position,
            data_size: size,
        };
        self.append(sample)
    }

    /// Adds an audio sample of `size` bytes in 48 kHz ticks; returns where to write it.
    pub fn audio(&mut self, size: usize, duration: u32) -> Result<u64> {
        let sample = Sample {
            track_kind: TrackKind::Audio,
            sample_entry: self.audio_entry.take(),
            keyframe: true,
            timescale: AUDIO_TIMESCALE,
            duration,
            composition_time_offset: None,
            data_offset: self.position,
            data_size: size,
        };
        self.append(sample)
    }

    fn append(&mut self, sample: Sample) -> Result<u64> {
        self.muxer.append_sample(&sample)?;
        self.position += sample.data_size as u64;
        Ok(sample.data_offset)
    }

    /// The (offset, bytes) writes that complete the file.
    pub fn finish(&mut self) -> Result<Vec<(u64, Vec<u8>)>> {
        let boxes = self.muxer.finalize()?;
        let mut writes: Vec<_> = boxes
            .offset_and_bytes_pairs()
            .map(|(offset, bytes)| (offset, bytes.to_vec()))
            .collect();
        if self.delay > 0 {
            let mut moov = boxes.moov_box().clone();
            presentation_delay::delay_video(&mut moov, self.delay)?;
            let mdat_header = writes.pop().expect("the mdat header");
            writes =
                presentation_delay::place_moov(&writes[0].1, moov.encode_to_vec()?, self.position)?;
            writes.push(mdat_header);
        }
        Ok(writes)
    }
}
