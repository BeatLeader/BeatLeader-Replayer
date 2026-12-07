//! The client's timers on its own clock: ties fire in the order they were set, an interval goes on from its firing.

use super::{error_reply, LiveSocket, Settled};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum TimerKind {
    Connect,
    Tick,
    FlushQueue,
    RequestTimeout(String),
    FetchRecording,
}

pub(super) struct Timer {
    id: u64,
    at: f64,
    /// Ties fire in the order they were set.
    order: u64,
    every: Option<f64>,
    kind: TimerKind,
}

impl LiveSocket {
    pub(super) fn set_timer(&mut self, ms: f64, every: Option<f64>, kind: TimerKind) -> u64 {
        self.timer_ids += 1;
        self.timer_order += 1;
        self.timers.push(Timer {
            id: self.timer_ids,
            at: self.now + ms,
            order: self.timer_order,
            every,
            kind,
        });
        self.timer_ids
    }

    pub(super) fn clear_timer(&mut self, id: Option<u64>) {
        let Some(id) = id else { return };
        self.timers.retain(|timer| timer.id != id);
        if let Some(firing) = &mut self.firing {
            if firing.0 == id {
                firing.1 = true;
            }
        }
    }

    /// When the next timer is due (ms): a driver with timers of its own wakes then.
    pub fn next_due(&self) -> Option<f64> {
        self.timers.iter().map(|timer| timer.at).reduce(f64::min)
    }

    /// Fires what is due up to `now` (each at its own time), then the clock reads `now`.
    pub fn advance(&mut self, now: f64) {
        while let Some(k) = self.due(now) {
            let at = self.timers[k].at;
            self.fire_timer(k, at);
        }
        self.now = self.now.max(now);
    }

    /// For a driver with a browser's timers, each its own task: the earliest timer due by `now` fires reading `now`
    /// (an interval goes on from then). False: none due.
    pub fn fire_next_due(&mut self, now: f64) -> bool {
        let due = self.due(now);
        self.clock_to(now);
        let Some(k) = due else { return false };
        self.fire_timer(k, now);
        true
    }

    /// The clock reads `now` (a timer due by then waits for its own turn).
    pub fn clock_to(&mut self, now: f64) {
        self.now = self.now.max(now);
    }

    fn due(&self, now: f64) -> Option<usize> {
        self.timers
            .iter()
            .enumerate()
            .filter(|(_, timer)| timer.at <= now)
            .min_by(|(_, a), (_, b)| a.at.total_cmp(&b.at).then(a.order.cmp(&b.order)))
            .map(|(k, _)| k)
    }

    /// Timer `k` fires at `at`, an interval set again from then.
    fn fire_timer(&mut self, k: usize, at: f64) {
        let timer = self.timers.remove(k);
        self.now = self.now.max(at);
        self.firing = Some((timer.id, false));
        self.fire(timer.kind.clone());
        let cleared = self.firing.take().is_some_and(|firing| firing.1);
        if let (Some(every), false) = (timer.every, cleared) {
            self.timer_order += 1;
            self.timers.push(Timer {
                at: at + every,
                order: self.timer_order,
                ..timer
            });
        }
        self.run_settled();
    }

    fn fire(&mut self, kind: TimerKind) {
        match kind {
            TimerKind::Connect => self.connect(),
            TimerKind::Tick => self.tick(),
            TimerKind::FlushQueue => self.flush_queue(),
            TimerKind::RequestTimeout(id) => {
                if let Some(k) = self.pending.iter().position(|pending| pending.0 == id) {
                    let (request_id, waiter, _) = self.pending.remove(k);
                    self.settled.push_back(Settled {
                        request_id,
                        waiter,
                        result: Err(error_reply("timeout", "No answer")),
                    });
                }
            }
            TimerKind::FetchRecording => self.fetch_recording(),
        }
    }
}
