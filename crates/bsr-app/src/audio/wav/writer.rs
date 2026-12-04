use std::io::{Seek, Write};
use std::path::PathBuf;

use super::FORMAT_IEEE_FLOAT;

const CHANNELS: u16 = 2;
const BITS: u16 = 32;
const FRAME_BYTES: u16 = CHANNELS * BITS / 8;
/// RIFF, the 18-byte fmt chunk, the fact chunk and the data chunk's header.
const HEADER_SIZE: usize = 58;

/// 32-bit float stereo WAV, written as it records (the sizes patched at the end).
pub(in crate::audio) struct WavWriter {
    file: std::io::BufWriter<std::fs::File>,
    path: PathBuf,
    frames: u64,
    rate: u32,
}

impl WavWriter {
    pub(in crate::audio) fn create(path: PathBuf, rate: u32) -> std::io::Result<WavWriter> {
        let mut file = std::io::BufWriter::new(std::fs::File::create(&path)?);
        file.write_all(&header(rate, 0))?;
        Ok(WavWriter {
            file,
            path,
            frames: 0,
            rate,
        })
    }

    pub(in crate::audio) fn write(&mut self, stereo: &[f32]) {
        for sample in stereo {
            let _ = self.file.write_all(&sample.to_le_bytes());
        }
        self.frames += (stereo.len() / 2) as u64;
    }

    pub(in crate::audio) fn finish(self) -> std::io::Result<PathBuf> {
        let mut writer = self.file;
        writer.flush()?;
        let mut file = writer.into_inner().map_err(|e| e.into_error())?;
        file.seek(std::io::SeekFrom::Start(0))?;
        file.write_all(&header(self.rate, self.frames))?;
        Ok(self.path)
    }
}

fn header(rate: u32, frames: u64) -> Vec<u8> {
    let data_size = (frames * u64::from(FRAME_BYTES)).min(u32::MAX as u64 - 64) as u32;
    let mut header = Vec::with_capacity(HEADER_SIZE);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&(HEADER_SIZE as u32 - 8 + data_size).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&18u32.to_le_bytes());
    header.extend_from_slice(&FORMAT_IEEE_FLOAT.to_le_bytes());
    header.extend_from_slice(&CHANNELS.to_le_bytes());
    header.extend_from_slice(&rate.to_le_bytes());
    header.extend_from_slice(&(rate * u32::from(FRAME_BYTES)).to_le_bytes());
    header.extend_from_slice(&FRAME_BYTES.to_le_bytes());
    header.extend_from_slice(&BITS.to_le_bytes());
    // cbSize: no extension
    header.extend_from_slice(&0u16.to_le_bytes());
    header.extend_from_slice(b"fact");
    header.extend_from_slice(&4u32.to_le_bytes());
    header.extend_from_slice(&(frames as u32).to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data_size.to_le_bytes());
    header
}
