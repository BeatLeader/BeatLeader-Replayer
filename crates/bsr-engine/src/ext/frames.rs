use super::*;

impl ExtRenderer {
    pub(super) fn ready_through(&self) -> u64 {
        calls_ready(
            self.calls,
            self.building
                .values()
                .map(|&(_, call)| call)
                .chain(self.work.iter().map(|&(_, call)| call)),
        )
    }

    pub(super) fn oldest_building(&self) -> Option<u64> {
        self.building.values().map(|&(seq, _)| seq).min()
    }

    pub(super) fn made(&mut self, kind: Kind, id: u32) {
        self.seqs.insert((kind, id), self.next_seq);
        self.next_seq += 1;
    }

    /// One no longer live: false.
    pub(super) fn young(&self, kind: Kind, id: u32, from: u64) -> bool {
        self.seqs.get(&(kind, id)).is_some_and(|&s| s >= from)
    }

    pub(super) fn draw_young(&self, d: &ext::Draw, from: u64) -> bool {
        self.young(Kind::RenderPipeline, d.pipeline, from)
            || d.groups
                .iter()
                .any(|&g| self.young(Kind::BindGroup, g, from))
            || d.vertex
                .iter()
                .any(|v| self.young(Kind::Buffer, v.buffer, from))
            || d.index
                .is_some_and(|ix| self.young(Kind::Buffer, ix.buffer, from))
    }

    pub(super) fn work_young(&self, w: &Work, from: u64) -> bool {
        match w {
            Work::Dispatch {
                pipeline, groups, ..
            } => {
                self.young(Kind::ComputePipeline, *pipeline, from)
                    || groups.iter().any(|&g| self.young(Kind::BindGroup, g, from))
            }
            Work::Copy { src, dst, .. } => {
                self.young(Kind::Buffer, *src, from) || self.young(Kind::Buffer, *dst, from)
            }
            Work::Offscreen { color, draws, .. } => {
                self.young(Kind::View, *color, from)
                    || draws.iter().any(|d| self.draw_young(d, from))
            }
        }
    }

    pub fn frames_sent(&self) -> u64 {
        self.frames
    }

    pub fn send(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, message: &ext::Message<'_>) {
        if self.failed.is_some() {
            return;
        }
        enum Answer {
            Bytes(Vec<u8>),
            InPlace(Box<dyn AnswerBytes>),
        }
        self.calls += 1;
        let encoded = message.encode();
        let answer = match self.bridge.call_in_place(&encoded) {
            Some(Ok(a)) if a.len() > IN_PLACE_CHUNK => Answer::InPlace(a),
            Some(Ok(a)) => {
                let mut bytes = vec![0; a.len()];
                a.read(0, &mut bytes);
                Answer::Bytes(bytes)
            }
            Some(Err(e)) => return self.fail(e),
            None => match self.bridge.call(&encoded) {
                Ok(a) => Answer::Bytes(a),
                Err(e) => return self.fail(e),
            },
        };
        match message {
            ext::Message::Frame(_) => {
                self.draws.clear();
                self.screen = None;
            }
            ext::Message::Replay(_) => self.last = None,
            _ => {}
        }
        match answer {
            Answer::Bytes(bytes) => self.apply(device, queue, &bytes),
            Answer::InPlace(big) => self.apply_in_place(device, queue, &*big),
        }
    }

