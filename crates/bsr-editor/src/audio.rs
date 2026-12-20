/// The song's sample rate and length in samples, as Unity's AudioClip reports them (v4 audio data needs both).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SongLength {
    pub frequency: i32,
    pub samples: i32,
}

pub fn song_length(bytes: &[u8]) -> Option<SongLength> {
    if bytes.starts_with(b"OggS") {
        ogg(bytes)
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
        wav(bytes)
    } else {
        None
    }
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

/// Vorbis: the identification header's rate; the last page's granule position = the last PCM sample.
fn ogg(bytes: &[u8]) -> Option<SongLength> {
    let segments = *bytes.get(26)? as usize;
    let body = 27 + segments;
    if bytes.get(body..body + 7)? != b"\x01vorbis" {
        return None;
    }
    let frequency = u32_at(bytes, body + 12)?;
    let mut last = None;
    let mut at = 0;
    while at + 27 <= bytes.len() {
        if &bytes[at..at + 4] != b"OggS" {
            at += 1;
            continue;
        }
        let granule = i64::from_le_bytes(bytes[at + 6..at + 14].try_into().ok()?);
        let count = bytes[at + 26] as usize;
        let size: usize = bytes
            .get(at + 27..at + 27 + count)?
            .iter()
            .map(|&segment| segment as usize)
            .sum();
        if granule >= 0 {
            last = Some(granule);
        }
        at += 27 + count + size;
    }
    Some(SongLength {
        frequency: i32::try_from(frequency).ok()?,
        samples: i32::try_from(last?).ok()?,
    })
}

fn wav(bytes: &[u8]) -> Option<SongLength> {
    let mut at = 12;
    let mut frequency = None;
    let mut block = None;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32_at(bytes, at + 4)? as usize;
        if id == b"fmt " {
            frequency = Some(u32_at(bytes, at + 12)?);
            block = Some(u16_at(bytes, at + 20)? as usize);
        } else if id == b"data" {
            let samples = size / block.filter(|&n| n > 0)?;
            return Some(SongLength {
                frequency: i32::try_from(frequency?).ok()?,
                samples: i32::try_from(samples).ok()?,
            });
        }
        // a chunk size near u32::MAX wraps a 32-bit usize (wasm) back to the same chunk
        at = at.checked_add(size)?.checked_add(8 + (size & 1))?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header() {
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF\0\0\0\0WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&48000u32.to_le_bytes());
        b.extend_from_slice(&(48000u32 * 4).to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&400u32.to_le_bytes());
        b.extend_from_slice(&[0; 400]);
        assert_eq!(
            song_length(&b),
            Some(SongLength {
                frequency: 48000,
                samples: 100
            })
        );
    }

    #[test]
    fn wav_chunk_past_the_end() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF\0\0\0\0WAVELIST");
        bytes.extend_from_slice(&(u32::MAX - 7).to_le_bytes());
        bytes.extend_from_slice(&[0; 64]);
        assert_eq!(song_length(&bytes), None);
    }
}
