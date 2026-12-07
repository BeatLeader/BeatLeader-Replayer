//! The socket client's decisions (web/live-socket.js) for a page that owns the WebSocket and the timers: it hands in
//! what the connection brings with the clock, and does what the outputs say.

use std::cell::RefCell;

use bsr_shell_core::json::Json;
use bsr_shell_live::socket::{Event, LiveSocket, Output};
use wasm_bindgen::prelude::*;

use crate::protocol::{clock_best, mirror_state, take_out};
use crate::{object, optional_number, parse, text};

thread_local! {
    /// Each socket's random source (0..1 for the reconnect jitter), by slot.
    static RANDOMS: RefCell<Vec<Option<js_sys::Function>>> = const { RefCell::new(Vec::new()) };
}

fn random_of(slot: usize) -> f64 {
    let f = RANDOMS.with_borrow(|r| r.get(slot).cloned().flatten());
    f.and_then(|f| f.call0(&JsValue::NULL).ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
}

#[wasm_bindgen]
pub struct LiveSocketCore {
    s: LiveSocket,
    slot: usize,
}

fn event_json(e: Event) -> Json {
    let emit = |name: &str, mut args: Vec<Json>| {
        let mut entry = vec![text("event"), text(name)];
        entry.append(&mut args);
        Json::Arr(entry)
    };
    match e {
        Event::Open { reconnect } => {
            emit("open", vec![object([("reconnect", Json::Bool(reconnect))])])
        }
        Event::Close {
            code,
            reason,
            was_open,
            retry,
            in_ms,
        } => emit(
            "close",
            vec![object([
                ("code", optional_number(code)),
                ("reason", Json::Str(reason)),
                ("wasOpen", Json::Bool(was_open)),
                ("retry", Json::Bool(retry)),
                ("inMs", optional_number(in_ms)),
            ])],
        ),
        Event::State {
            msg,
            reconnect,
            fresh,
        } => emit(
            "state",
            vec![
                msg,
                object([
                    ("reconnect", Json::Bool(reconnect)),
                    ("fresh", Json::Bool(fresh)),
                ]),
            ],
        ),
        Event::Resolved {
            player_id,
            requested,
        } => emit(
            "resolved",
            vec![object([
                ("playerId", Json::Str(player_id)),
                ("requested", Json::Str(requested)),
            ])],
        ),
        Event::Refused(e) => emit("refused", vec![e]),
        Event::Error(e) => emit("error", vec![e]),
        Event::Message { kind, msg } => emit(&kind, vec![msg]),
        Event::RecordingBytes(how) => emit("recordingBytes", vec![text(how)]),
        // the bytes are the message just handed in
        Event::Menu(_) => emit("menu", Vec::new()),
        Event::Reply { request_id, result } => {
            let (ok, value) = match result {
                Ok(m) => (true, m),
                Err(e) => (false, e),
            };
            Json::Arr(vec![
                text("reply"),
                Json::Str(request_id),
                Json::Bool(ok),
                value,
            ])
        }
    }
}

#[wasm_bindgen]
impl LiveSocketCore {
    /// `now`: the clock (ms); `random`: 0..1 for the reconnect jitter.
    #[wasm_bindgen(constructor)]
    pub fn new(
        url: &str,
        player_id: &str,
        stream: bool,
        now: f64,
        random: js_sys::Function,
    ) -> LiveSocketCore {
        let slot = RANDOMS.with_borrow_mut(|r| {
            let slot = r.iter().position(Option::is_none).unwrap_or(r.len());
            if slot == r.len() {
                r.push(None);
            }
            r[slot] = Some(random);
            slot
        });
        let mut s = LiveSocket::new(
            url,
            player_id,
            stream,
            now,
            Box::new(move || random_of(slot)),
        );
        // the page's state handlers send their commands before the join's getReplay
        s.defer_state_fetch();
        LiveSocketCore { s, slot }
    }

    /// Fires the earliest timer due by `now` (one a page's timer task, as the JS client's own timers); false: none.
    pub fn advance(&mut self, now: f64) -> bool {
        self.s.fire_next_due(now)
    }

    /// When the next timer is due (ms).
    pub fn next_due(&self) -> Option<f64> {
        self.s.next_due()
    }

    fn clock(&mut self, now: f64) {
        self.s.clock_to(now);
    }

    pub fn start(&mut self, now: f64) {
        self.clock(now);
        self.s.start();
    }

    pub fn stop(&mut self, now: f64) {
        self.clock(now);
        self.s.stop();
    }

    pub fn opened(&mut self, socket: u32, now: f64) {
        self.clock(now);
        self.s.opened(socket);
    }

    pub fn text(&mut self, socket: u32, message: &str, now: f64) {
        self.clock(now);
        self.s.text(socket, message);
    }

    pub fn binary(&mut self, socket: u32, bytes: &[u8], now: f64) {
        self.clock(now);
        self.s.binary(socket, bytes);
    }

    /// `code` undefined: no close frame.
    pub fn closed(&mut self, socket: u32, code: Option<f64>, reason: &str, now: f64) {
        self.clock(now);
        self.s.closed(socket, code, reason);
    }

    /// A channel command: `{id}` (its reply comes as a "reply" output), or `{error}` when not joined.
    pub fn command(&mut self, action: &str, fields: &str, now: f64) -> String {
        self.clock(now);
        let fields = match parse(fields) {
            Json::Obj(f) => f,
            _ => Vec::new(),
        };
        match self.s.command(action, fields) {
            Ok(id) => object([("id", Json::Str(id))]),
            Err(e) => object([("error", e)]),
        }
        .stringify()
    }

    /// The `state` event went through the page's handlers.
    pub fn state_handled(&mut self) {
        self.s.state_handled();
    }

    pub fn fetch_recording(&mut self, now: f64) {
        self.clock(now);
        self.s.fetch_recording();
    }

    pub fn ping(&mut self, now: f64) {
        self.clock(now);
        self.s.ping();
    }

    /// What to do, in order: ["connect", socket, url], ["send", socket, text], ["close", socket, code, reason],
    /// ["event", name, ...args], ["reply", requestId, ok, message].
    pub fn take_outputs(&mut self) -> String {
        let outputs = self.s.take_outputs().into_iter().map(|o| match o {
            Output::Connect { socket, url } => Json::Arr(vec![
                text("connect"),
                Json::Num(f64::from(socket)),
                Json::Str(url),
            ]),
            Output::Send { socket, text: t } => Json::Arr(vec![
                text("send"),
                Json::Num(f64::from(socket)),
                Json::Str(t),
            ]),
            Output::Close {
                socket,
                code,
                reason,
            } => Json::Arr(vec![
                text("close"),
                Json::Num(f64::from(socket)),
                Json::Num(f64::from(code)),
                Json::Str(reason),
            ]),
            Output::Event(e) => event_json(e),
        });
        Json::Arr(outputs.collect()).stringify()
    }

    /// ms to add to the clock for the server's.
    pub fn offset(&self) -> f64 {
        self.s.clock.offset()
    }

    /// The client as the page's debug info reads it.
    pub fn state(&self) -> String {
        let s = &self.s;
        let st = &s.stats;
        let n = |x: u64| Json::Num(x as f64);
        object([
            ("open", Json::Bool(s.open)),
            ("joined", Json::Bool(s.joined)),
            ("playerId", Json::str(&s.player_id)),
            ("epoch", s.epoch.clone().unwrap_or(Json::Null)),
            ("state", s.state.clone().unwrap_or(Json::Null)),
            ("lastSeq", Json::Num(s.last_seq)),
            ("lastChatSeq", Json::Num(s.last_chat_seq)),
            ("refusal", s.refusal.clone().unwrap_or(Json::Null)),
            ("mirror", mirror_state(&s.mirror)),
            ("offset", Json::Num(s.clock.offset())),
            ("best", clock_best(&s.clock)),
            (
                "stats",
                object([
                    ("binary", n(st.binary)),
                    ("recordingBytes", n(st.recording_bytes)),
                    ("menuMessages", n(st.menu_messages)),
                    ("dumps", n(st.dumps)),
                    ("resumes", n(st.resumes)),
                    ("reconnects", n(st.reconnects)),
                    ("droppedBeforeHeader", n(st.dropped_before_header)),
                ]),
            ),
            ("queue", Json::Num(s.queued() as f64)),
            ("pending", Json::Num(s.pending_requests() as f64)),
        ])
        .stringify()
    }

    /// The recording bytes not taken yet: [generation, id (JSON), from, bytes], or undefined.
    pub fn mirror_take(&mut self) -> Option<js_sys::Array> {
        take_out(&mut self.s.mirror)
    }

    /// A new load of the same recording takes it from its start.
    pub fn mirror_rewind(&mut self) {
        self.s.mirror.rewind();
    }

    pub fn mirror_all(&self) -> Vec<u8> {
        self.s.mirror.all().to_vec()
    }
}

impl Drop for LiveSocketCore {
    fn drop(&mut self) {
        RANDOMS.with_borrow_mut(|r| r[self.slot] = None);
    }
}
