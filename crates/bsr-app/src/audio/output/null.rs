use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::Output;
use crate::audio::mixer::Mixer;
use crate::audio::wav::WavWriter;

/// The usual WASAPI mix rate.
pub(in crate::audio) const NULL_RATE: u32 = 48000;
/// 10 ms, WASAPI shared mode's period.
const NULL_FRAMES: usize = 480;
/// After a machine stall the clock does not catch up in a burst.
const MAX_CATCH_UP: Duration = Duration::from_millis(200);

/// Renders NULL_FRAMES every 10 ms of the app's clock, the first frame playing at its render time.
pub(in crate::audio) fn start_null(
    mut mixer: Mixer,
    epoch: Instant,
    recording: Option<WavWriter>,
) -> Output {
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let thread = std::thread::Builder::new()
        .name("audio (null)".into())
        .spawn(move || {
            let mut recording = recording;
            let mut out = vec![0f32; NULL_FRAMES * 2];
            let mut tap = Vec::with_capacity(NULL_FRAMES * 2);
            let period = Duration::from_secs_f64(NULL_FRAMES as f64 / NULL_RATE as f64);
            let mut next = Instant::now();
            while !stopped.load(Ordering::Relaxed) {
                let playback = next.duration_since(epoch).as_secs_f64();
                tap.clear();
                mixer.render(&mut out, 2, playback, recording.as_ref().map(|_| &mut tap));
                if let Some(recording) = &mut recording {
                    recording.write(&tap);
                }
                next += period;
                let now = Instant::now();
                if next > now {
                    std::thread::sleep(next - now);
                } else if now - next > MAX_CATCH_UP {
                    next = now;
                }
            }
            recording
        })
        .expect("the audio thread");
    Output::Null {
        stop,
        thread: Some(thread),
    }
}
