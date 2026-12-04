//! PCM integers (8-bit unsigned, 16 / 24 / 32-bit signed) or IEEE floats (32 / 64-bit), WAVE_FORMAT_EXTENSIBLE too;
//! channels 0 and 1 play (a mono file on both). Samples become f32 as a browser's decodeAudioData gives them: 8-bit
//! (b - 128) / 128, n-bit integers / 2^(n-1), floats as they are.

use super::{FORMAT_EXTENSIBLE, FORMAT_IEEE_FLOAT, FORMAT_PCM};
use crate::bytes::array;

const FMT_SIZE: usize = 16;
const EXTENSIBLE_FMT_SIZE: usize = 40;
const EXTENSIBLE_SUB_FORMAT_AT: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SampleType {
    U8,
    I16,
    I24,
    I32,
    F32,
    F64,
}

impl SampleType {
    fn size(self) -> usize {
        match self {
            SampleType::U8 => 1,
            SampleType::I16 => 2,
            SampleType::I24 => 3,
            SampleType::I32 | SampleType::F32 => 4,
            SampleType::F64 => 8,
        }
    }
}

#[derive(Clone, Copy)]
struct FmtChunk {
    format: u16,
    channels: u16,
    rate: u32,
    block_align: u16,
    bits: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::audio) struct Wav {
    pub(in crate::audio) rate: u32,
    pub(in crate::audio) channels: u16,
    sample_type: SampleType,
    /// The data chunk's byte range (whole frames only).
    data: std::ops::Range<usize>,
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(array(bytes, at))
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(array(bytes, at))
}

impl Wav {
    /// Other chunks are skipped (padded to even sizes). A data chunk running past the file's end (a file still being
    /// recorded) keeps the frames that are there.
    pub(in crate::audio) fn parse(bytes: &[u8]) -> Result<Wav, String> {
        if bytes.len() < 12 || bytes[..4] != *b"RIFF" || bytes[8..12] != *b"WAVE" {
            return Err("not a RIFF / WAVE file".into());
        }
        let mut at = 12;
        let mut fmt: Option<FmtChunk> = None;
        while at + 8 <= bytes.len() {
            let id = &bytes[at..at + 4];
            let size = u32_at(bytes, at + 4) as usize;
            let body = at + 8;
            if id == b"fmt " {
                fmt = Some(read_fmt(bytes, body, size)?);
            } else if id == b"data" {
                let fmt = fmt.ok_or("the data chunk comes before the fmt chunk")?;
                return Wav::with_data(bytes, fmt, body, size);
            }
            at = body.saturating_add(size).saturating_add(size & 1);
        }
        Err(if fmt.is_some() {
            "no data chunk"
        } else {
            "no fmt chunk"
        }
        .into())
    }

    fn with_data(bytes: &[u8], fmt: FmtChunk, body: usize, size: usize) -> Result<Wav, String> {
        let FmtChunk {
            format,
            channels,
            rate,
            block_align,
            bits,
        } = fmt;
        let sample_type = match (format, bits) {
            (FORMAT_PCM, 8) => SampleType::U8,
            (FORMAT_PCM, 16) => SampleType::I16,
            (FORMAT_PCM, 24) => SampleType::I24,
            (FORMAT_PCM, 32) => SampleType::I32,
            (FORMAT_IEEE_FLOAT, 32) => SampleType::F32,
            (FORMAT_IEEE_FLOAT, 64) => SampleType::F64,
            (FORMAT_PCM, n) => return Err(format!("{n}-bit PCM is not read")),
            (FORMAT_IEEE_FLOAT, n) => return Err(format!("{n}-bit floats are not read")),
            (t, _) => return Err(format!("format tag {t:#x} (compressed WAV) is not read")),
        };
        if channels == 0 || rate == 0 {
            return Err("no channels or no rate".into());
        }
        let frame = channels as usize * (bits as usize / 8);
        if block_align as usize != frame {
            return Err(format!(
                "block align {block_align} for {channels} x {bits}-bit"
            ));
        }
        let end = body.saturating_add(size).min(bytes.len());
        let whole = (end - body) / frame * frame;
        Ok(Wav {
            rate,
            channels,
            sample_type,
            data: body..body + whole,
        })
    }

    pub(in crate::audio) fn frames(&self) -> usize {
        self.data.len() / (self.channels as usize * self.sample_type.size())
    }

    fn sample_at(&self, bytes: &[u8], at: usize) -> f32 {
        match self.sample_type {
            SampleType::U8 => (f32::from(bytes[at]) - 128.0) / 128.0,
            SampleType::I16 => f32::from(i16::from_le_bytes(array(bytes, at))) / 32768.0,
            SampleType::I24 => {
                ((i32::from_le_bytes([0, bytes[at], bytes[at + 1], bytes[at + 2]]) >> 8) as f64
                    / 8_388_608.0) as f32
            }
            SampleType::I32 => {
                (f64::from(i32::from_le_bytes(array(bytes, at))) / 2_147_483_648.0) as f32
            }
            SampleType::F32 => f32::from_le_bytes(array(bytes, at)),
            SampleType::F64 => f64::from_le_bytes(array(bytes, at)) as f32,
        }
    }

    /// Frame `i`'s channels 0 and 1 (a mono file: channel 0 twice).
    pub(in crate::audio) fn frame(&self, bytes: &[u8], i: usize) -> [f32; 2] {
        let size = self.sample_type.size();
        let at = self.data.start + i * self.channels as usize * size;
        let left = self.sample_at(bytes, at);
        let right = if self.channels > 1 {
            self.sample_at(bytes, at + size)
        } else {
            left
        };
        [left, right]
    }
}

fn read_fmt(bytes: &[u8], body: usize, size: usize) -> Result<FmtChunk, String> {
    if size < FMT_SIZE || body + FMT_SIZE > bytes.len() {
        return Err("a short fmt chunk".into());
    }
    let mut format = u16_at(bytes, body);
    if format == FORMAT_EXTENSIBLE {
        if size < EXTENSIBLE_FMT_SIZE || body + EXTENSIBLE_SUB_FORMAT_AT + 2 > bytes.len() {
            return Err("a short WAVE_FORMAT_EXTENSIBLE fmt chunk".into());
        }
        format = u16_at(bytes, body + EXTENSIBLE_SUB_FORMAT_AT);
    }
    Ok(FmtChunk {
        format,
        channels: u16_at(bytes, body + 2),
        rate: u32_at(bytes, body + 4),
        block_align: u16_at(bytes, body + 12),
        bits: u16_at(bytes, body + 14),
    })
}
