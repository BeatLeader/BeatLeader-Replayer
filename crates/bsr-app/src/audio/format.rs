//! The song's format by its bytes, never its extension (song.ts audioMimeType).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Format {
    Ogg,
    Wav,
    Mpeg,
    Flac,
    Mp4,
}

impl std::fmt::Display for Format {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Format::Ogg => "Ogg Vorbis",
            Format::Wav => "WAV",
            Format::Mpeg => "MP3",
            Format::Flac => "FLAC",
            Format::Mp4 => "MP4 / AAC",
        })
    }
}

/// song.ts audioMimeType: anything unknown is taken for Ogg.
pub(super) fn sniff(bytes: &[u8]) -> Format {
    if bytes.len() >= 4 {
        if bytes[..4] == *b"OggS" {
            return Format::Ogg;
        }
        if bytes[..4] == *b"RIFF" {
            return Format::Wav;
        }
        if bytes[..3] == *b"ID3" {
            return Format::Mpeg;
        }
        // an MPEG audio frame's sync bits
        if bytes[0] == 0xff && (bytes[1] & 0xe0) == 0xe0 {
            return Format::Mpeg;
        }
        if bytes[..4] == *b"fLaC" {
            return Format::Flac;
        }
    }
    if bytes.len() >= 8 && bytes[4..8] == *b"ftyp" {
        return Format::Mp4;
    }
    Format::Ogg
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
