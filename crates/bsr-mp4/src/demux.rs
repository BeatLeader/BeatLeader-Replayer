//! The first video track of an MP4 file, plain or fragmented, sample by sample for a decoder (WebCodecs): the caller
//! reads the bytes asked for and hands them in, then reads each sample's bytes where it says.

use shiguredo_mp4::{
    boxes::{AvccBox, MoovBox, SampleEntry},
    codec_string,
    demux::{
        DemuxError, Fmp4FileDemuxer, Input, Mp4FileDemuxer, Mp4FileKind, Mp4FileKindDetector,
        Sample,
    },
    Decode, Encode, TrackKind,
};

use crate::{Error, Result};

/// A decoder's configuration: WebCodecs' `codec`, its `description` (the avcC / hvcC / av1C payload), the size.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoConfig {
    pub codec: String,
    pub description: Option<Vec<u8>>,
    pub width: u16,
    pub height: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VideoSample {
    /// Presentation time and duration, s.
    pub time: f64,
    pub duration: f64,
    pub keyframe: bool,
    /// Where its bytes are in the file.
    pub offset: u64,
    pub size: usize,
    /// The first sample's, and a later one's that changes it.
    pub config: Option<VideoConfig>,
}

#[derive(Debug, PartialEq)]
pub enum Step {
    /// These bytes of the file (size None: to its end), for `input`.
    Need(u64, Option<usize>),
    Sample(VideoSample),
    End,
}

enum Inner {
    Detecting(Mp4FileKindDetector),
    Plain(Mp4FileDemuxer),
    Fragmented(Fmp4FileDemuxer),
}

pub struct Demuxer {
    inner: Inner,
    /// The video track's id and timescale.
    track: Option<(u32, u32)>,
    /// The track's length in s; 0 when the file does not say.
    pub duration: f64,
    /// The edit list's media start (s), taken off the presentation times as players do.
    media_start: Option<f64>,
}

impl Default for Demuxer {
    fn default() -> Self {
        Self::new()
    }
}

/// The video track's edit list start and length (a fragmented file's from its `mehd`), s.
fn video_times(moov: &MoovBox) -> Option<(f64, f64)> {
    let trak = moov
        .trak_boxes
        .iter()
        .find(|t| t.mdia_box.hdlr_box.handler_type == *b"vide")?;
    let mdhd = &trak.mdia_box.mdhd_box;
    let timescale = f64::from(mdhd.timescale.get());
    let start = trak
        .edts_box
        .as_ref()
        .and_then(|e| e.elst_box.as_ref())
        .and_then(|elst| elst.entries.iter().find(|e| e.media_time >= 0))
        .map_or(0.0, |e| e.media_time as f64 / timescale);
    let fragments = moov
        .mvex_box
        .as_ref()
        .and_then(|m| m.mehd_box.as_ref())
        .map(|m| m.fragment_duration as f64 / f64::from(moov.mvhd_box.timescale.get()));
    Some((start, fragments.unwrap_or(mdhd.duration as f64 / timescale)))
}

fn demux_error(error: DemuxError) -> Error {
    match error {
        DemuxError::DecodeError(error) => Error::Box(error),
        _ => Error::Config("the video's file cannot be read"),
    }
}

fn payload(boxed: &impl Encode) -> Result<Vec<u8>> {
    Ok(boxed.encode_to_vec()?.split_off(8))
}

/// The record as the file has it: YouTube's High profile records end after the PPS, without the chroma format and bit
/// depths the box's encoder insists on (decoders take them from the SPS).
pub(crate) fn avc_record(avcc: &AvccBox) -> Vec<u8> {
    fn sets(record: &mut Vec<u8>, sets: &[Vec<u8>]) {
        for set in sets {
            record.extend_from_slice(&(set.len() as u16).to_be_bytes());
            record.extend_from_slice(set);
        }
    }
    let mut record = vec![
        1,
        avcc.avc_profile_indication,
        avcc.profile_compatibility,
        avcc.avc_level_indication,
        0b1111_1100 | avcc.length_size_minus_one.get(),
        0b1110_0000 | avcc.sps_list.len() as u8,
    ];
    sets(&mut record, &avcc.sps_list);
    record.push(avcc.pps_list.len() as u8);
    sets(&mut record, &avcc.pps_list);
    if let (Some(chroma), Some(luma), Some(chroma_depth)) = (
        avcc.chroma_format,
        avcc.bit_depth_luma_minus8,
        avcc.bit_depth_chroma_minus8,
    ) {
        record.push(0b1111_1100 | chroma.get());
        record.push(0b1111_1000 | luma.get());
        record.push(0b1111_1000 | chroma_depth.get());
        record.push(avcc.sps_ext_list.len() as u8);
        sets(&mut record, &avcc.sps_ext_list);
    }
    record
}

