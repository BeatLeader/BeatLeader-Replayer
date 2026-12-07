//! The client's requests (join, ping, getReplay, commands) within the command budget, and how they settle.

use bsr_shell_core::json::{self, Json};

use super::timers::TimerKind;
use super::{code_of, error_reply, Event, LiveSocket, Output, RecordingBytes, REQUEST_TIMEOUT_MS};
use crate::js::present;
use crate::mirror::ResumeRequest;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Waiter {
    Join,
    Ping { sent: f64 },
    Replay,
    Command,
}

/// A reply's settlement, handled after the message that brought it (a promise's callback).
pub(super) struct Settled {
    pub(super) request_id: String,
    pub(super) waiter: Waiter,
    pub(super) result: Result<Json, Json>,
}

impl LiveSocket {
    pub fn ping(&mut self) {
        self.ping_now();
        self.run_settled();
    }

    pub(super) fn ping_now(&mut self) {
        let sent = self.now;
        self.last_ping_at = Some(sent);
        self.send(
            vec![("action".to_owned(), Json::str("ping"))],
            "ping",
            Waiter::Ping { sent },
        );
    }

    /// getReplay from what the mirror holds (or whole); a rate limit waits its retryAfter.
    pub fn fetch_recording(&mut self) {
        if !self.joined {
            return;
        }
        let mut fields = vec![("action".to_owned(), Json::str("getReplay"))];
        match self.mirror.resume_request() {
            ResumeRequest::From {
                recording_id,
                from_offset,
            } => {
                self.stats.resumes += 1;
                fields.push(("recordingId".to_owned(), recording_id));
                fields.push(("fromOffset".to_owned(), Json::Num(from_offset as f64)));
            }
            ResumeRequest::Whole => self.stats.dumps += 1,
        }
        self.send(fields, "replay", Waiter::Replay);
    }

    fn replay_settled(&mut self, result: Result<Json, Json>) {
        match result {
            Ok(msg) => {
                if present(Some(&msg), "length").is_none() {
                    self.emit(Event::RecordingBytes(RecordingBytes::Header));
                }
            }
            Err(error) => {
                self.mirror.awaiting = self.mirror.awaiting.saturating_sub(1);
                if code_of(&error) == Some("rate_limited") && self.joined {
                    let after = present(Some(&error), "retryAfter")
                        .and_then(Json::as_f64)
                        .unwrap_or(2.0)
                        .max(1.0);
                    self.set_timer(after * 1000.0, None, TimerKind::FetchRecording);
                } else if code_of(&error) != Some("closed") {
                    self.emit(Event::Error(error));
                }
            }
        }
    }

    pub(super) fn run_settled(&mut self) {
        while let Some(settled) = self.settled.pop_front() {
            match settled.waiter {
                Waiter::Join => {
                    if let Err(error) = settled.result {
                        self.join_failed(error);
                    }
                }
                Waiter::Ping { sent } => {
                    if let Ok(msg) = &settled.result {
                        if let Some(ts) = msg.get("ts").and_then(Json::as_f64) {
                            self.clock.add(sent, self.now, ts);
                        }
                    }
                }
                Waiter::Replay => self.replay_settled(settled.result),
                Waiter::Command => self.emit(Event::Reply {
                    request_id: settled.request_id,
                    result: settled.result,
                }),
            }
        }
    }

    /// `kind` names the requestId; the reply comes back to `waiter`.
    pub(super) fn send(
        &mut self,
        mut fields: Vec<(String, Json)>,
        kind: &str,
        waiter: Waiter,
    ) -> String {
        self.next_request += 1;
        let request_id = format!("{kind}-{}", self.next_request);
        let timer = self.set_timer(
            REQUEST_TIMEOUT_MS,
            None,
            TimerKind::RequestTimeout(request_id.clone()),
        );
        self.pending.push((request_id.clone(), waiter, timer));
        json::obj_set(&mut fields, "requestId", Json::str(&request_id));
        self.queue.push_back(Json::Obj(fields).stringify());
        self.flush_queue();
        request_id
    }

    pub(super) fn flush_queue(&mut self) {
        self.clear_timer(self.queue_timer);
        while !self.queue.is_empty() && self.open {
            let wait = self.budget.wait(self.now);
            if wait > 0.0 {
                self.queue_timer = Some(self.set_timer(wait, None, TimerKind::FlushQueue));
                return;
            }
            self.budget.spend(self.now);
            let (Some(text), Some(socket)) = (self.queue.pop_front(), self.socket) else {
                return;
            };
            self.outputs.push(Output::Send { socket, text });
        }
    }

    /// A channel command (chat history, channel info, ...) once joined: its requestId, the reply an [`Event::Reply`].
    pub fn command(&mut self, action: &str, fields: Vec<(String, Json)>) -> Result<String, Json> {
        if !self.joined {
            return Err(error_reply("not_joined", "Not connected to the stream"));
        }
        let mut all = vec![("action".to_owned(), Json::str(action))];
        for (key, value) in fields {
            json::obj_set(&mut all, &key, value);
        }
        // the requestId names the action sent (a field may name another)
        let kind = json::obj_get(&all, "action").map_or_else(String::new, Json::to_js_string);
        let id = self.send(all, &kind, Waiter::Command);
        self.run_settled();
        Ok(id)
    }

    pub(super) fn reject_all(&mut self, error: Json) {
        for (request_id, waiter, timer) in std::mem::take(&mut self.pending) {
            self.clear_timer(Some(timer));
            self.settled.push_back(Settled {
                request_id,
                waiter,
                result: Err(error.clone()),
            });
        }
        self.queue.clear();
    }
}
