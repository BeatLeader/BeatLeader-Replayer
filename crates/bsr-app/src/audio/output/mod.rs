//! The audio outputs: the default device through cpal (WASAPI shared mode on Windows, PulseAudio on Linux), or a null
//! device (`--audio null`) that renders on a thread paced by the clock, as the device would, and opens nothing. Either
//! can record the mix (before the master gain) to a WAV file (`--mix-out`). A video render's output renders the mix on
//! the render loop's clock.

mod device;
mod null;
mod render;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub(super) use self::device::open_device;
pub(super) use self::null::{start_null, NULL_RATE};
pub(super) use self::render::{RenderOutput, RENDER_RATE};
use super::wav::WavWriter;

pub(super) enum Output {
    /// The thread ends, its recording finished, once `owner` is gone.
    Null {
        owner: Arc<()>,
        thread: std::thread::JoinHandle<Option<PathBuf>>,
    },
    Device {
        stream: cpal::Stream,
        recording: Arc<Mutex<Option<WavWriter>>>,
    },
    Render(Box<RenderOutput>),
}

impl Output {
    /// Stops the output; returns the recording's file.
    pub(super) fn finish(self) -> Option<PathBuf> {
        match self {
            Output::Null { owner, thread } => {
                drop(owner);
                thread.join().ok()?
            }
            Output::Device { stream, recording } => {
                drop(stream);
                finish_recording(&recording)
            }
            Output::Render(_) => None,
        }
    }
}

/// A device recording finished once its stream is gone.
fn finish_recording(recording: &Mutex<Option<WavWriter>>) -> Option<PathBuf> {
    recording.lock().ok()?.take()?.finish().ok()
}
