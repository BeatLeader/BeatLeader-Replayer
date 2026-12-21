use wasm_bindgen::prelude::*;

use super::Player;
use bsr_player::{SongViewSwitches, SoundChannel};

/// The song in 3D.
#[wasm_bindgen]
impl Player {
    /// The viewer's settings; `relief`: the spectrogram as a height field, else flat.
    pub fn set_song_view(&mut self, grid: bool, spectrogram: bool, channels: bool, relief: bool) {
        self.core.set_song_view(grid, spectrogram, channels, relief)
    }

    /// The map editor's [grid, spectrogram, channels, relief (0 / 1), lines per beat, waveform? (0 / 1)] in place of
    /// the settings'; empty gives them back.
    pub fn set_editor_song_view(&mut self, switches: &[f32]) {
        self.core.set_editor_song_view(match switches {
            [grid, spectrogram, channels, relief, divisions, rest @ ..] => Some(SongViewSwitches {
                grid: *grid != 0.0,
                spectrogram: *spectrogram != 0.0,
                channels: *channels != 0.0,
                relief: *relief != 0.0,
                divisions: divisions.max(1.0) as u32,
                waveform: rest.first().is_some_and(|&w| w != 0.0),
            }),
            _ => None,
        })
    }

    /// Mono samples at `rate` (a separated stem) whose spectrogram is shown in place of the song's; empty gives the
    /// song's back.
    pub fn set_song_view_source(&mut self, samples: Vec<f32>, rate: f32) {
        self.core.set_song_view_source(samples, rate)
    }

    /// Per channel an sRGB rgb in `colors`, its hit count in `counts` and its icon's atlas rect (x, y, width, height
    /// pixels; zero width: none) in `icons`; `times` (song seconds, ascending per channel) and `strengths` (0..1)
    /// channel after channel.
    pub fn set_song_channels(
        &mut self,
        colors: &[f32],
        counts: &[u32],
        icons: &[f32],
        times: &[f32],
        strengths: &[f32],
    ) {
        let mut from = 0usize;
        let mut icons = icons.as_chunks::<4>().0.iter();
        let channels = counts
            .iter()
            .zip(colors.as_chunks::<3>().0)
            .map(|(&count, color)| {
                let to = (from + count as usize)
                    .min(times.len())
                    .min(strengths.len());
                let channel = SoundChannel {
                    color: *color,
                    times: times[from.min(to)..to].to_vec(),
                    strengths: strengths[from.min(to)..to].to_vec(),
                    icon: icons.next().filter(|r| r[2] > 0.0 && r[3] > 0.0).copied(),
                };
                from = to;
                channel
            })
            .collect();
        self.core.set_song_channels(channels)
    }

    /// {grid, spectrogram, channels, divisions, relief, editor, shown, source ("song" | "given" | null), progress
    /// (0..1 | null), hits}.
    pub fn song_view_state(&self) -> String {
        self.core.song_view_state()
    }
}
