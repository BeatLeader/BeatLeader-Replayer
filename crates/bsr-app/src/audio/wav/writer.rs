use std::io;
use std::path::PathBuf;

/// hound keeps the RIFF size (the data's bytes + 60) in a u32: the recording stops at the last whole frame under it.
const MAX_DATA_BYTES: u64 = (u32::MAX as u64 - 60) / 8 * 8;

/// 32-bit float stereo WAV (WAVE_FORMAT_EXTENSIBLE), written as it records.
pub(in crate::audio) struct WavWriter {
    writer: hound::WavWriter<io::BufWriter<std::fs::File>>,
    path: PathBuf,
}

fn io_error(e: hound::Error) -> io::Error {
    match e {
        hound::Error::IoError(e) => e,
        e => io::Error::other(e),
    }
}

impl WavWriter {
    pub(in crate::audio) fn create(path: PathBuf, rate: u32) -> io::Result<WavWriter> {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let writer = hound::WavWriter::create(&path, spec).map_err(io_error)?;
        Ok(WavWriter { writer, path })
    }

    pub(in crate::audio) fn write(&mut self, stereo: &[f32]) {
        let room = (MAX_DATA_BYTES - u64::from(self.writer.len()) * 4) / 4;
        for &sample in stereo.iter().take(room as usize) {
            let _ = self.writer.write_sample(sample);
        }
    }

    /// The sizes into the header.
    pub(in crate::audio) fn finish(self) -> io::Result<PathBuf> {
        self.writer.finalize().map_err(io_error)?;
        Ok(self.path)
    }
}
