use std::cell::RefCell;

use bsr_shell_core::json::Json;
use bsr_shell_live::socket::{Event, LiveSocket, Output};
use wasm_bindgen::prelude::*;

use crate::protocol::{clock_best, mirror_state, take_out};
use crate::{object, optional_number, parse, text};

thread_local! {
    static RANDOMS: RefCell<Vec<Option<js_sys::Function>>> = const { RefCell::new(Vec::new()) };
}

fn random_of(slot: usize) -> f64 {
    let random = RANDOMS.with_borrow(|r| r.get(slot).cloned().flatten());
    random
        .and_then(|random| random.call0(&JsValue::NULL).ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
}

#[wasm_bindgen]
pub struct LiveSocketCore {
    socket: LiveSocket,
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
        Event::RecordingBytes(how) => emit("recordingBytes", vec![text(how.as_str())]),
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
        let mut socket = LiveSocket::new(
            url,
            player_id,
            stream,
            now,
            Box::new(move || random_of(slot)),
        );
        // the page's state handlers send their commands before the join's getReplay
        socket.defer_state_fetch();
        LiveSocketCore { socket, slot }
    }

    /// Fires the earliest timer due by `now`, one per call as the JS client's own timers.
    pub fn advance(&mut self, now: f64) -> bool {
        self.socket.fire_next_due(now)
    }

    pub fn next_due(&self) -> Option<f64> {
        self.socket.next_due()
    }

    fn clock(&mut self, now: f64) {
        self.socket.clock_to(now);
    }

    pub fn start(&mut self, now: f64) {
        self.clock(now);
        self.socket.start();
    }

    pub fn stop(&mut self, now: f64) {
        self.clock(now);
        self.socket.stop();
    }

    pub fn opened(&mut self, socket: u32, now: f64) {
        self.clock(now);
        self.socket.opened(socket);
    }

    pub fn text(&mut self, socket: u32, message: &str, now: f64) {
        self.clock(now);
        self.socket.text(socket, message);
    }

    pub fn binary(&mut self, socket: u32, bytes: &[u8], now: f64) {
        self.clock(now);
        self.socket.binary(socket, bytes);
    }

    pub fn closed(&mut self, socket: u32, code: Option<f64>, reason: &str, now: f64) {
        self.clock(now);
        self.socket.closed(socket, code, reason);
    }

    pub fn command(&mut self, action: &str, fields: &str, now: f64) -> String {
        self.clock(now);
        let fields = match parse(fields) {
            Json::Obj(f) => f,
            _ => Vec::new(),
        };
        match self.socket.command(action, fields) {
            Ok(id) => object([("id", Json::Str(id))]),
            Err(e) => object([("error", e)]),
        }
        .stringify()
    }

    pub fn state_handled(&mut self) {
        self.socket.state_handled();
    }

    pub fn fetch_recording(&mut self, now: f64) {
        self.clock(now);
        self.socket.fetch_recording();
    }

    pub fn ping(&mut self, now: f64) {
        self.clock(now);
        self.socket.ping();
    }

    /// What to do, in order: ["connect", socket, url], ["send", socket, text], ["close", socket, code, reason],
    /// ["event", name, ...args], ["reply", requestId, ok, message].
    pub fn take_outputs(&mut self) -> String {
        let outputs = self.socket.take_outputs().into_iter().map(|o| match o {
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

    pub fn offset(&self) -> f64 {
        self.socket.clock.offset()
    }

    pub fn state(&self) -> String {
        let socket = &self.socket;
        let stats = &socket.stats;
        let number = |x: u64| Json::Num(x as f64);
        object([
            ("open", Json::Bool(socket.open)),
            ("joined", Json::Bool(socket.joined)),
            ("playerId", Json::str(&socket.player_id)),
            ("epoch", socket.epoch.clone().unwrap_or(Json::Null)),
            ("state", socket.state.clone().unwrap_or(Json::Null)),
            ("lastSeq", Json::Num(socket.last_seq)),
            ("lastChatSeq", Json::Num(socket.last_chat_seq)),
            ("refusal", socket.refusal.clone().unwrap_or(Json::Null)),
            ("mirror", mirror_state(&socket.mirror)),
            ("offset", Json::Num(socket.clock.offset())),
            ("best", clock_best(&socket.clock)),
            (
                "stats",
                object([
                    ("binary", number(stats.binary)),
                    ("recordingBytes", number(stats.recording_bytes)),
                    ("menuMessages", number(stats.menu_messages)),
                    ("dumps", number(stats.dumps)),
                    ("resumes", number(stats.resumes)),
                    ("reconnects", number(stats.reconnects)),
                    ("droppedBeforeHeader", number(stats.dropped_before_header)),
                ]),
            ),
            ("queue", Json::Num(socket.queued() as f64)),
            ("pending", Json::Num(socket.pending_requests() as f64)),
        ])
        .stringify()
    }

    pub fn mirror_take(&mut self) -> Option<js_sys::Array> {
        take_out(&mut self.socket.mirror)
    }

    pub fn mirror_rewind(&mut self) {
        self.socket.mirror.rewind();
    }

    pub fn mirror_all(&self) -> Vec<u8> {
        self.socket.mirror.all().to_vec()
    }
}

impl Drop for LiveSocketCore {
    fn drop(&mut self) {
        RANDOMS.with_borrow_mut(|r| r[self.slot] = None);
    }
}
