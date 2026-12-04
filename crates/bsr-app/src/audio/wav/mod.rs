//! WAV files: songs and sound clips read, the recorded mix written.

mod reader;
#[cfg(test)]
pub(super) mod tests;
mod writer;

pub(super) use reader::Wav;
pub(super) use writer::WavWriter;

const FORMAT_PCM: u16 = 1;
const FORMAT_IEEE_FLOAT: u16 = 3;
/// WAVE_FORMAT_EXTENSIBLE: the sub-format GUID's first two bytes are the format tag.
const FORMAT_EXTENSIBLE: u16 = 0xfffe;
