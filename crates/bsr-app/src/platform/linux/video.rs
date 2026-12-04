use std::path::Path;
use std::sync::mpsc::{Receiver, SyncSender};

use crate::video::decode::{Command, Container, Event, Fragments, Segment};
use crate::video::frame::Frame;

/// Linux guarantees no system decoder (FFmpeg, VA-API, GStreamer are optional).
pub(crate) const NO_VIDEO_DECODER: Option<&str> =
    Some("no video on Linux yet: this build has no video decoder");

pub(crate) enum VideoDecoder {}

impl VideoDecoder {
    pub(crate) fn start(_streaming: bool) -> Result<VideoDecoder, String> {
        Err(NO_VIDEO_DECODER.unwrap_or_default().into())
    }

    pub(crate) fn decode_file(
        &mut self,
        _path: &Path,
        _commands: Receiver<Command>,
        _events: &SyncSender<Event>,
    ) {
        match *self {}
    }

    pub(crate) fn decode_memory(
        &mut self,
        _bytes: Vec<u8>,
        _container: Container,
        _commands: Receiver<Command>,
        _events: &SyncSender<Event>,
    ) {
        match *self {}
    }

    pub(crate) fn finish(self) {
        match self {}
    }
}

impl Fragments for VideoDecoder {
    type Segment = VideoDecoder;

    fn open(
        &mut self,
        _index: &crate::video::container::mp4::FragmentIndex,
        _head: &[u8],
        _data: &[u8],
        _k: usize,
    ) -> Result<VideoDecoder, String> {
        match *self {}
    }

    fn whole(
        &mut self,
        _bytes: Vec<u8>,
        _commands: Receiver<Command>,
        _events: &SyncSender<Event>,
    ) {
        match *self {}
    }
}

impl Segment for VideoDecoder {
    fn size(&self) -> (u32, u32) {
        match *self {}
    }

    fn hardware(&self) -> bool {
        match *self {}
    }

    fn seek(&mut self, _t: f64) {
        match *self {}
    }

    fn next(&mut self, _skip: &mut Option<f64>) -> Result<Option<Frame>, String> {
        match *self {}
    }
}
