use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

pub(crate) struct Nanoseconds(AtomicU64);

impl Nanoseconds {
    const fn new() -> Nanoseconds {
        Nanoseconds(AtomicU64::new(0))
    }

    pub(crate) fn add(&self, elapsed: Duration) {
        self.0.fetch_add(elapsed.as_nanos() as u64, Relaxed);
    }

    pub(crate) fn get(&self) -> u64 {
        self.0.load(Relaxed)
    }

    fn ms(&self) -> f64 {
        (self.get() as f64 / 1e4).round() / 100.0
    }
}

/// The decode threads' totals over all videos of the process.
pub(crate) struct Stats {
    pub(crate) read_sample: Nanoseconds,
    pub(crate) lock: Nanoseconds,
    pub(crate) copy: Nanoseconds,
    pub(crate) fragment_setup: Nanoseconds,
    pub(crate) frames: AtomicU64,
    pub(crate) frames_without_swap: AtomicU64,
    pub(crate) reused_buffers: AtomicU64,
}

pub(crate) static STATS: Stats = Stats {
    read_sample: Nanoseconds::new(),
    lock: Nanoseconds::new(),
    copy: Nanoseconds::new(),
    fragment_setup: Nanoseconds::new(),
    frames: AtomicU64::new(0),
    frames_without_swap: AtomicU64::new(0),
    reused_buffers: AtomicU64::new(0),
};

impl Stats {
    pub(crate) fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "readSampleMs": self.read_sample.ms(),
            "lockMs": self.lock.ms(),
            "copyMs": self.copy.ms(),
            "fragmentMs": self.fragment_setup.ms(),
            "frames": self.frames.load(Relaxed),
            "rgbaFrames": self.frames_without_swap.load(Relaxed),
            "reused": self.reused_buffers.load(Relaxed),
        })
    }
}
