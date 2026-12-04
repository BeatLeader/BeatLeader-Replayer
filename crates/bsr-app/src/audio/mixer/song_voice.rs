use std::sync::Arc;

use bsr_shell_play::songclock::Voice;

use super::{Mixer, CHUNK};
use crate::audio::dsp::{Kernel, Source, Wsola};

/// The decoded song so far.
pub(super) struct Song {
    pub(super) rate: f64,
    pub(super) chunks: Vec<Arc<[f32]>>,
    pub(super) frames: i64,
    pub(super) complete: bool,
}

impl Song {
    pub(super) fn new(rate: f64) -> Song {
        Song {
            rate,
            chunks: Vec::with_capacity(4096),
            frames: 0,
            complete: false,
        }
    }
}

impl Source for Song {
    fn frame(&self, i: i64) -> Option<[f32; 2]> {
        if i < 0 {
            return Some([0.0; 2]);
        }
        if i >= self.frames {
            return if self.complete { Some([0.0; 2]) } else { None };
        }
        let chunk = &self.chunks[i as usize / CHUNK];
        let k = (i as usize % CHUNK) * 2;
        Some([chunk[k], chunk[k + 1]])
    }
}

pub(super) struct SongVoice {
    pub(super) kind: Voice,
    when: f64,
    offset: f64,
    pub(super) rate: f64,
    pub(super) started: bool,
    /// Resampled: the song frame read next. Stretched: the stretched stream's frame read next.
    pub(super) position: f64,
    pub(super) stretch: Option<Wsola>,
    stalled: bool,
}

impl SongVoice {
    pub(super) fn new(
        kind: Voice,
        when: f64,
        offset: f64,
        rate: f64,
        stretch: Option<Wsola>,
    ) -> SongVoice {
        SongVoice {
            kind,
            when,
            offset,
            rate,
            started: false,
            position: 0.0,
            stretch,
            stalled: false,
        }
    }

    /// The song frame the voice is at.
    pub(super) fn nominal_position(&self) -> f64 {
        self.stretch
            .as_ref()
            .map_or(self.position, |w| w.nominal(self.position))
    }
}

impl Mixer {
    /// The song voice's sample at context time `t` (s).
    pub(super) fn song_sample(&mut self, t: f64) -> [f32; 2] {
        let (Some(voice), Some(song)) = (&mut self.voice, &self.song) else {
            return [0.0; 2];
        };
        if !voice.started {
            if t < voice.when {
                return [0.0; 2];
            }
            voice.started = true;
            // a late start: the voice joins its line where it is now
            let late = t - voice.when;
            if late * self.rate > 1.0 {
                self.record.late_frames += (late * self.rate) as u64;
            }
            let at = (voice.offset + late * voice.rate) * song.rate;
            match &mut voice.stretch {
                Some(stretch) => {
                    *stretch = Wsola::new(song.rate, voice.rate.max(self.pitch_threshold), at);
                    voice.position = 0.0;
                }
                None => voice.position = at,
            }
        }
        let song_step = song.rate / self.rate;
        let sample = match &mut voice.stretch {
            // resampled at the speed (the copy), or the stretched voice at 1x
            None => {
                let step = if voice.kind == Voice::Resampled {
                    voice.rate * song_step
                } else {
                    song_step
                };
                let needed = voice.position.floor() as i64 + Kernel::reach(step);
                if song.frame(needed).is_none() {
                    None
                } else {
                    let sample = self.kernel.read(song, voice.position, step);
                    if sample.is_some() {
                        voice.position += step;
                    }
                    sample
                }
            }
            // the stretched stream (the song's rate), read at the device's rate
            Some(stretch) => {
                let needed = voice.position.floor() as i64 + Kernel::reach(song_step);
                if stretch.frame(song, needed).is_none() {
                    None
                } else {
                    let sample = self
                        .kernel
                        .read(&stretch.output(), voice.position, song_step);
                    voice.position += song_step;
                    sample
                }
            }
        };
        match sample {
            Some(sample) => {
                if voice.stalled {
                    voice.stalled = false;
                    self.record.stalled_at = None;
                    self.record.resumed = Some((voice.nominal_position() / song.rate, t));
                    self.record.resumes += 1;
                }
                sample
            }
            None => {
                if !voice.stalled {
                    voice.stalled = true;
                    self.record.stalled_at = Some(voice.nominal_position() / song.rate);
                }
                [0.0; 2]
            }
        }
    }
}
