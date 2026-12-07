//! The client of BeatLeader's live streaming server, protocol v2 (BeatLeader-Replay-Sockets PROTOCOL.md): one connection
//! to a channel's viewer endpoint, without the socket itself. The driver connects, sends and closes as the outputs say,
//! hands in what the connection brings and moves the clock (ms) with `advance`. A changed `state.epoch` means the
//! server restarted (seq from 0, the chat history gone, the recording copy dropped). Pings every 15 s give the server's
//! clock and a heartbeat (25 s without a message: reconnect). Commands carry a requestId; their replies come back as
//! [`Event::Reply`]. Server messages come out by `type`; binary ones as [`Event::Menu`] or [`Event::RecordingBytes`].

use std::collections::VecDeque;

use bsr_shell_core::json::{self, Json};

use crate::clock::{backoff_ms, ClockOffset, CommandBudget};
use crate::mirror::{BinaryUse, RecordingMirror, ResumeRequest};
use crate::sections::SectionType;

const PING_MS: f64 = 15000.0;
const TICK_MS: f64 = PING_MS / 3.0;
const DEAD_MS: f64 = 25000.0;
const REQUEST_TIMEOUT_MS: f64 = 20000.0;
const CLOSE_NORMAL: u16 = 1000;
const CLOSE_SILENT: u16 = 4000;

