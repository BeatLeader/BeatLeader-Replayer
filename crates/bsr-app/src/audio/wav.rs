//! The song's format by its bytes, never its extension (song.js audioMimeType), and a WAV reader: PCM integers (8-bit
//! unsigned, 16 / 24 / 32-bit signed) or IEEE floats (32 / 64-bit), WAVE_FORMAT_EXTENSIBLE too; channels 0 and 1 play
//! (a mono file on both). Samples become f32 as a browser's decodeAudioData gives them: 8-bit (b - 128) / 128, n-bit
//! integers / 2^(n-1), floats as they are.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Ogg,
    Wav,
    Mpeg,
    Flac,
    Mp4,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Ogg => "Ogg Vorbis",
            Format::Wav => "WAV",
            Format::Mpeg => "MP3",
            Format::Flac => "FLAC",
            Format::Mp4 => "MP4 / AAC",
        }
    }
}

/// song.js audioMimeType: anything unknown is taken for Ogg.
pub fn sniff(b: &[u8]) -> Format {
    if b.len() >= 4 {
        if b[..4] == *b"OggS" {
            return Format::Ogg;
        }
        if b[..4] == *b"RIFF" {
            return Format::Wav;
        }
        if b[..3] == *b"ID3" {
            return Format::Mpeg;
        }
        if b[0] == 0xff && (b[1] & 0xe0) == 0xe0 {
            return Format::Mpeg;
        }
        if b[..4] == *b"fLaC" {
            return Format::Flac;
        }
    }
    if b.len() >= 8 && b[4..8] == *b"ftyp" {
        return Format::Mp4;
    }
    Format::Ogg
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sample {
    U8,
    I16,
    I24,
    I32,
    F32,
    F64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Wav {
    pub rate: u32,
    pub channels: u16,
    sample: Sample,
    /// The data chunk's byte range (whole frames only).
    data: std::ops::Range<usize>,
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

impl Wav {
    /// Other chunks are skipped (padded to even sizes). A data chunk running past the file's end (a file still being
    /// recorded) keeps the frames that are there.
    pub fn parse(b: &[u8]) -> Result<Wav, String> {
        if b.len() < 12 || b[..4] != *b"RIFF" || b[8..12] != *b"WAVE" {
            return Err("not a RIFF / WAVE file".into());
        }
        let mut at = 12;
        let mut fmt: Option<(u16, u16, u32, u16, u16)> = None;
        while at + 8 <= b.len() {
            let id = &b[at..at + 4];
            let size = u32_at(b, at + 4) as usize;
            let body = at + 8;
            if id == b"fmt " {
                if size < 16 || body + 16 > b.len() {
                    return Err("a short fmt chunk".into());
                }
                let mut tag = u16_at(b, body);
                let channels = u16_at(b, body + 2);
                let rate = u32_at(b, body + 4);
                let align = u16_at(b, body + 12);
                let bits = u16_at(b, body + 14);
                // WAVE_FORMAT_EXTENSIBLE: the sub-format GUID's first two bytes are the format tag
                if tag == 0xfffe {
                    if size < 40 || body + 26 > b.len() {
                        return Err("a short WAVE_FORMAT_EXTENSIBLE fmt chunk".into());
                    }
                    tag = u16_at(b, body + 24);
                }
                fmt = Some((tag, channels, rate, align, bits));
            } else if id == b"data" {
                let (tag, channels, rate, align, bits) =
                    fmt.ok_or("the data chunk comes before the fmt chunk")?;
                let sample = match (tag, bits) {
                    (1, 8) => Sample::U8,
                    (1, 16) => Sample::I16,
                    (1, 24) => Sample::I24,
                    (1, 32) => Sample::I32,
                    (3, 32) => Sample::F32,
                    (3, 64) => Sample::F64,
                    (1, n) => return Err(format!("{n}-bit PCM is not read")),
                    (3, n) => return Err(format!("{n}-bit floats are not read")),
                    (t, _) => {
                        return Err(format!("format tag {t:#x} (compressed WAV) is not read"))
                    }
                };
                if channels == 0 || rate == 0 {
                    return Err("no channels or no rate".into());
                }
                let frame = channels as usize * (bits as usize / 8);
                if align as usize != frame {
                    return Err(format!("block align {align} for {channels} x {bits}-bit"));
                }
                let end = body.saturating_add(size).min(b.len());
                let whole = (end - body) / frame * frame;
                return Ok(Wav {
                    rate,
                    channels,
                    sample,
                    data: body..body + whole,
                });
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

    pub fn frames(&self) -> usize {
        self.data.len() / (self.channels as usize * self.bytes())
    }

    fn bytes(&self) -> usize {
        match self.sample {
            Sample::U8 => 1,
            Sample::I16 => 2,
            Sample::I24 => 3,
            Sample::I32 | Sample::F32 => 4,
            Sample::F64 => 8,
        }
    }

    fn sample_at(&self, b: &[u8], at: usize) -> f32 {
        match self.sample {
            Sample::U8 => (f32::from(b[at]) - 128.0) / 128.0,
            Sample::I16 => f32::from(i16::from_le_bytes([b[at], b[at + 1]])) / 32768.0,
            Sample::I24 => {
                ((i32::from_le_bytes([0, b[at], b[at + 1], b[at + 2]]) >> 8) as f64 / 8_388_608.0)
                    as f32
            }
            Sample::I32 => {
                (f64::from(i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]))
                    / 2_147_483_648.0) as f32
            }
            Sample::F32 => f32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]),
            Sample::F64 => f64::from_le_bytes([
                b[at],
                b[at + 1],
                b[at + 2],
                b[at + 3],
                b[at + 4],
                b[at + 5],
                b[at + 6],
                b[at + 7],
            ]) as f32,
        }
    }

    /// Frame `i`'s channels 0 and 1 (a mono file: channel 0 twice).
    pub fn frame(&self, b: &[u8], i: usize) -> (f32, f32) {
        let n = self.bytes();
        let at = self.data.start + i * self.channels as usize * n;
        let l = self.sample_at(b, at);
        let r = if self.channels > 1 {
            self.sample_at(b, at + n)
        } else {
            l
        };
        (l, r)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A WAV file's bytes: `tag` (1 PCM, 3 float, 0xfffe extensible with `sub`), the frames' raw sample bytes, and an
    /// optional odd-sized chunk before the data (the padding rule).
    pub(crate) fn make(
        tag: u16,
        sub: u16,
        channels: u16,
        rate: u32,
        bits: u16,
        data: &[u8],
        junk: bool,
    ) -> Vec<u8> {
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&tag.to_le_bytes());
        fmt.extend_from_slice(&channels.to_le_bytes());
        fmt.extend_from_slice(&rate.to_le_bytes());
        let align = channels * bits / 8;
        fmt.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
        fmt.extend_from_slice(&align.to_le_bytes());
        fmt.extend_from_slice(&bits.to_le_bytes());
        if tag == 0xfffe {
            fmt.extend_from_slice(&22u16.to_le_bytes());
            fmt.extend_from_slice(&bits.to_le_bytes());
            fmt.extend_from_slice(&3u32.to_le_bytes());
            fmt.extend_from_slice(&sub.to_le_bytes());
            fmt.extend_from_slice(&[0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71]);
        }
        let mut body = b"WAVE".to_vec();
        body.extend_from_slice(b"fmt ");
        body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        body.extend_from_slice(&fmt);
        if junk {
            body.extend_from_slice(b"LIST");
            body.extend_from_slice(&3u32.to_le_bytes());
            body.extend_from_slice(&[1, 2, 3, 0]);
        }
        body.extend_from_slice(b"data");
        body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        body.extend_from_slice(data);
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    fn all(b: &[u8]) -> (Wav, Vec<(f32, f32)>) {
        let w = Wav::parse(b).unwrap();
        let frames = (0..w.frames()).map(|i| w.frame(b, i)).collect();
        (w, frames)
    }

    #[test]
    fn sniffs_as_the_page() {
        assert_eq!(sniff(b"OggS\0\x02"), Format::Ogg);
        assert_eq!(sniff(b"RIFF\0\0\0\0WAVE"), Format::Wav);
        assert_eq!(sniff(b"ID3\x04\0"), Format::Mpeg);
        assert_eq!(sniff(&[0xff, 0xfb, 0x90, 0x00]), Format::Mpeg);
        assert_eq!(sniff(b"fLaC\0\0\0\x22"), Format::Flac);
        assert_eq!(sniff(b"\0\0\0\x20ftypM4A "), Format::Mp4);
        // unknown bytes or a short file: Ogg, as the page
        assert_eq!(sniff(b"abcd1234"), Format::Ogg);
        assert_eq!(sniff(b"RI"), Format::Ogg);
    }

    #[test]
    fn reads_each_sample_type() {
        // 8-bit unsigned, mono
        let (w, f) = all(&make(1, 0, 1, 22050, 8, &[0, 128, 255, 64], false));
        assert_eq!((w.rate, w.channels), (22050, 1));
        assert_eq!(
            f,
            vec![
                (-1.0, -1.0),
                (0.0, 0.0),
                (127.0 / 128.0, 127.0 / 128.0),
                (-0.5, -0.5)
            ]
        );
        // 16-bit stereo
        let d: Vec<u8> = [i16::MIN, i16::MAX, 0, -16384]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let (_, f) = all(&make(1, 0, 2, 44100, 16, &d, false));
        assert_eq!(f, vec![(-1.0, 32767.0 / 32768.0), (0.0, -0.5)]);
        // 24-bit stereo, with an odd chunk before the data
        let d: Vec<u8> = [-8_388_608i32, 8_388_607, 4_194_304, -1]
            .iter()
            .flat_map(|v| v.to_le_bytes()[..3].to_vec())
            .collect();
        let (_, f) = all(&make(1, 0, 2, 48000, 24, &d, true));
        assert_eq!(
            f,
            vec![
                (-1.0, (8_388_607.0 / 8_388_608.0f64) as f32),
                (0.5, (-1.0 / 8_388_608.0f64) as f32)
            ]
        );
        // 32-bit integers
        let d: Vec<u8> = [i32::MIN, 1 << 30]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let (_, f) = all(&make(1, 0, 2, 96000, 32, &d, false));
        assert_eq!(f, vec![(-1.0, 0.5)]);
        // 32-bit floats, extensible, 4 channels (channels 0 and 1 play)
        let d: Vec<u8> = [0.25f32, -0.75, 9.0, 9.0, 1.5, 0.0, 9.0, 9.0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let (w, f) = all(&make(0xfffe, 3, 4, 32000, 32, &d, false));
        assert_eq!(w.channels, 4);
        assert_eq!(f, vec![(0.25, -0.75), (1.5, 0.0)]);
        // 64-bit floats
        let d: Vec<u8> = [0.125f64, -0.5]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let (_, f) = all(&make(3, 0, 1, 8000, 64, &d, false));
        assert_eq!(f, vec![(0.125, 0.125), (-0.5, -0.5)]);
        // PCM in an extensible header
        let d: Vec<u8> = [16384i16, -16384]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let (_, f) = all(&make(0xfffe, 1, 2, 44100, 16, &d, false));
        assert_eq!(f, vec![(0.5, -0.5)]);
    }

    #[test]
    fn refuses_and_trims() {
        assert!(Wav::parse(b"RIFF\0\0\0\0WAVEdata\0\0\0\0").is_err());
        assert!(Wav::parse(&make(2, 0, 2, 44100, 4, &[0; 8], false))
            .unwrap_err()
            .contains("compressed"));
        assert!(Wav::parse(&make(1, 0, 2, 44100, 12, &[0; 6], false)).is_err());
        // a data size past the file's end (a recording's header) and a partial last frame: the whole frames there
        let d: Vec<u8> = [1000i16, 2000, 3000]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let mut b = make(1, 0, 2, 44100, 16, &d, false);
        let n = b.len();
        b[n - 6 - 4..n - 6].copy_from_slice(&0xffff_fff0u32.to_le_bytes());
        let (w, f) = all(&b);
        assert_eq!(w.frames(), 1);
        assert_eq!(f, vec![(1000.0 / 32768.0, 2000.0 / 32768.0)]);
    }
}
