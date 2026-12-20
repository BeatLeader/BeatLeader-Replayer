//! A new map's song as Ogg Vorbis, the only format the game and BeatSaver take: vorbis-enc (aoTuV b6.03 in pure
//! Rust, the files aoTuV's own build writes) at a quality VBR chosen by the song's length.

use std::num::{NonZeroU32, NonZeroU8};

use vorbis_enc::{BitrateManagementStrategy, Encoder, EncoderBuilder};

/// aoTuV's nominal stereo bitrate (kbit/s) at quality 3..=6 (vorbisenc's setup tables).
const NOMINAL_KBPS: [(f32, f64); 4] = [(0.6, 192.0), (0.5, 160.0), (0.4, 128.0), (0.3, 112.0)];
/// The song's share of BeatSaver's 15 MB zip limit, the rest for the difficulties and the cover.
const SONG_BUDGET_BYTES: f64 = 12e6;

/// Quality 6 (about 192 kbit/s, above YouTube's audio), lower for a song that would not fit the budget; 3 at least.
pub fn quality_for(seconds: f64) -> f32 {
    NOMINAL_KBPS
        .iter()
        .find(|(_, kbps)| kbps * 1000.0 / 8.0 * seconds <= SONG_BUDGET_BYTES)
        .unwrap_or(&NOMINAL_KBPS[NOMINAL_KBPS.len() - 1])
        .0
}

pub struct OggEncoder {
    encoder: Encoder<Vec<u8>>,
    channels: usize,
}

impl OggEncoder {
    pub fn new(sample_rate: u32, channels: u8, quality: f32) -> Result<OggEncoder, String> {
        let rate = NonZeroU32::new(sample_rate).ok_or("no sample rate")?;
        let count = NonZeroU8::new(channels).ok_or("no channels")?;
        let encoder = EncoderBuilder::new(rate, count, Vec::new())
            .bitrate_management_strategy(BitrateManagementStrategy::QualityVbr {
                target_quality: quality,
            })
            // the default is the same every run on wasm32-unknown-unknown; one stream per file needs no other
            .stream_serial(1)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(OggEncoder {
            encoder,
            channels: channels as usize,
        })
    }

    /// `planar`: each channel's frames one after the other, all one length.
    pub fn encode(&mut self, planar: &[f32]) -> Result<(), String> {
        if !planar.len().is_multiple_of(self.channels) {
            return Err("the channels' lengths differ".into());
        }
        if planar.is_empty() {
            return Ok(());
        }
        self.encoder
            .encode_audio_block(planar.chunks_exact(planar.len() / self.channels))
            .map_err(|e| e.to_string())
    }

    pub fn finish(self) -> Result<Vec<u8>, String> {
        self.encoder.finish().map_err(|e| e.to_string())
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(js_name = qualityFor)]
    pub fn quality_for(seconds: f64) -> f32 {
        super::quality_for(seconds)
    }

    #[wasm_bindgen]
    pub struct OggEncoder(Option<super::OggEncoder>);

    #[wasm_bindgen]
    impl OggEncoder {
        #[wasm_bindgen(constructor)]
        pub fn new(sample_rate: u32, channels: u8, quality: f32) -> Result<OggEncoder, JsError> {
            super::OggEncoder::new(sample_rate, channels, quality)
                .map(|e| OggEncoder(Some(e)))
                .map_err(|e| JsError::new(&e))
        }

        pub fn encode(&mut self, planar: &[f32]) -> Result<(), JsError> {
            let encoder = self.0.as_mut().ok_or_else(|| JsError::new("finished"))?;
            encoder.encode(planar).map_err(|e| JsError::new(&e))
        }

