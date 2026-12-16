use std::cell::RefCell;
use std::rc::Rc;

use super::session::Session;
use crate::video::container::CodedSample;
use crate::video::decode::Segment;
use crate::video::frame::Frame;

/// A run of samples decoded in order (a fragment, or a whole track), their frames out in presentation order.
pub(crate) struct SampleRun {
    session: Rc<RefCell<Session>>,
    data: Vec<u8>,
    samples: Vec<CodedSample>,
    /// The earliest presentation time of samples[i..].
    earliest_from: Vec<f64>,
    next: usize,
    ready: Vec<Frame>,
}

impl SampleRun {
    pub(super) fn new(
        session: Rc<RefCell<Session>>,
        data: Vec<u8>,
        samples: Vec<CodedSample>,
    ) -> SampleRun {
        let mut earliest_from = vec![f64::INFINITY; samples.len() + 1];
        for i in (0..samples.len()).rev() {
            earliest_from[i] = earliest_from[i + 1].min(samples[i].pts);
        }
        SampleRun {
            session,
            data,
            samples,
            earliest_from,
            next: 0,
            ready: Vec::new(),
        }
    }
}

impl Segment for SampleRun {
    fn size(&self) -> (u32, u32) {
        let session = self.session.borrow();
        (session.width, session.height)
    }

    fn hardware(&self) -> bool {
        self.session.borrow().hardware
    }

    fn seek(&mut self, t: f64) {
        // from the last sync sample showing at or before `t` (none: the first)
        self.next = self
            .samples
            .iter()
            .rposition(|s| s.keyframe && s.pts <= t + 1e-4)
            .unwrap_or(0);
        for frame in self.ready.drain(..) {
            frame.recycle();
        }
    }

    fn next(&mut self, skip: &mut Option<f64>) -> Result<Option<Frame>, String> {
        loop {
            // a decoded frame leaves once no sample still to decode shows before it
            let bound = self.earliest_from[self.next];
            if self.ready.first().is_some_and(|f| f.ts < bound - 1e-6) {
                let frame = self.ready.remove(0);
                if let Some(s) = *skip {
                    if frame.ts + frame.dur <= s + 1e-4 {
                        frame.recycle();
                        continue;
                    }
                    *skip = None;
                }
                return Ok(Some(frame));
            }
            let Some(&sample) = self.samples.get(self.next) else {
                // the end: whatever is left, in order
                if self.ready.is_empty() {
                    return Ok(None);
                }
                return Ok(Some(self.ready.remove(0)));
            };
            self.next += 1;
            let show = skip.is_none_or(|k| sample.pts + sample.duration > k + 1e-4);
            let bytes = self
                .data
                .get(sample.offset..sample.offset + sample.size)
                .ok_or("a sample past the data")?;
            let frames = self
                .session
                .borrow_mut()
                .decode(bytes, &sample, show)
                .map_err(|e| format!("decode: {e}"))?;
            for frame in frames {
                let at = self.ready.partition_point(|r| r.ts <= frame.ts);
                self.ready.insert(at, frame);
            }
        }
    }
}
