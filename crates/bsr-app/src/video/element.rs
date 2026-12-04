use std::collections::VecDeque;
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender};

use super::decode::{decode, Command, Download, Event, Input};
use super::frame::Frame;

/// Frames decoded ahead of the clock.
pub(super) const AHEAD: usize = 3;

/// Cinema's video seen as a <video> element: play / pause / seek / rate move a media clock, frames show by their
/// timestamps, a seek waits for the first frame covering its target, a decoder that falls behind holds the clock.
pub(crate) struct VideoElement {
    commands: Sender<Command>,
    events: Receiver<Event>,
    generation: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) duration: f64,
    pub(crate) hardware: bool,
    pub(crate) ready: bool,
    pub(crate) failed: Option<String>,
    pub(crate) refused: Option<String>,
    paused: bool,
    rate: f64,
    time: f64,
    seeking: Option<f64>,
    ended: bool,
    end_of_stream: bool,
    stalled: bool,
    queue: VecDeque<Frame>,
    last_shown: Option<f64>,
    pub(crate) shown: u64,
    pub(crate) decoded: u64,
    pub(crate) downloaded: Option<Download>,
}

impl VideoElement {
    pub(crate) fn open(input: Input) -> VideoElement {
        let (commands, command_receiver) = channel();
        let (event_sender, events) = sync_channel(AHEAD + 1);
        let _ = std::thread::Builder::new()
            .name("video decode".into())
            .spawn(move || decode(input, command_receiver, event_sender));
        VideoElement {
            commands,
            events,
            generation: 0,
            width: 0,
            height: 0,
            duration: 0.0,
            hardware: false,
            ready: false,
            failed: None,
            refused: None,
            paused: true,
            rate: 1.0,
            time: 0.0,
            seeking: None,
            ended: false,
            end_of_stream: false,
            stalled: false,
            queue: VecDeque::new(),
            last_shown: None,
            shown: 0,
            decoded: 0,
            downloaded: None,
        }
    }

    /// The shown frame's time.
    pub(crate) fn last_frame(&self) -> Option<f64> {
        self.last_shown
    }

    pub(crate) fn aspect(&self) -> Option<f64> {
        (self.ready && self.width > 0 && self.height > 0)
            .then(|| f64::from(self.width) / f64::from(self.height))
    }

    pub(crate) fn element(
        &self,
        youtube: bool,
        preload_auto: bool,
    ) -> bsr_shell_play::cinema::Element {
        bsr_shell_play::cinema::Element {
            youtube,
            ready: self.ready,
            playing: !self.paused,
            seeking: self.seeking.is_some(),
            ended: self.ended,
            buffered: !self.stalled,
            preload_auto,
            time: self.seeking.unwrap_or(self.time),
        }
    }

    pub(crate) fn play(&mut self) {
        // a <video> at its end replays from 0 on play()
        if self.ended {
            self.seek(0.0);
        }
        self.paused = false;
    }

    pub(crate) fn pause(&mut self) {
        self.paused = true;
    }

    pub(crate) fn seek(&mut self, t: f64) {
        let t = t.max(0.0);
        self.generation += 1;
        let _ = self.commands.send(Command::Seek {
            time: t,
            generation: self.generation,
        });
        self.seeking = Some(t);
        self.time = t;
        self.queue.clear();
        self.ended = false;
        self.end_of_stream = false;
        self.stalled = false;
    }

    pub(crate) fn rate(&mut self, rate: f64) {
        self.rate = rate.clamp(0.0625, 16.0);
    }

    fn pull(&mut self) {
        while self.queue.len() < AHEAD {
            match self.events.try_recv() {
                Ok(Event::Opened {
                    width,
                    height,
                    duration,
                    hardware,
                }) => {
                    self.width = width;
                    self.height = height;
                    self.duration = duration;
                    self.hardware = hardware;
                    self.ready = true;
                }
                Ok(Event::Frame { generation, frame }) => {
                    self.decoded += 1;
                    if generation == self.generation {
                        self.queue.push_back(frame);
                    }
                }
                Ok(Event::End { generation }) => {
                    if generation == self.generation {
                        self.end_of_stream = true;
                    }
                }
                Ok(Event::Failed(why)) => self.failed = Some(why),
                Ok(Event::Refused(why)) => {
                    self.refused = Some(why.clone());
                    self.failed = Some(why);
                }
                Ok(Event::Downloaded(download)) => self.downloaded = Some(download),
                Err(_) => break,
            }
        }
    }

    /// `dt` s of wall time passed: the clock moved, the newer frame to show now (None: the shown one stays).
    pub(crate) fn tick(&mut self, dt: f64) -> Option<Frame> {
        self.pull();
        let mut landed = None;
        if let Some(target) = self.seeking {
            // the seek landed: its first frame covers the target
            if !self.queue.is_empty() || self.end_of_stream {
                self.seeking = None;
                self.time = target;
                landed = self.queue.pop_front();
            } else {
                return None;
            }
        } else if !self.paused && self.ready {
            let last = self.queue.back().map(|f| f.ts + f.dur).or(self.last_shown);
            // a decoder behind the clock: the element buffers, its time holds
            self.stalled = !self.end_of_stream
                && self.queue.is_empty()
                && last.is_some_and(|l| self.time >= l);
            if !self.stalled {
                self.time += dt * self.rate;
            }
            if self.end_of_stream
                && self.queue.is_empty()
                && self.duration > 0.0
                && self.time >= self.duration.min(last.unwrap_or(self.duration))
            {
                self.ended = true;
                self.paused = true;
                self.time = self.time.min(self.duration.max(last.unwrap_or(0.0)));
            }
        }
        let mut newest_due = landed;
        while self.queue.front().is_some_and(|f| f.ts <= self.time + 1e-4) {
            newest_due = self.queue.pop_front();
        }
        // the first frame shows from the start, as a loaded element's poster frame
        if newest_due.is_none() && self.last_shown.is_none() {
            newest_due = self.queue.pop_front();
        }
        if let Some(frame) = &newest_due {
            self.last_shown = Some(frame.ts);
            self.shown += 1;
        }
        self.pull();
        newest_due
    }
}

impl Drop for VideoElement {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
        // the thread may wait on a full channel: drain it so it sees the stop
        while self.events.try_recv().is_ok() {}
    }
}
