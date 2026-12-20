//! The song's tempo guess, onsets and spectrogram (bsr-timing), from its mono samples.

use crate::{json, Editor};
use bsr_timing::Band;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(getter_with_clone)]
pub struct SongSpectrogram {
    pub rate: f64,
    pub bins: u32,
    pub data: Vec<u8>,
}

#[wasm_bindgen]
impl Editor {
    #[wasm_bindgen(js_name = analyzeSong)]
    pub fn analyze_song(samples: &[f32], sample_rate: u32) -> String {
        let analysis = bsr_timing::analyze(samples, sample_rate);
        let guess = bsr_timing::guess_timing(&analysis);
        let band = |band: Band| match band {
            Band::Low => 0,
            Band::Mid => 1,
            Band::High => 2,
        };
        json(&serde_json::json!({
            "bpm": guess.bpm,
            "confidence": guess.confidence,
            "alternatives": guess.alternatives,
            "firstBeat": guess.first_beat,
            "downbeat": guess.downbeat,
            "steady": guess.steady,
            "regions": guess.regions.iter().map(|region| serde_json::json!({
                "time": region.start_time,
                "beat": region.start_beat,
                "bpm": region.bpm,
            })).collect::<Vec<_>>(),
            "onsets": analysis
                .onsets
                .iter()
                .map(|onset| (onset.time, onset.strength, band(onset.band)))
                .collect::<Vec<_>>(),
        }))
    }

    /// The song view's mel spectrogram: `bins` bands per frame, `rate` frames per second.
    pub fn spectrogram(samples: &[f32], sample_rate: u32) -> SongSpectrogram {
        let spectrogram = bsr_timing::spectrogram(samples, sample_rate);
        SongSpectrogram {
            rate: spectrogram.rate,
            bins: spectrogram.bins as u32,
            data: spectrogram.data,
        }
    }
}
