mod device;
mod reader;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::mpsc::{Receiver, SyncSender};

use windows::Win32::Media::MediaFoundation::{
    MFShutdown, MFStartup, MFSTARTUP_NOSOCKET, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

use self::reader::{Reader, ReaderSource};
use crate::decode::{Container, Event, Fragments, Seek, Segment};
use crate::frame::Frame;

pub use self::device::HardwareDevice;

pub(crate) const NO_VIDEO_DECODER: Option<&str> = None;

const HARDWARE_THEN_SOFTWARE: [bool; 2] = [true, false];

/// Media Foundation, hardware decoding through a D3D11 device where it works.
pub(crate) struct VideoDecoder {
    hardware_modes: Vec<bool>,
    /// The fragments' readers share one device (software without one).
    shared_device: Option<HardwareDevice>,
}

impl VideoDecoder {
    pub(crate) fn start(streaming: bool) -> Result<VideoDecoder, String> {
        Self::start_with_modes(&HARDWARE_THEN_SOFTWARE, streaming)
    }

    fn start_with_modes(hardware_modes: &[bool], streaming: bool) -> Result<VideoDecoder, String> {
        // SAFETY: COM and Media Foundation for this decode thread, shut down by finish
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)
                .map_err(|e| format!("Media Foundation: {e}"))?;
        }
        let shared_device = if streaming && hardware_modes.contains(&true) {
            // SAFETY: COM and Media Foundation started above
            unsafe { HardwareDevice::new() }.ok()
        } else {
            None
        };
        Ok(VideoDecoder {
            hardware_modes: hardware_modes.to_vec(),
            shared_device,
        })
    }

    pub(crate) fn decode_file(
        &mut self,
        path: &Path,
        commands: Receiver<Seek>,
        events: &SyncSender<Event>,
    ) {
        self.open_and_run(&ReaderSource::File(path), commands, events);
    }

    pub(crate) fn decode_memory(
        &mut self,
        bytes: Vec<u8>,
        container: Container,
        commands: Receiver<Seek>,
        events: &SyncSender<Event>,
    ) {
        // Media Foundation's hardware VP8 path gives every second frame at twice its duration (measured, RTX 3090)
        if container == Container::WebM && self.hardware_modes.contains(&false) {
            self.hardware_modes = vec![false];
        }
        self.open_and_run(&ReaderSource::Memory(&bytes, container), commands, events);
    }

    fn open_and_run(
        &self,
        source: &ReaderSource,
        commands: Receiver<Seek>,
        events: &SyncSender<Event>,
    ) {
        let mut last_error = None;
        let mut opened = None;
        for &hardware in &self.hardware_modes {
            // SAFETY: COM and Media Foundation started on this thread
            match unsafe { Reader::open(source, hardware) } {
                Ok(reader) => {
                    opened = Some(reader);
                    break;
                }
                Err(e) => last_error = Some(e),
            }
        }
        match opened {
            // SAFETY: the reader made on this thread
            Some(reader) => unsafe { reader.run(commands, events.clone()) },
            None => {
                let _ = events.send(Event::Failed(format!(
                    "the video cannot be opened ({})",
                    last_error.map_or_else(String::new, |e| e.to_string())
                )));
            }
        }
    }

    pub(crate) fn finish(self) {
        drop(self.shared_device);
        // SAFETY: the startup calls' counterparts on the same thread
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

/// Each fragment as a progressive file of its own; a file that is not fragmented whole, hardware first.
impl Fragments for VideoDecoder {
    type Segment = Reader;

    fn open(
        &mut self,
        index: &crate::container::mp4::FragmentIndex,
        head: &[u8],
        data: &[u8],
        k: usize,
    ) -> Result<Reader, String> {
        let segment = index
            .progressive_fragment(head, data, k)
            .ok_or_else(|| format!("fragment {k} cannot be read"))?;
        let source = ReaderSource::Memory(&segment, Container::Mp4);
        // SAFETY: readers on this thread's Media Foundation, the shared device alive with self
        unsafe {
            self.shared_device
                .as_ref()
                .and_then(|device| Reader::open_with(&source, Some(device)).ok())
                .map(Ok)
                .unwrap_or_else(|| Reader::open_with(&source, None))
        }
        .map_err(|e| format!("fragment {k}: {e}"))
    }

    fn whole(&mut self, bytes: Vec<u8>, commands: Receiver<Seek>, events: &SyncSender<Event>) {
        let source = ReaderSource::Memory(&bytes, Container::Mp4);
        // SAFETY: as above
        match self
            .hardware_modes
            .iter()
            .find_map(|&hardware| unsafe { Reader::open(&source, hardware) }.ok())
        {
            Some(reader) => unsafe { reader.run(commands, events.clone()) },
            None => {
                let _ = events.send(Event::Failed("the video cannot be opened".into()));
            }
        }
    }
}

impl Segment for Reader {
    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn hardware(&self) -> bool {
        self.hardware
    }

    fn seek(&mut self, t: f64) {
        // SAFETY: the reader's own source, on its thread
        let _ = unsafe { Reader::seek(self, t) };
    }

    fn next(&mut self, skip: &mut Option<f64>) -> Result<Option<Frame>, String> {
        // SAFETY: as above
        unsafe { Reader::next(self, skip) }.map_err(|e| format!("decode: {e}"))
    }
}
