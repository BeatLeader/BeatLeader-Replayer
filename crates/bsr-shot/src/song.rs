use crate::pcref::Pair;
use bsr_game::audio::spectrogram::Spectrogram;

/// The Spectrogram resamples a rate other than the mixer's 44.1 kHz.
pub struct Song {
    pub spectrogram: Spectrogram,
    pub length: f32,
    #[cfg(feature = "vivify")]
    pub stereo: Option<(Vec<f32>, Vec<f32>, f32)>,
}

impl Song {
    pub fn load(pair: &Pair, no_spectrum: bool) -> Song {
        let mut spectrogram = Spectrogram::new();
        let mut length = f32::INFINITY;
        #[cfg(feature = "vivify")]
        let mut stereo = None;
        match pair
            .files
            .song_entry(&pair.map.info)
            .map(|e| decode_ogg(&e.data))
        {
            Some(Ok((pcm, right, rate))) => {
                length = pcm.len() as f32 / rate;
                println!("song {rate} Hz, {length:.1} s");
                #[cfg(feature = "vivify")]
                {
                    stereo = Some((pcm.clone(), right, rate));
                }
                #[cfg(not(feature = "vivify"))]
                drop(right);
                if !no_spectrum {
                    spectrogram.set_pcm(pcm, rate, true);
                }
            }
            Some(Err(e)) => println!("song decode failed: {e}"),
            None => println!("no song entry"),
        }
        Song {
            spectrogram,
            length,
            #[cfg(feature = "vivify")]
            stereo,
        }
    }
}

fn decode_ogg(bytes: &[u8]) -> Result<(Vec<f32>, Vec<f32>, f32), String> {
    let mut r = lewton::inside_ogg::OggStreamReader::new(std::io::Cursor::new(bytes))
        .map_err(|e| e.to_string())?;
    let channels = r.ident_hdr.audio_channels.max(1) as usize;
    let rate = r.ident_hdr.audio_sample_rate as f32;
    let (mut pcm, mut right) = (Vec::new(), Vec::new());
    while let Some(packet) = r.read_dec_packet_itl().map_err(|e| e.to_string())? {
        pcm.extend(packet.iter().step_by(channels).map(|&s| s as f32 / 32768.0));
        right.extend(
            packet
                .iter()
                .skip(1.min(channels - 1))
                .step_by(channels)
                .map(|&s| s as f32 / 32768.0),
        );
    }
    Ok((pcm, right, rate))
}