        pub fn finish(&mut self) -> Result<Vec<u8>, JsError> {
            let encoder = self.0.take().ok_or_else(|| JsError::new("finished"))?;
            encoder.finish().map_err(|e| JsError::new(&e))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn decode(ogg: &[u8]) -> (u32, Vec<Vec<f32>>) {
        let mut reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(ogg)).unwrap();
        let rate = reader.ident_hdr.audio_sample_rate;
        let mut channels = vec![Vec::new(); reader.ident_hdr.audio_channels as usize];
        while let Some(packet) = reader.read_dec_packet_generic::<Vec<Vec<f32>>>().unwrap() {
            for (all, part) in channels.iter_mut().zip(packet) {
                all.extend(part);
            }
        }
        (rate, channels)
    }

    // the strongest of a few test frequencies by correlation, and the RMS
    fn tone(samples: &[f32], rate: f32) -> (f32, f32) {
        let strength = |hz: f32| {
            let (mut c, mut s) = (0.0f64, 0.0f64);
            for (i, &x) in samples.iter().enumerate() {
                let a = std::f64::consts::TAU * (hz * i as f32 / rate) as f64;
                c += x as f64 * a.cos();
                s += x as f64 * a.sin();
            }
            c.hypot(s)
        };
        let best = [220.0, 440.0, 660.0, 880.0]
            .into_iter()
            .max_by(|a, b| strength(*a).total_cmp(&strength(*b)))
            .unwrap();
        let rms = (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt();
        (best, rms)
    }

    #[test]
    fn a_stereo_song_comes_back_from_lewton() {
        let rate = 44100;
        let frames = rate * 3;
        let wave = |hz: f32| -> Vec<f32> {
            (0..frames)
                .map(|i| 0.5 * (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin())
                .collect()
        };
        let (left, right) = (wave(440.0), wave(660.0));
        let mut encoder = OggEncoder::new(rate as u32, 2, quality_for(3.0)).unwrap();
        // blocks of any length, planar
        for start in (0..frames).step_by(10_000) {
            let end = (start + 10_000).min(frames);
            let mut planar = left[start..end].to_vec();
            planar.extend_from_slice(&right[start..end]);
            encoder.encode(&planar).unwrap();
        }
        let ogg = encoder.finish().unwrap();
        assert_eq!(&ogg[..4], b"OggS");
        assert_eq!(&ogg[28..35], b"\x01vorbis");
        let (got_rate, channels) = decode(&ogg);
        assert_eq!(got_rate, rate as u32);
        assert_eq!(channels.len(), 2);
        assert_eq!(channels[0].len(), frames);
        let middle = frames / 3..2 * frames / 3;
        for (channel, hz) in channels.iter().zip([440.0, 660.0]) {
            let (best, rms) = tone(&channel[middle.clone()], rate as f32);
            assert_eq!(best, hz);
            assert!((rms - 0.5 / 2f32.sqrt()).abs() < 0.01, "rms {rms}");
        }
    }

    // (lewton pads a stream that ends on its first audio page to a block end: 3 s are past it)
    #[test]
    fn mono_too() {
        let mut encoder = OggEncoder::new(48000, 1, 0.6).unwrap();
        encoder.encode(&vec![0.25; 3 * 48000]).unwrap();
        encoder.encode(&[]).unwrap();
        let (rate, channels) = decode(&encoder.finish().unwrap());
        assert_eq!(
            (rate, channels.len(), channels[0].len()),
            (48000, 1, 3 * 48000)
        );
    }

    #[test]
    fn uneven_channels_are_an_error() {
        let mut encoder = OggEncoder::new(44100, 2, 0.6).unwrap();
        assert!(encoder.encode(&[0.0; 3]).is_err());
    }

    #[test]
    fn quality_fits_long_songs_in_the_budget() {
        assert_eq!(quality_for(240.0), 0.6);
        assert_eq!(quality_for(500.0), 0.6);
        assert_eq!(quality_for(560.0), 0.5);
        assert_eq!(quality_for(700.0), 0.4);
        assert_eq!(quality_for(800.0), 0.3);
        assert_eq!(quality_for(3600.0), 0.3);
    }
}
