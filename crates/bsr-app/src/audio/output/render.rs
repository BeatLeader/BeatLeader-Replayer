use crate::audio::mixer::Mixer;

/// The video encoders' audio rate.
pub(in crate::audio) const RENDER_RATE: u32 = 48000;
/// 20 ms.
const BLOCK_FRAMES: u64 = 960;

/// A video render's output: no device and no thread; the mix is rendered when the render loop moves the clock.
pub(in crate::audio) struct RenderOutput {
    mixer: Mixer,
    frames: u64,
    device_buffer: Vec<f32>,
}

impl RenderOutput {
    pub(in crate::audio) fn new(mixer: Mixer) -> RenderOutput {
        RenderOutput {
            mixer,
            frames: 0,
            device_buffer: Vec::with_capacity(BLOCK_FRAMES as usize * 2),
        }
    }

    /// The mix before the master gain (stereo) from the last call up to `now` (s on the app's clock), appended to
    /// `out`.
    pub(in crate::audio) fn render_until(&mut self, now: f64, out: &mut Vec<f32>) {
        let target = (now * RENDER_RATE as f64).round().max(0.0) as u64;
        while self.frames < target {
            let count = (target - self.frames).min(BLOCK_FRAMES);
            self.device_buffer.resize(count as usize * 2, 0.0);
            let playback = self.frames as f64 / RENDER_RATE as f64;
            self.mixer
                .render(&mut self.device_buffer, 2, playback, Some(&mut *out));
            self.frames += count;
        }
    }
}
