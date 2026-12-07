//! The client of a channel's viewer endpoint (protocol v2); the caller drives the socket by its [`Output`]s.

mod events;
mod messages;
mod requests;
mod timers;

use std::collections::VecDeque;

use bsr_shell_core::json::Json;

pub use events::{Event, Output, RecordingBytes, SocketStats};

use crate::clock::{backoff_ms, ClockOffset, CommandBudget};
use crate::mirror::{BinaryUse, RecordingMirror};
use crate::sections::SectionType;
use requests::{Settled, Waiter};
use timers::{Timer, TimerKind};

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

fn error_reply(code: &str, text: &str) -> Json {
    Json::Obj(vec![
        ("code".to_owned(), Json::str(code)),
        ("error".to_owned(), Json::str(text)),
    ])
}

fn code_of(reply: &Json) -> Option<&str> {
    reply.get("code").and_then(Json::as_str)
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

    /// For a driver whose `state` handlers send commands synchronously, before the join's getReplay: the fetch a join
    /// makes waits until [`LiveSocket::state_handled`].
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
        self.reject_all(error_reply("closed", "The page left the stream"));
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
        self.emit(Event::RecordingBytes(RecordingBytes::Binary(how)));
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
        self.reject_all(error_reply("closed", "The connection closed"));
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
}
