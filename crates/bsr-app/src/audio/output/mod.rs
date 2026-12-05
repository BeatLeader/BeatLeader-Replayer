//! The audio outputs: the default device through cpal (WASAPI shared mode on Windows, PulseAudio on Linux), or a null
//! device (`--audio null`) that renders on a thread paced by the clock, as the device would, and opens nothing. Either
//! can record the mix (before the master gain) to a WAV file (`--mix-out`).

mod device;
mod null;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub(super) use self::device::open_device;
pub(super) use self::null::{start_null, NULL_RATE};
use super::wav::WavWriter;

pub(super) enum Output {
    Null {
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<Option<WavWriter>>>,
    },
    Device {
        stream: cpal::Stream,
        recording: Arc<Mutex<Option<WavWriter>>>,
    },
}

impl Output {
    /// Stops the output; returns the recording's file.
    pub(super) fn finish(self) -> Option<PathBuf> {
        match self {
            Output::Null { stop, mut thread } => {
                stop.store(true, Ordering::Relaxed);
                let recording = thread.take()?.join().ok()??;
                recording.finish().ok()
            }
            Output::Device { stream, recording } => {
                drop(stream);
                let recording = recording.lock().ok()?.take()?;
                recording.finish().ok()
            }
        }
    }
}
