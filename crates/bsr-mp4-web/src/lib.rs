//! MP4 files of WebCodecs' output, loaded with the page's first video render; and an MP4's video track read back for
//! WebCodecs' decoder (a render's Cinema video).
#![cfg(target_arch = "wasm32")]

use std::time::Duration;

use bsr_mp4::demux::{Demuxer, Step, VideoConfig};
use bsr_mp4::{Audio, Colour, Video};
use js_sys::{Array, Float64Array, Uint8Array};
use wasm_bindgen::prelude::*;

fn error(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

#[wasm_bindgen]
pub struct Mp4Writer(bsr_mp4::Mp4Writer);

#[wasm_bindgen]
impl Mp4Writer {
    /// `video_codec` = the encoder's codec string, `video_config` its `decoderConfig.description` (empty for VP9 and
    /// AV1), `keyframe` = the first sample, `colour` = [primaries, transfer, matrix, full range] as ISO/IEC 23091-2
    /// codes from its `decoderConfig.colorSpace` (empty: BT.709 limited); `audio_codec`: "aac" (`audio_config` =
    /// AudioSpecificConfig), "opus" (OpusHead) or "" for none.
    #[wasm_bindgen(constructor)]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        video_codec: &str,
        video_config: &[u8],
        keyframe: &[u8],
        colour: &[u8],
        width: u16,
        height: u16,
        timescale: u32,
        audio_codec: &str,
        audio_config: &[u8],
        audio_bitrate: u32,
        video_samples: usize,
        audio_samples: usize,
        created_ms: f64,
    ) -> Result<Mp4Writer, JsError> {
        let video = Video {
            codec: video_codec,
            config: video_config,
            keyframe,
            width,
            height,
            timescale,
            colour: match *colour {
                [primaries, transfer, matrix, full_range] => Colour {
                    primaries,
                    transfer,
                    matrix,
                    full_range: full_range != 0,
                },
                _ => Colour::BT709,
            },
        };
        let audio = match audio_codec {
            "aac" => Some(Audio::Aac {
                config: audio_config,
                bitrate: audio_bitrate,
            }),
            "opus" => Some(Audio::Opus { head: audio_config }),
            "" => None,
            _ => return Err(JsError::new("audio codec: aac or opus")),
        };
        let samples = if audio.is_some() {
            vec![video_samples, audio_samples]
        } else {
            vec![video_samples]
        };
        let created = Duration::from_millis(created_ms.max(0.0) as u64);
        bsr_mp4::Mp4Writer::new(&video, audio.as_ref(), &samples, created)
            .map(Mp4Writer)
            .map_err(error)
    }

    pub fn head(&self) -> Vec<u8> {
        self.0.head().to_vec()
    }

    /// The offset to write the sample at; samples in decode order, `composition_offset` = presentation - decode time.
    pub fn video(
        &mut self,
        size: usize,
        duration: u32,
        keyframe: bool,
        composition_offset: i32,
    ) -> Result<f64, JsError> {
        self.0
            .video(size, duration, keyframe, composition_offset)
            .map(|offset| offset as f64)
            .map_err(error)
    }

    /// The offset to write the sample at; `duration` in 48 kHz ticks.
    pub fn audio(&mut self, size: usize, duration: u32) -> Result<f64, JsError> {
        self.0
            .audio(size, duration)
            .map(|offset| offset as f64)
            .map_err(error)
    }

    /// [[offset, bytes], ...] to write over what is there.
    pub fn finish(&mut self) -> Result<Array, JsError> {
        Ok(self
            .0
            .finish()
            .map_err(error)?
            .into_iter()
            .map(|(offset, bytes)| {
                Array::of2(
                    &JsValue::from_f64(offset as f64),
                    &Uint8Array::from(bytes.as_slice()),
                )
            })
            .collect())
    }
}

/// An MP4's first video track, sample by sample. `step()` is one of
/// - `[0, position, size]`: give `input` the file's bytes from `position` (`size` -1: to its end), then ask again;
/// - `[1, time, duration, keyframe, offset, size, config]`: a sample (s; its bytes at `offset`), `config` 1 when the
///   decoder's configuration (`codec`, `description`, `width`, `height`) is new from this sample on;
/// - `[2]`: the end.
#[wasm_bindgen]
pub struct Mp4Demuxer {
    demuxer: Demuxer,
    config: Option<VideoConfig>,
}

#[wasm_bindgen]
impl Mp4Demuxer {
    #[allow(clippy::new_without_default)]
    #[wasm_bindgen(constructor)]
    pub fn new() -> Mp4Demuxer {
        Mp4Demuxer {
            demuxer: Demuxer::new(),
            config: None,
        }
    }

    pub fn input(&mut self, position: f64, data: &[u8]) -> Result<(), JsError> {
        self.demuxer.input(position as u64, data).map_err(error)
    }

    pub fn step(&mut self) -> Result<Float64Array, JsError> {
        let step: Vec<f64> = match self.demuxer.step().map_err(error)? {
            Step::Need(position, size) => {
                vec![0.0, position as f64, size.map_or(-1.0, |s| s as f64)]
            }
            Step::Sample(sample) => {
                let changed = sample.config.is_some();
                if changed {
                    self.config = sample.config;
                }
                vec![
                    1.0,
                    sample.time,
                    sample.duration,
                    f64::from(u8::from(sample.keyframe)),
                    sample.offset as f64,
                    sample.size as f64,
                    f64::from(u8::from(changed)),
                ]
            }
            Step::End => vec![2.0],
        };
        Ok(Float64Array::from(step.as_slice()))
    }

    /// The track's length in s; 0 when the file does not say.
    pub fn duration(&self) -> f64 {
        self.demuxer.duration
    }

    pub fn codec(&self) -> String {
        self.config
            .as_ref()
            .map_or_else(String::new, |c| c.codec.clone())
    }

    pub fn description(&self) -> Option<Vec<u8>> {
        self.config.as_ref().and_then(|c| c.description.clone())
    }

    pub fn width(&self) -> u16 {
        self.config.as_ref().map_or(0, |c| c.width)
    }

    pub fn height(&self) -> u16 {
        self.config.as_ref().map_or(0, |c| c.height)
    }
}
