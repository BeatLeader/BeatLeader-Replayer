//! The socket client against web/live-socket.js: the same scripted connection and clock, the same sends, events and
//! state after every step (tests/fixtures/js-live.json).

mod common;

use bsr_shell_core::json::{self, Json};
use bsr_shell_live::socket::{Event, LiveSocket, Output};
use common::*;

const URL: &str = "ws://127.0.0.1:3243/stream/player/listen?as=2003";
const START_MS: f64 = 1000.0;
const RANDOM: f64 = 0.25;

fn event_json(e: Event) -> Json {
    let emit = |kind: &str, args: Vec<Json>| {
        let mut entry = vec![Json::str("emit"), Json::str(kind)];
        entry.extend(args);
        Json::Arr(entry)
    };
    match e {
        Event::Open { reconnect } => emit(
            "open",
            vec![obj(vec![("reconnect", Json::Bool(reconnect))])],
        ),
        Event::Close {
            code,
            reason,
            was_open,
            retry,
            in_ms,
        } => emit(
            "close",
            vec![obj(vec![
                ("code", opt_num(code)),
                ("reason", Json::Str(reason)),
                ("wasOpen", Json::Bool(was_open)),
                ("retry", Json::Bool(retry)),
                ("inMs", opt_num(in_ms)),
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
                obj(vec![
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
            vec![obj(vec![
                ("playerId", Json::Str(player_id)),
                ("requested", Json::Str(requested)),
            ])],
        ),
        Event::Refused(e) => emit("refused", vec![e]),
        Event::Error(e) => emit("error", vec![e]),
        Event::Message { kind, msg } => emit(&kind, vec![msg]),
        Event::RecordingBytes(how) => emit("recordingBytes", vec![Json::str(how.as_str())]),
        Event::Menu(bytes) => emit("menu", vec![Json::Str(hex(&bytes))]),
        Event::Reply { request_id, result } => {
            let (how, value) = match result {
                Ok(m) => ("ok", m),
                Err(e) => ("err", e),
            };
            Json::Arr(vec![
                Json::str("reply"),
                Json::Str(request_id),
                Json::str(how),
                value,
            ])
        }
    }
}

fn snap(s: &LiveSocket) -> Json {
    let m = &s.mirror;
    let rec = m.recording.as_ref().map_or(Json::Null, |r| {
        obj(vec![
            ("id", r.id.clone()),
            ("length", Json::Num(r.bytes.len() as f64)),
            ("taken", Json::Num(r.taken as f64)),
            ("finished", Json::Bool(r.finished)),
        ])
    });
    let n = |x: u64| Json::Num(x as f64);
    let st = &s.stats;
    obj(vec![
        ("open", Json::Bool(s.open)),
        ("joined", Json::Bool(s.joined)),
        ("playerId", Json::str(&s.player_id)),
        ("epoch", s.epoch.clone().unwrap_or(Json::Null)),
        ("lastSeq", Json::Num(s.last_seq)),
        ("lastChatSeq", Json::Num(s.last_chat_seq)),
        (
            "refusal",
            s.refusal
                .as_ref()
                .and_then(|r| r.get("code").cloned())
                .unwrap_or(Json::Null),
        ),
        (
            "mirror",
            obj(vec![
                ("rec", rec),
                ("awaiting", Json::Num(f64::from(m.awaiting))),
                ("dump", Json::Bool(m.dump_next)),
                ("generation", Json::Num(f64::from(m.generation))),
            ]),
        ),
        ("offset", Json::Num(s.clock.offset())),
        ("rtt", opt_num(s.clock.best().map(|b| b.rtt))),
        (
            "stats",
            obj(vec![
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
}

struct Harness {
    s: LiveSocket,
    trace: Vec<Json>,
    /// Per connection: the texts sent.
    sent: Vec<Vec<Json>>,
}

impl Harness {
    fn drain(&mut self) {
        for o in self.s.take_outputs() {
            let entry = match o {
                Output::Connect { socket, url } => {
                    self.sent.push(Vec::new());
                    Json::Arr(vec![
                        Json::str("connect"),
                        Json::Num(f64::from(socket)),
                        Json::Str(url),
                    ])
                }
                Output::Send { socket, text } => {
                    self.sent[socket as usize].push(json::parse(&text).unwrap());
                    Json::Arr(vec![
                        Json::str("send"),
                        Json::Num(f64::from(socket)),
                        Json::Str(text),
                    ])
                }
                Output::Close {
                    socket,
                    code,
                    reason,
                } => Json::Arr(vec![
                    Json::str("closeSocket"),
                    Json::Num(f64::from(socket)),
                    Json::Num(f64::from(code)),
                    Json::Str(reason),
                ]),
                Output::Event(e) => event_json(e),
            };
            self.trace.push(entry);
        }
    }

    fn step(&mut self, step: &Json) {
        let socket = step
            .get("socket")
            .map_or(self.sent.len().saturating_sub(1) as u32, |k| num(k) as u32);
        match text(get(step, "op")) {
            "start" => self.s.start(),
            "stop" => self.s.stop(),
            "open" => self.s.opened(socket),
            "json" => {
                let mut fields = vec![("ts".to_owned(), Json::Num(self.s.now()))];
                for (k, v) in get(step, "msg").as_object().unwrap() {
                    json::obj_set(&mut fields, k, v.clone());
                }
                if let Some(action) = step.get("reply").and_then(Json::as_str) {
                    let asked = self.sent[socket as usize]
                        .iter()
                        .rev()
                        .find(|m| m.get("action").and_then(Json::as_str) == Some(action))
                        .unwrap();
                    json::obj_set(&mut fields, "requestId", get(asked, "requestId").clone());
                }
                self.s.text(socket, &Json::Obj(fields).stringify());
            }
            "text" => self.s.text(socket, text(get(step, "text"))),
            "bin" => self.s.binary(socket, &unhex(text(get(step, "hex")))),
            "drop" => self.s.closed(
                socket,
                step.get("code").and_then(Json::as_f64),
                step.get("reason").and_then(Json::as_str).unwrap_or(""),
            ),
            "run" => {
                let now = self.s.now() + num(get(step, "ms"));
                self.s.advance(now);
            }
            "command" => {
                let fields = step
                    .get("fields")
                    .and_then(Json::as_object)
                    .map(|f| f.to_vec())
                    .unwrap_or_default();
                if let Err(e) = self.s.command(text(get(step, "action")), fields) {
                    self.drain();
                    self.trace.push(Json::Arr(vec![
                        Json::str("reply"),
                        Json::Null,
                        Json::str("err"),
                        e,
                    ]));
                }
            }
            "fetchRecording" => self.s.fetch_recording(),
            "ping" => self.s.ping(),
            "take" => {
                self.drain();
                let taken = self.s.mirror.take().map_or(Json::Null, |t| {
                    obj(vec![
                        ("generation", Json::Num(f64::from(t.generation))),
                        ("id", t.id),
                        ("from", Json::Num(t.from as f64)),
                        ("hex", Json::Str(hex(&t.bytes))),
                    ])
                });
                self.trace.push(Json::Arr(vec![Json::str("take"), taken]));
            }
            op => panic!("no op {op}"),
        }
        self.drain();
        self.trace
            .push(Json::Arr(vec![Json::str("snap"), snap(&self.s)]));
    }
}

#[test]
fn the_socket_client_as_the_page() {
    let fx = fixture();
    let cases = arr(get(&fx, "socket"));
    assert!(cases.len() >= 5);
    for c in cases {
        let name = text(get(c, "name"));
        let mut h = Harness {
            s: LiveSocket::new(
                URL,
                text(get(c, "playerId")),
                true,
                START_MS,
                Box::new(|| RANDOM),
            ),
            trace: Vec::new(),
            sent: Vec::new(),
        };
        let want = arr(get(c, "trace"));
        for step in arr(get(c, "steps")) {
            let at = h.trace.len();
            h.step(step);
            for (k, got) in h.trace.iter().enumerate().skip(at) {
                let w = want.get(k).unwrap_or(&Json::Null);
                same(
                    got,
                    w,
                    &format!("{name}: entry {k} after {}", step.stringify()),
                );
            }
        }
        assert_eq!(h.trace.len(), want.len(), "{name}: entries");
    }
}