fn config_of(entry: &SampleEntry) -> Result<VideoConfig> {
    let (visual, description) = match entry {
        SampleEntry::Avc1(b) => (&b.visual, Some(avc_record(&b.avcc_box))),
        SampleEntry::Hev1(b) => (&b.visual, Some(payload(&b.hvcc_box)?)),
        SampleEntry::Hvc1(b) => (&b.visual, Some(payload(&b.hvcc_box)?)),
        SampleEntry::Av01(b) => (&b.visual, Some(payload(&b.av1c_box)?)),
        SampleEntry::Vp08(b) => (&b.visual, None),
        SampleEntry::Vp09(b) => (&b.visual, None),
        _ => {
            return Err(Error::Config(
                "the video's codec is not one the page decodes",
            ))
        }
    };
    Ok(VideoConfig {
        codec: codec_string::from_sample_entry(entry)?,
        description,
        width: visual.width,
        height: visual.height,
    })
}

impl Demuxer {
    pub fn new() -> Self {
        Self {
            inner: Inner::Detecting(Mp4FileKindDetector::new()),
            track: None,
            duration: 0.0,
            media_start: None,
        }
    }

    /// The file's bytes at `position`, at least the ones the last `Need` asked for.
    pub fn input(&mut self, position: u64, data: &[u8]) -> Result<()> {
        if self.media_start.is_none() && data.get(4..8) == Some(b"moov") {
            if let Some((start, duration)) = MoovBox::decode(data)
                .ok()
                .and_then(|(m, _)| video_times(&m))
            {
                self.media_start = Some(start);
                self.duration = duration;
            }
        }
        let input = Input { position, data };
        match &mut self.inner {
            Inner::Detecting(detector) => {
                detector.handle_input(input);
                match detector.file_kind().map_err(demux_error)? {
                    Some(Mp4FileKind::Mp4) => self.inner = Inner::Plain(Mp4FileDemuxer::new()),
                    Some(Mp4FileKind::FragmentedMp4) => {
                        self.inner = Inner::Fragmented(Fmp4FileDemuxer::new())
                    }
                    None => {}
                }
            }
            Inner::Plain(demuxer) => demuxer.handle_input(input),
            Inner::Fragmented(demuxer) => demuxer.handle_input(input),
        }
        Ok(())
    }

    fn required(&self) -> Option<Step> {
        let required = match &self.inner {
            Inner::Detecting(detector) => detector.required_input(),
            Inner::Plain(demuxer) => demuxer.required_input(),
            Inner::Fragmented(demuxer) => demuxer.required_input(),
        }?;
        Some(Step::Need(required.position, required.size))
    }

    /// The next video sample, or the bytes it needs first.
    pub fn step(&mut self) -> Result<Step> {
        loop {
            if self.track.is_none() {
                let tracks = match &mut self.inner {
                    Inner::Detecting(_) => {
                        return self.required().ok_or(Error::Config("not an MP4"))
                    }
                    Inner::Plain(demuxer) => demuxer.tracks(),
                    Inner::Fragmented(demuxer) => demuxer.tracks(),
                };
                let tracks = match tracks {
                    Ok(tracks) => tracks,
                    Err(DemuxError::InputRequired(required)) => {
                        return Ok(Step::Need(required.position, required.size))
                    }
                    Err(error) => return Err(demux_error(error)),
                };
                let video = tracks
                    .iter()
                    .find(|t| t.kind == TrackKind::Video)
                    .ok_or(Error::Config("the file has no video"))?;
                self.track = Some((video.track_id, video.timescale.get()));
                if self.duration <= 0.0 {
                    self.duration = video.duration as f64 / f64::from(video.timescale.get());
                }
            }
            let (id, timescale) = self.track.unwrap_or_default();
            let start = self.media_start.unwrap_or(0.0);
            let sample = match &mut self.inner {
                Inner::Detecting(_) => return Err(Error::Config("not an MP4")),
                Inner::Plain(demuxer) => demuxer.next_sample(),
                Inner::Fragmented(demuxer) => demuxer.next_sample(),
            };
            match sample {
                Ok(Some(sample)) if sample.track.track_id == id => {
                    return Ok(Step::Sample(video_sample(&sample, timescale, start)?))
                }
                Ok(Some(_)) => {}
                Ok(None) => return Ok(Step::End),
                Err(DemuxError::InputRequired(required)) => {
                    return Ok(Step::Need(required.position, required.size))
                }
                Err(error) => return Err(demux_error(error)),
            }
        }
    }
}

fn video_sample(sample: &Sample, timescale: u32, start: f64) -> Result<VideoSample> {
    let timescale = f64::from(timescale.max(1));
    let presented = sample.timestamp as i64 + sample.composition_time_offset.unwrap_or(0);
    Ok(VideoSample {
        time: presented as f64 / timescale - start,
        duration: f64::from(sample.duration) / timescale,
        keyframe: sample.keyframe,
        offset: sample.data_offset,
        size: sample.data_size,
        config: sample.sample_entry.map(config_of).transpose()?,
    })
}
