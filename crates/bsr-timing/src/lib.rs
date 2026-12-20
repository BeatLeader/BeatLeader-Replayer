mod beats;
mod detail;
mod fft;
mod grid;
mod onset;
mod retime;
mod sections;
mod spectrogram;
mod tempo;

pub use detail::{DetailBuilder, DETAIL_BINS, DETAIL_RATE};
pub use onset::analyze;
pub use retime::{snap_ladder_retime, Retime, LADDER};
pub use spectrogram::{spectrogram, Spectrogram, SpectrogramBuilder};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    Low,
    Mid,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Onset {
    pub time: f64,
    pub strength: f32,
    pub band: Band,
}

// Frame i of every envelope describes song time i * hop (latency-corrected). Envelopes are scaled so that their
// 99th percentile is 1. `peaks[i]` = [min, max] of the samples in [i, i + 1) / peaks_per_second.
#[derive(Clone, Debug, Default)]
pub struct SongAnalysis {
    pub sample_rate: u32,
    pub duration: f64,
    pub hop: f64,
    pub onset_strength: Vec<f32>,
    pub band_strength: [Vec<f32>; 3],
    pub onsets: Vec<Onset>,
    pub peaks_per_second: f64,
    pub peaks: Vec<[f32; 2]>,
}

impl SongAnalysis {
    pub fn band(&self, band: Band) -> &[f32] {
        &self.band_strength[band as usize]
    }
}

// A constant tempo from `start_time` on; beats count from the grid's beat 0 at `TimingGuess::first_beat`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoRegion {
    pub start_time: f64,
    pub start_beat: f64,
    pub bpm: f64,
}

#[derive(Clone, Debug, Default)]
pub struct TimingGuess {
    pub bpm: f64,
    pub confidence: f32,
    pub alternatives: Vec<(f64, f32)>,
    pub first_beat: f64,
    pub downbeat: Option<f64>,
    pub beats: Vec<f64>,
    pub steady: bool,
    pub regions: Vec<TempoRegion>,
}

impl TimingGuess {
    pub fn time_to_beat(&self, time: f64) -> f64 {
        let r = region_at(&self.regions, |r| r.start_time <= time);
        r.map_or(0.0, |r| r.start_beat + (time - r.start_time) * r.bpm / 60.0)
    }

    pub fn beat_to_time(&self, beat: f64) -> f64 {
        let r = region_at(&self.regions, |r| r.start_beat <= beat);
        r.map_or(0.0, |r| r.start_time + (beat - r.start_beat) * 60.0 / r.bpm)
    }
}

fn region_at(
    regions: &[TempoRegion],
    started: impl Fn(&TempoRegion) -> bool,
) -> Option<&TempoRegion> {
    regions
        .iter()
        .rev()
        .find(|r| started(r))
        .or(regions.first())
}

pub fn guess_timing(analysis: &SongAnalysis) -> TimingGuess {
    grid::guess(analysis)
}

#[cfg(test)]
mod synth;
