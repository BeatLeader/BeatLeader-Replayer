// Each platform's decoder reads its own part of the containers.
#![allow(dead_code)]

pub(crate) mod mp4;
pub(crate) mod webm;

/// A coded video frame in its container: where its bytes are, its times in s.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct CodedSample {
    pub(crate) offset: usize,
    pub(crate) size: usize,
    pub(crate) dts: f64,
    pub(crate) pts: f64,
    pub(crate) duration: f64,
    pub(crate) keyframe: bool,
}