    /// Note events delivered in (previous frame, this frame]; one whose delivery is a freeze's
    /// crossing frame comes in the first frozen frame after it (with `frozen_frames`).
    pub fn frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mut input: ext::FrameInput,
        events: &[ExtEvent],
    ) {
        self.collect_pipelines(device);
        input.ready_through = if self.sync_pipelines {
            u64::MAX
        } else {
            self.ready_through()
        };
        let dt = self.last.map_or(0.0, |l| input.song_time - l);
        input.seek = self.last.is_none() || !(0.0..=MAX_STEP).contains(&dt);
        let next_dt = self.next_dt.take();
        let time_scale = self.time_scale.max(1e-3);
        input.dt = if input.seek {
            0.0
        } else {
            next_dt.unwrap_or(dt / time_scale)
        };
        input.target_fps = self.target_fps;
        self.repeats = if !input.seek && dt == 0.0 {
            self.repeats + 1
        } else {
            0
        };
        if let (false, Some(last)) = (input.seek, self.last) {
            let now = input.song_time;
            let held = |e: &ExtEvent| self.frozen_frames && e.after_crossing && e.at == now;
            let from = events.partition_point(|e| e.at <= last);
            let to = events.partition_point(|e| e.at <= now);
            input.events.extend(
                events[from..to.max(from)]
                    .iter()
                    .filter(|e| !held(e))
                    .map(|e| e.event),
            );
            if self.frozen_frames && self.repeats == 1 {
                let at = events.partition_point(|e| e.at < now);
                input.events.extend(
                    events[at..to.max(at)]
                        .iter()
                        .filter(|e| held(e))
                        .map(|e| e.event),
                );
            }
        }
        input.redraw = !self.frozen_frames && self.repeats > 0;
        if self.frozen_frames && self.repeats > 0 {
            let pose = [input.hands[0].pose, input.hands[1].pose];
            input.history.splice(
                0..0,
                std::iter::repeat_n(pose, self.repeats.min(ext::HISTORY_FRAMES)),
            );
            input.history.truncate(ext::HISTORY_FRAMES);
        }
        if self.pose_lag {
            let lagged = if input.redraw {
                self.lag_used.clone()
            } else {
                let lagged = if input.seek {
                    None
                } else {
                    self.lag_prev.take()
                };
                self.lag_prev = Some((input.hands, input.head, input.history.clone()));
                self.lag_used = lagged.clone();
                lagged
            };
            if let Some((hands, head, history)) = lagged {
                (input.hands, input.head, input.history) = (hands, head, history);
            }
        }
        input.clock = self
            .next_clock
            .take()
            .unwrap_or(input.song_time as f64 / time_scale as f64);
        self.last = Some(input.song_time);
        self.frames += 1;
        input.index = self.frames;
        index_views(&mut input.views);
        self.frame_views.clone_from(&input.views);
        self.send(device, queue, &ext::Message::Frame(input));
    }

    /// A module's simulation state carries from frame to frame.
    pub fn advance(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        input: ext::FrameInput,
        events: &[ExtEvent],
    ) {
        self.frame(device, queue, input, events);
        if self.work.is_empty() {
            return;
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ext advance"),
        });
        self.encode_work(&mut encoder);
        queue.submit([encoder.finish()]);
    }
}

/// bsr_ext::FrameInput::history's song times, newest first: the frames before the first frame at
/// or after `now`, spaced back from `now` as they are from it. A step over MAX_STEP is no game
/// frame but a skip (an intro or outro skip moves the song time within one frame): it spaces as
/// the step beside it.
pub(crate) fn history_times(times: &[f32], now: f32) -> Vec<f32> {
    let mut out = Vec::with_capacity(ext::HISTORY_FRAMES);
    if times.is_empty() {
        return out;
    }
    let step = |j: usize| times[j] - times[j - 1];
    let frame_step = |j: usize| {
        [j - 1, j + 1]
            .into_iter()
            .filter(|&n| n >= 1 && n < times.len())
            .map(step)
            .find(|&s| s <= MAX_STEP)
            .unwrap_or(0.0)
    };
    let anchor = times.partition_point(|&t| t < now).min(times.len() - 1);
    let mut skipped = 0.0;
    for i in 1..=anchor.min(ext::HISTORY_FRAMES) {
        let j = anchor - i + 1;
        if step(j) > MAX_STEP {
            skipped += step(j) - frame_step(j);
        }
        out.push(now - (times[anchor] - times[anchor - i] - skipped));
    }
    out
}

/// Those before the oldest of `unready` (calls with a pipeline building or work not run).
pub(super) fn calls_ready(calls: u64, unready: impl Iterator<Item = u64>) -> u64 {
    unready.min().map_or(calls, |call| call.saturating_sub(1))
}

/// Views past [`ext::MAX_VIEWS`] are dropped.
pub(super) fn index_views(views: &mut Vec<ext::View>) {
    views.truncate(ext::MAX_VIEWS);
    for (i, v) in views.iter_mut().enumerate() {
        v.index = i as u8;
    }
}