/// The server's rule for a join's playerId.
fn is_player_id(text: &str) -> bool {
    (1..=32).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn error(code: &str, text: &str) -> Json {
    Json::Obj(vec![
        ("code".to_owned(), Json::str(code)),
        ("error".to_owned(), Json::str(text)),
    ])
}

fn code_of(e: &Json) -> Option<&str> {
    e.get("code").and_then(Json::as_str)
}

/// A JSON value that JavaScript reads as present (not null, undefined, false, 0, "").
fn present(value: Option<&Json>) -> Option<&Json> {
    value.filter(|v| v.truthy())
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Open {
        reconnect: bool,
    },
    Close {
        code: Option<f64>,
        reason: String,
        was_open: bool,
        retry: bool,
        in_ms: Option<f64>,
    },
    /// The join's state; `fresh`: another server epoch.
    State {
        msg: Json,
        reconnect: bool,
        fresh: bool,
    },
    /// The join named an alias or a linked id: the server's main id from now on.
    Resolved {
        player_id: String,
        requested: String,
    },
    /// A refused join (forbidden, bad_request): no reconnect.
    Refused(Json),
    Error(Json),
    /// Every server message with a `type` but `state`.
    Message {
        kind: String,
        msg: Json,
    },
    /// The recording copy grew: "header", "dump", "pending" or "live".
    RecordingBytes(&'static str),
    Menu(Vec<u8>),
    Reply {
        request_id: String,
        result: Result<Json, Json>,
    },
}

/// What the driver does, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Connect {
        socket: u32,
        url: String,
    },
    Send {
        socket: u32,
        text: String,
    },
    Close {
        socket: u32,
        code: u16,
        reason: String,
    },
    Event(Event),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SocketStats {
    pub binary: u64,
    pub recording_bytes: u64,
    pub menu_messages: u64,
    pub dumps: u64,
    pub resumes: u64,
    pub reconnects: u64,
    pub dropped_before_header: u64,
}

#[derive(Clone, Debug, PartialEq)]
enum Waiter {
    Join,
    Ping { sent: f64 },
    Replay,
    Command,
}

#[derive(Clone, Debug, PartialEq)]
enum TimerKind {
    Connect,
    Tick,
    FlushQueue,
    RequestTimeout(String),
    FetchRecording,
}

struct Timer {
    id: u64,
    at: f64,
    /// Ties fire in the order they were set.
    order: u64,
    every: Option<f64>,
    kind: TimerKind,
}

/// A reply's settlement, handled after the message that brought it (a promise's callback).
struct Settled {
    request_id: String,
    waiter: Waiter,
    result: Result<Json, Json>,
}

pub struct LiveSocket {
    url: String,
    pub player_id: String,
    stream: bool,
    random: Box<dyn FnMut() -> f64 + Send>,
    pub mirror: RecordingMirror,
    pub clock: ClockOffset,
    budget: CommandBudget,
    queue: VecDeque<String>,
    /// In the order sent: (requestId, waiter, its timeout).
    pending: Vec<(String, Waiter, u64)>,
    next_request: u64,
    socket: Option<u32>,
    sockets: u32,
    pub open: bool,
    pub joined: bool,
    stopped: bool,
    /// A refused join: no reconnect.
    pub refusal: Option<Json>,
    attempt: u32,
    pub epoch: Option<Json>,
    pub state: Option<Json>,
    pub last_seq: f64,
    /// chatHistory's afterSeq after a reconnect.
    pub last_chat_seq: f64,
    connects: u32,
    last_message_at: f64,
    last_ping_at: Option<f64>,
    timers: Vec<Timer>,
    timer_ids: u64,
    timer_order: u64,
    /// The timer that fires now, and whether it was cleared meanwhile (an interval is not set again then).
    firing: Option<(u64, bool)>,
    connect_timer: Option<u64>,
    tick_timer: Option<u64>,
    queue_timer: Option<u64>,
    now: f64,
    settled: VecDeque<Settled>,
    outputs: Vec<Output>,
    pub stats: SocketStats,
    /// The join's recording fetch waits for [`LiveSocket::state_handled`].
    defer_state_fetch: bool,
    state_fetch: bool,
}

impl LiveSocket {
    /// `now`: the clock (ms) at the start; `random`: 0..1 for the reconnect jitter.
    pub fn new(
        url: &str,
        player_id: &str,
        stream: bool,
        now: f64,
        random: Box<dyn FnMut() -> f64 + Send>,
    ) -> LiveSocket {
        LiveSocket {
            url: url.to_owned(),
            player_id: player_id.to_owned(),
            stream,
            random,
            mirror: RecordingMirror::default(),
            clock: ClockOffset::default(),
            budget: CommandBudget::default(),
            queue: VecDeque::new(),
            pending: Vec::new(),
            next_request: 0,
            socket: None,
            sockets: 0,
            open: false,
            joined: false,
            stopped: false,
            refusal: None,
            attempt: 0,
            epoch: None,
            state: None,
            last_seq: 0.0,
            last_chat_seq: 0.0,
            connects: 0,
            last_message_at: 0.0,
            last_ping_at: None,
            timers: Vec::new(),
            timer_ids: 0,
            timer_order: 0,
            firing: None,
            connect_timer: None,
            tick_timer: None,
            queue_timer: None,
            now,
            settled: VecDeque::new(),
            outputs: Vec::new(),
            stats: SocketStats::default(),
            defer_state_fetch: false,
            state_fetch: false,
        }
    }

    /// For a driver whose `state` handlers send commands as the page's do (synchronously, before the join's
    /// getReplay): the fetch a join makes waits until [`LiveSocket::state_handled`].
    pub fn defer_state_fetch(&mut self) {
        self.defer_state_fetch = true;
    }

    /// The `state` event went through its handlers: the join's getReplay goes now.
    pub fn state_handled(&mut self) {
        if std::mem::take(&mut self.state_fetch) {
            self.fetch_recording();
            self.run_settled();
        }
    }

    pub fn take_outputs(&mut self) -> Vec<Output> {
        std::mem::take(&mut self.outputs)
    }

    pub fn now(&self) -> f64 {
        self.now
    }

    /// The server's clock (ms).
    pub fn server_now(&self) -> f64 {
        self.now + self.clock.offset()
    }

    pub fn pending_requests(&self) -> usize {
        self.pending.len()
    }

    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    fn emit(&mut self, event: Event) {
        self.outputs.push(Output::Event(event));
    }

    fn set_timer(&mut self, ms: f64, every: Option<f64>, kind: TimerKind) -> u64 {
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

    fn clear_timer(&mut self, id: Option<u64>) {
        let Some(id) = id else { return };
        self.timers.retain(|t| t.id != id);
        if let Some(firing) = &mut self.firing {
            if firing.0 == id {
                firing.1 = true;
            }
        }
    }

    /// When the next timer is due (ms): a driver with timers of its own wakes then.
    pub fn next_due(&self) -> Option<f64> {
        self.timers.iter().map(|t| t.at).reduce(f64::min)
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
            .filter(|(_, t)| t.at <= now)
            .min_by(|(_, a), (_, b)| a.at.total_cmp(&b.at).then(a.order.cmp(&b.order)))
            .map(|(k, _)| k)
    }

    /// Timer `k` fires at `at`, an interval set again from then.
    fn fire_timer(&mut self, k: usize, at: f64) {
        let timer = self.timers.remove(k);
        self.now = self.now.max(at);
        self.firing = Some((timer.id, false));
        self.fire(timer.kind.clone());
        let cleared = self.firing.take().is_some_and(|f| f.1);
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
                if let Some(k) = self.pending.iter().position(|p| p.0 == id) {
                    let (request_id, waiter, _) = self.pending.remove(k);
                    self.settled.push_back(Settled {
                        request_id,
                        waiter,
                        result: Err(error("timeout", "No answer")),
                    });
                }
            }
            TimerKind::FetchRecording => self.fetch_recording(),
        }
    }

    pub fn start(&mut self) {
        self.stopped = false;
        self.connect();
        self.run_settled();
    }

    /// For good: nothing retried, the pending requests rejected.
    pub fn stop(&mut self) {
        self.stopped = true;
        self.clear_timer(self.connect_timer);
        self.clear_timer(self.queue_timer);
        self.clear_timer(self.tick_timer);
        self.reject_all(error("closed", "The page left the stream"));
        if let Some(socket) = self.socket {
            self.outputs.push(Output::Close {
                socket,
                code: CLOSE_NORMAL,
                reason: "leave".into(),
            });
        }
        self.socket = None;
        self.open = false;
        self.joined = false;
        self.run_settled();
    }

    fn connect(&mut self) {
        if self.stopped || self.refusal.is_some() {
            return;
        }
        self.connects += 1;
        let socket = self.sockets;
        self.sockets += 1;
        self.socket = Some(socket);
        self.outputs.push(Output::Connect {
            socket,
            url: self.url.clone(),
        });
    }

    fn current(&self, socket: u32) -> bool {
        self.socket == Some(socket)
    }

    pub fn opened(&mut self, socket: u32) {
        if !self.current(socket) {
            return;
        }
        self.open = true;
        self.last_message_at = self.now;
        self.emit(Event::Open {
            reconnect: self.connects > 1,
        });
        let fields = vec![
            ("action".to_owned(), Json::str("join")),
            ("playerId".to_owned(), Json::str(&self.player_id)),
            ("stream".to_owned(), Json::Bool(self.stream)),
        ];
        self.send(fields, "join", Waiter::Join);
        self.clear_timer(self.tick_timer);
        self.tick_timer = Some(self.set_timer(TICK_MS, Some(TICK_MS), TimerKind::Tick));
        self.run_settled();
    }

    pub fn text(&mut self, socket: u32, text: &str) {
        if !self.current(socket) {
            return;
        }
        self.last_message_at = self.now;
        self.message(text);
        self.run_settled();
    }

    pub fn binary(&mut self, socket: u32, bytes: &[u8]) {
        if !self.current(socket) {
            return;
        }
        self.last_message_at = self.now;
        self.stats.binary += 1;
        if bytes.first() == Some(&SectionType::Menu.byte()) {
            self.stats.menu_messages += 1;
            self.emit(Event::Menu(bytes.to_vec()));
            return;
        }
        let how = self.mirror.binary(bytes);
        if how == BinaryUse::Dropped {
            return;
        }
        if how == BinaryUse::Pending {
            self.stats.dropped_before_header += 1;
        }
        self.stats.recording_bytes += bytes.len() as u64;
        self.emit(Event::RecordingBytes(how.as_str()));
    }

    /// `code` None: no close frame (a failed connect, a dropped link).
    pub fn closed(&mut self, socket: u32, code: Option<f64>, reason: &str) {
        if !self.current(socket) {
            return;
        }
        self.on_closed(code, reason);
        self.run_settled();
    }

    fn on_closed(&mut self, code: Option<f64>, reason: &str) {
        let was_open = self.open;
        self.open = false;
        self.joined = false;
        self.socket = None;
        self.clear_timer(self.tick_timer);
        self.reject_all(error("closed", "The connection closed"));
        // the mirror stays (a reconnect resumes it); a getReplay never answered is asked again
        self.mirror.awaiting = 0;
        self.mirror.dump_next = false;
        let retry = !self.stopped && self.refusal.is_none();
        let in_ms = retry.then(|| {
            let random = (self.random)();
            let ms = backoff_ms(self.attempt, random);
            self.attempt += 1;
            ms
        });
        self.emit(Event::Close {
            code,
            reason: reason.to_owned(),
            was_open,
            retry,
            in_ms,
        });
        if let Some(ms) = in_ms {
            self.stats.reconnects += 1;
            self.clear_timer(self.connect_timer);
            self.connect_timer = Some(self.set_timer(ms, None, TimerKind::Connect));
        }
    }

    fn tick(&mut self) {
        if !self.open {
            return;
        }
        if self.now - self.last_message_at > DEAD_MS {
            if let Some(socket) = self.socket {
                self.outputs.push(Output::Close {
                    socket,
                    code: CLOSE_SILENT,
                    reason: "no message".into(),
                });
            }
            self.on_closed(
                Some(f64::from(CLOSE_SILENT)),
                &format!("no message for {DEAD_MS} ms"),
            );
            return;
        }
        if self
            .last_ping_at
            .is_none_or(|at| at == 0.0 || self.now - at >= PING_MS)
        {
            self.ping_now();
        }
    }

    pub fn ping(&mut self) {
        self.ping_now();
        self.run_settled();
    }

    fn ping_now(&mut self) {
        let sent = self.now;
        self.last_ping_at = Some(sent);
        self.send(
            vec![("action".to_owned(), Json::str("ping"))],
            "ping",
            Waiter::Ping { sent },
        );
    }

    /// PROTOCOL 1.1: a join's playerId may be an alias or a linked account id; the server answers with the main id
    /// (state.playerId, a refused join's error too), which later joins name.
    fn resolve(&mut self, id: Option<&Json>) {
        let s = match id {
            None | Some(Json::Null) => String::new(),
            Some(v) => v.to_js_string(),
        };
        if !is_player_id(&s) || s == self.player_id {
            return;
        }
        let requested = std::mem::replace(&mut self.player_id, s.clone());
        self.emit(Event::Resolved {
            player_id: s,
            requested,
        });
    }

    fn joined_state(&mut self, msg: Json) {
        self.resolve(msg.get("playerId"));
        let epoch = msg.get("epoch");
        let fresh = matches!((&self.epoch, epoch), (Some(held), Some(e)) if held != e);
        let reconnect = self.connects > 1;
        if let Some(e) = epoch {
            self.epoch = (*e != Json::Null).then(|| e.clone());
        }
        if fresh {
            self.last_seq = 0.0;
            self.last_chat_seq = 0.0;
        }
        self.attempt = 0;
        self.joined = true;
        self.state = Some(msg.clone());
        if let Some(seq) = msg.get("seq").and_then(Json::as_f64) {
            self.last_seq = self.last_seq.max(seq);
        }
        let channel = present(msg.get("channel"));
        let recording = channel.and_then(|c| present(c.get("recording")));
        self.mirror.joined(recording, fresh);
        let in_map = channel
            .and_then(|c| c.get("activity"))
            .and_then(Json::as_str)
            == Some("map");
        let fetch = recording.is_some()
            && (in_map
                || self
                    .mirror
                    .rec
                    .as_ref()
                    .is_some_and(|r| !r.bytes.is_empty()));
        self.emit(Event::State {
            msg,
            reconnect,
            fresh,
        });
        // while a map plays, or resuming what we hold
        if fetch && self.defer_state_fetch {
            self.state_fetch = true;
        } else if fetch {
            self.fetch_recording();
        }
    }

    fn join_failed(&mut self, e: Json) {
        if matches!(code_of(&e), Some("forbidden" | "bad_request")) {
            self.resolve(e.get("playerId"));
            self.refusal = Some(e.clone());
            self.emit(Event::Refused(e));
            if let Some(socket) = self.socket {
                self.outputs.push(Output::Close {
                    socket,
                    code: CLOSE_NORMAL,
                    reason: "refused".into(),
                });
            }
            return;
        }
        if code_of(&e) == Some("closed") {
            return;
        }
        self.emit(Event::Error(e));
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
                if present(msg.get("length")).is_none() {
                    self.emit(Event::RecordingBytes("header"));
                }
            }
            Err(e) => {
                self.mirror.awaiting = self.mirror.awaiting.saturating_sub(1);
                if code_of(&e) == Some("rate_limited") && self.joined {
                    let after = present(e.get("retryAfter"))
                        .and_then(Json::as_f64)
                        .unwrap_or(2.0)
                        .max(1.0);
                    self.set_timer(after * 1000.0, None, TimerKind::FetchRecording);
                } else if code_of(&e) != Some("closed") {
                    self.emit(Event::Error(e));
                }
            }
        }
    }

    fn run_settled(&mut self) {
        while let Some(s) = self.settled.pop_front() {
            match s.waiter {
                Waiter::Join => {
                    if let Err(e) = s.result {
                        self.join_failed(e);
                    }
                }
                Waiter::Ping { sent } => {
                    if let Ok(msg) = &s.result {
                        if let Some(ts) = msg.get("ts").and_then(Json::as_f64) {
                            self.clock.add(sent, self.now, ts);
                        }
                    }
                }
                Waiter::Replay => self.replay_settled(s.result),
                Waiter::Command => self.emit(Event::Reply {
                    request_id: s.request_id,
                    result: s.result,
                }),
            }
        }
    }

    fn message(&mut self, text: &str) {
        let Ok(msg) = json::parse(text) else { return };
        if !matches!(msg, Json::Obj(_)) {
            return;
        }
        let kind = msg.get("type").and_then(Json::as_str).map(str::to_owned);
        let kind = kind.as_deref();
        if let Some(seq) = msg.get("seq").and_then(Json::as_f64) {
            if kind != Some("state") {
                self.last_seq = self.last_seq.max(seq);
            }
        }
        if kind == Some("chat") {
            let seq = present(msg.get("message"))
                .and_then(|m| m.get("seq"))
                .and_then(Json::as_f64);
            if let Some(seq) = seq {
                self.last_chat_seq = self.last_chat_seq.max(seq);
            }
        }
        if kind == Some("recording") {
            let recording = present(msg.get("recording"));
            match msg.get("event").and_then(Json::as_str) {
                Some("started") => self.mirror.started(recording),
                Some("ended") => self.mirror.ended(recording),
                _ => {}
            }
        }
        if kind == Some("replay") {
            self.mirror.header(&msg);
        }
        let request_id = msg.get("requestId").and_then(Json::as_str);
        let waiting = request_id
            .and_then(|id| self.pending.iter().position(|p| p.0 == id))
            .map(|k| self.pending.remove(k));
        let waited = waiting.is_some();
        if let Some((request_id, waiter, timer)) = waiting {
            self.clear_timer(Some(timer));
            let result = if kind == Some("error") {
                Err(msg.clone())
            } else {
                Ok(msg.clone())
            };
            self.settled.push_back(Settled {
                request_id,
                waiter,
                result,
            });
        }
        if kind == Some("state") {
            self.joined_state(msg);
            return;
        }
        if kind == Some("error") && !waited {
            self.emit(Event::Error(msg.clone()));
        }
        if let Some(kind) = kind.filter(|k| !k.is_empty()) {
            self.emit(Event::Message {
                kind: kind.to_owned(),
                msg,
            });
        }
    }

    /// `kind` names the requestId; the reply comes back to `waiter`.
    fn send(&mut self, mut fields: Vec<(String, Json)>, kind: &str, waiter: Waiter) -> String {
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

    fn flush_queue(&mut self) {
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
            return Err(error("not_joined", "Not connected to the stream"));
        }
        let mut all = vec![("action".to_owned(), Json::str(action))];
        for (k, v) in fields {
            json::obj_set(&mut all, &k, v);
        }
        // the requestId names the action sent (a field may name another)
        let kind = json::obj_get(&all, "action").map_or_else(String::new, Json::to_js_string);
        let id = self.send(all, &kind, Waiter::Command);
        self.run_settled();
        Ok(id)
    }

    fn reject_all(&mut self, err: Json) {
        for (request_id, waiter, timer) in std::mem::take(&mut self.pending) {
            self.clear_timer(Some(timer));
            self.settled.push_back(Settled {
                request_id,
                waiter,
                result: Err(err.clone()),
            });
        }
        self.queue.clear();
    }
}
