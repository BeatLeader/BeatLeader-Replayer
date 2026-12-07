use wasm_bindgen::prelude::*;

use super::Player;

#[wasm_bindgen]
impl Player {
    /// `complete`: decoded at FMOD's mixer rate (44.1 kHz, what GetSpectrumData reads); `right`: channel 1, for AudioLink.
    pub fn set_song_pcm(
        &mut self,
        pcm: Vec<f32>,
        rate: f32,
        complete: bool,
        right: Option<Vec<f32>>,
    ) {
        self.core.set_song_pcm(pcm, rate, complete, right)
    }

    pub fn append_song_pcm(&mut self, pcm: &[f32], rate: f32, from: u32) {
        self.core.append_song_pcm(pcm, rate, from)
    }

    pub fn audio_link_wanted(&self) -> bool {
        self.core.audio_link_wanted()
    }

    pub fn audio_link_state(&self) -> String {
        self.core.audio_link_state()
    }

    pub fn audio_link_read_start(&mut self) -> bool {
        self.core.audio_link_read_start()
    }

    /// 128 x 64 RGBA f32, row 0 first; empty until mapped.
    pub fn audio_link_texels(&mut self) -> Vec<f32> {
        self.core.audio_link_texels()
    }

    pub fn spectrum(&self) -> Vec<f32> {
        self.core.spectrum()
    }

    /// 6 floats each, by time: [note time, colour (0 left, 1 right), short set (0 / 1), volume multiplier, result (0 none,
    /// 1 good, 2 bad, 3 miss), BeatLeader's delivery time (infinity: none)].
    pub fn cut_sounds(&self) -> Vec<f32> {
        self.core.cut_sounds()
    }

    /// Per cut sound in cut_sounds()' order: [n, then n x (song time, volume)].
    pub fn cut_sound_envelopes(&self) -> Vec<f32> {
        self.core.cut_sound_envelopes()
    }

    /// `real`: when BeatLeader delivers the replay's cuts of notes and chain heads, else every note's and chain head's time.
    pub fn hit_times(&self, real: bool) -> Vec<f32> {
        self.core.hit_times(real)
    }

    /// FireEffects end their last segment at the song's end on maps whose info has no songDuration.
    pub fn set_song_length(&mut self, seconds: f32) {
        self.core.set_song_length(seconds)
    }

    /// The new inflated bytes of a streamed zip's song entry (before the info: the first audio-looking entry).
    pub fn song_bytes(&mut self) -> Option<Vec<u8>> {
        self.core.song_bytes()
    }

    pub fn song_done(&self) -> bool {
        self.core.song_done()
    }

    pub fn song_restart(&mut self) -> bool {
        self.core.song_restart()
    }

    pub fn take_song(&mut self) -> Option<Vec<u8>> {
        self.core.take_song()
    }
}
