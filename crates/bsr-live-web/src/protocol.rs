//! The protocol's parts without a socket (web/live-protocol.js): the binary sections and the player's calls, the
//! recording copy, the socket URL, reconnect waits, the server's clock, the command budget, the live clock, the menu's
//! stand-in map, the recording's map and the announced next one.

use bsr_shell_core::json::{self, Json};

use bsr_shell_core::number::js_string_to_number;
use bsr_shell_live::channel::{self, LIVE_SOCKET};
use bsr_shell_live::clock::{self, ClockOffset, CommandBudget, LiveClock, StepAction};
use bsr_shell_live::menu::{menu_map as stand_in_map, MENU_DIFFICULTY_FILE};
use bsr_shell_live::mirror::{RecordingMirror, ResumeRequest};
use bsr_shell_live::sections::{
    self as sec, FeedBuffer, MenuBuffer, PlayerCall, ReplayInfo, Section, SectionData, SectionType,
    END_TYPES, FRAME_SIZE,
};
use wasm_bindgen::prelude::*;

use crate::{flag, number_of, object, parse, text, texts};

/// JavaScript's ToNumber of a field; `fallback` when missing (a default parameter).
pub(crate) fn number_or(value: &Json, key: &str, fallback: f64) -> f64 {
    match value.get(key) {
        None => fallback,
        Some(Json::Null) => 0.0,
        Some(Json::Bool(b)) => f64::from(u8::from(*b)),
        Some(Json::Num(n)) => *n,
        Some(Json::Str(s)) => js_string_to_number(s),
        Some(_) => f64::NAN,
    }
}

fn some(value: Json) -> Option<Json> {
    crate::present(value)
}

#[wasm_bindgen]
pub fn protocol_tables() -> String {
    let section = [
        SectionType::Info,
        SectionType::Frames,
        SectionType::Notes,
        SectionType::Walls,
        SectionType::Heights,
        SectionType::Pauses,
        SectionType::End,
        SectionType::Menu,
    ]
    .map(|t| {
        let name = match t {
            SectionType::Info => "info",
            SectionType::Frames => "frames",
            SectionType::Notes => "notes",
            SectionType::Walls => "walls",
            SectionType::Heights => "heights",
            SectionType::Pauses => "pauses",
            SectionType::End => "end",
            SectionType::Menu => "menu",
        };
        (name.to_owned(), Json::Num(f64::from(t.byte())))
    });
    object([
        ("SECTION", Json::Obj(section.to_vec())),
        ("FRAME_SIZE", Json::Num(FRAME_SIZE as f64)),
        ("END_TYPES", texts(&END_TYPES)),
        ("LIVE_SOCKET", text(LIVE_SOCKET)),
        ("MENU_DIFFICULTY_FILE", text(MENU_DIFFICULTY_FILE)),
    ])
    .stringify()
}

/// A float read from the bytes: NaN and the infinities (JSON has none) as their text, the wrapper reads them back.
fn float(x: f32) -> Json {
    let x = f64::from(x);
    if x.is_finite() {
        Json::Num(x)
    } else {
        Json::Str(bsr_shell_core::number::js_number(x))
    }
}

fn info_json(info: &ReplayInfo) -> Json {
    let mut out = info.to_json();
    if let Json::Obj(fields) = &mut out {
        for (key, x) in [
            ("jumpDistance", info.jump_distance),
            ("height", info.height),
            ("startTime", info.start_time),
            ("failTime", info.fail_time),
            ("speed", info.speed),
        ] {
            json::obj_set(fields, key, float(x));
        }
    }
    out
}

/// The page's section object: {type, start, body, ...its fields, end}.
fn section_json(s: &Section) -> Json {
    let mut out = vec![
        ("type".to_owned(), Json::Num(f64::from(s.kind.byte()))),
        ("start".to_owned(), Json::Num(s.start as f64)),
        ("body".to_owned(), Json::Num(s.body() as f64)),
    ];
    let mut put = |k: &str, v: Json| out.push((k.to_owned(), v));
    match &s.data {
        SectionData::Info(info) => put("info", info_json(info)),
        SectionData::End {
            info,
            info_end,
            end_type,
            fail_time,
            should_upload,
        } => {
            put("info", info_json(info));
            put("infoEnd", Json::Num(*info_end as f64));
            put("endType", Json::Num(f64::from(*end_type)));
            put("failTime", float(*fail_time));
            put("shouldUpload", Json::Bool(*should_upload));
        }
        SectionData::Frames {
            count,
            records,
            times,
        } => {
            put("count", Json::Num(f64::from(*count)));
            put("records", Json::Num(*records as f64));
            if let Some((first, last)) = times {
                put("firstTime", float(*first));
                put("lastTime", float(*last));
            }
        }
        SectionData::Events { count, records } => {
            put("count", Json::Num(f64::from(*count)));
            put("records", Json::Num(*records as f64));
        }
    }
    out.push(("end".to_owned(), Json::Num(s.end as f64)));
    Json::Obj(out)
}

/// `{sections, used}`, with `error` at an unknown section type (nothing after it can be read: the sections before it).
#[wasm_bindgen]
pub fn walk_sections(bytes: &[u8], from: u32) -> String {
    let from = from as usize;
    let (walk, error) = match sec::walk_sections(bytes, from) {
        Ok(walk) => (walk, None),
        Err(e) => (
            sec::walk_sections(&bytes[..e.at.max(from).min(bytes.len())], from).unwrap_or(
                sec::Walk {
                    sections: Vec::new(),
                    used: from,
                },
            ),
            Some(e.to_string()),
        ),
    };
    let mut out = vec![
        (
            "sections".to_owned(),
            Json::Arr(walk.sections.iter().map(section_json).collect()),
        ),
        ("used".to_owned(), Json::Num(walk.used as f64)),
    ];
    if let Some(e) = error {
        out.push(("error".to_owned(), Json::Str(e)));
    }
    Json::Obj(out).stringify()
}

/// `{info, end}`, or `{incomplete: true}` when the struct does not end within the bytes.
#[wasm_bindgen]
pub fn read_info(bytes: &[u8], at: u32) -> String {
    match sec::read_info(bytes, at as usize) {
        Ok((info, end)) => object([("info", info_json(&info)), ("end", Json::Num(end as f64))]),
        Err(_) => object([("incomplete", Json::Bool(true))]),
    }
    .stringify()
}

/// A section the page holds (its `info` is not read: the calls take the page's own).
fn section_of(v: &Json) -> Option<Section> {
    let kind = SectionType::from_byte(number_of(v, "type")? as u8)?;
    let at = |k: &str| number_of(v, k).map_or(0, |n| n as usize);
    let count = number_of(v, "count").map_or(0, |n| n as u32);
    let data = match kind {
        SectionType::Info => SectionData::Info(ReplayInfo::default()),
        SectionType::End => SectionData::End {
            info: ReplayInfo::default(),
            info_end: at("infoEnd"),
            end_type: number_of(v, "endType").map_or(0, |n| n as i32),
            fail_time: number_of(v, "failTime").unwrap_or(0.0) as f32,
            should_upload: flag(v, "shouldUpload"),
        },
        SectionType::Frames | SectionType::Menu => SectionData::Frames {
            count,
            records: at("records"),
            times: (count > 0).then(|| {
                let time = |k: &str| number_of(v, k).unwrap_or(0.0) as f32;
                (time("firstTime"), time("lastTime"))
            }),
        },
        _ => SectionData::Events {
            count,
            records: at("records"),
        },
    };
    Some(Section {
        kind,
        start: at("start"),
        end: at("end"),
        data,
    })
}

/// [meta, bytes]: each call's fields and its bytes' range in `bytes` (`at`, `length`).
pub(crate) fn calls_out(calls: Vec<PlayerCall>) -> js_sys::Array {
    let mut all = Vec::new();
    let mut meta = Vec::new();
    for call in calls {
        let at = all.len() as f64;
        let mut range = |bytes: &[u8]| {
            all.extend_from_slice(bytes);
            [
                ("at".to_owned(), Json::Num(at)),
                ("length".to_owned(), Json::Num(bytes.len() as f64)),
            ]
        };
        let mut entry = vec![];
        match &call {
            PlayerCall::Info { bytes, info } => {
                entry.push(("kind".to_owned(), text("info")));
                entry.extend(range(bytes));
                entry.push(("info".to_owned(), info_json(info)));
            }
            PlayerCall::Frames {
                bytes,
                count,
                last_time,
            } => {
                entry.push(("kind".to_owned(), text("frames")));
                entry.extend(range(bytes));
                entry.push(("count".to_owned(), Json::Num(f64::from(*count))));
                entry.push(("lastTime".to_owned(), float(*last_time)));
            }
            PlayerCall::Events { kind, bytes, count } => {
                entry.push(("kind".to_owned(), text("events")));
                entry.push(("type".to_owned(), Json::Num(f64::from(kind.byte()))));
                entry.extend(range(bytes));
                entry.push(("count".to_owned(), Json::Num(f64::from(*count))));
            }
            PlayerCall::End {
                bytes,
                info,
                end_type,
                fail_time,
                should_upload,
            } => {
                entry.push(("kind".to_owned(), text("end")));
                entry.extend(range(bytes));
                entry.push(("info".to_owned(), info_json(info)));
                entry.push(("endType".to_owned(), Json::Num(f64::from(*end_type))));
                entry.push(("failTime".to_owned(), float(*fail_time)));
                entry.push(("shouldUpload".to_owned(), Json::Bool(*should_upload)));
            }
        }
        meta.push(Json::Obj(entry));
    }
    let out = js_sys::Array::new();
    out.push(&JsValue::from_str(&Json::Arr(meta).stringify()));
    out.push(&js_sys::Uint8Array::from(all.as_slice()));
    out
}

/// The player's calls for `sections` (walkSections' list) of `bytes`: [meta, bytes]; an info's or an end's `info` is
/// the section's.
#[wasm_bindgen]
pub fn player_calls(bytes: &[u8], sections: &str) -> js_sys::Array {
    let sections: Vec<Section> = parse(sections)
        .as_array()
        .unwrap_or(&[])
        .iter()
        .filter_map(section_of)
        .collect();
    calls_out(sec::player_calls(bytes, &sections))
}

/// A load's walk of the recording as its bytes come (live.js's LiveFeed without the player).
#[wasm_bindgen]
pub struct LiveFeedBuffer(FeedBuffer);

#[wasm_bindgen]
impl LiveFeedBuffer {
    #[wasm_bindgen(constructor)]
    pub fn new() -> LiveFeedBuffer {
        LiveFeedBuffer(FeedBuffer::default())
    }

    /// [meta, bytes] of the calls for the sections that end within what came (undefined: nothing new); throws for an
    /// unknown section.
    pub fn push(&mut self, bytes: &[u8], from: f64) -> Result<Option<js_sys::Array>, JsError> {
        let calls = self
            .0
            .push(bytes, from.max(0.0) as usize)
            .map_err(|e| JsError::new(&e.to_string()))?;
        Ok(calls.map(calls_out))
    }

    #[wasm_bindgen(getter)]
    pub fn received(&self) -> f64 {
        self.0.received as f64
    }
}

impl Default for LiveFeedBuffer {
    fn default() -> LiveFeedBuffer {
        LiveFeedBuffer::new()
    }
}

/// The menu movement on the menu's own clock (live.js's MenuFeed without the player).
#[wasm_bindgen]
pub struct LiveMenuBuffer(MenuBuffer);

#[wasm_bindgen]
impl LiveMenuBuffer {
    #[wasm_bindgen(constructor)]
    pub fn new() -> LiveMenuBuffer {
        LiveMenuBuffer(MenuBuffer::default())
    }

    /// [restart, frames]: each menu section's records rebased; restart: the streamer's clock went back (a new menu
    /// load from this message). Throws for an unknown section.
    pub fn push(&mut self, bytes: &[u8]) -> Result<js_sys::Array, JsError> {
        let pushed = self
            .0
            .push(bytes)
            .map_err(|e| JsError::new(&e.to_string()))?;
        let frames = js_sys::Array::new();
        for f in &pushed.frames {
            frames.push(&js_sys::Uint8Array::from(f.as_slice()));
        }
        let out = js_sys::Array::new();
        out.push(&JsValue::from_bool(pushed.restart));
        out.push(&frames);
        Ok(out)
    }

    #[wasm_bindgen(getter, js_name = firstTime)]
    pub fn first_time(&self) -> Option<f64> {
        self.0.first_time
    }
}

impl Default for LiveMenuBuffer {
    fn default() -> LiveMenuBuffer {
        LiveMenuBuffer::new()
    }
}

/// The struct's bytes: `strings` the 16 texts in the struct's order (JSON), `numbers` [score, jumpDistance, height,
/// startTime, failTime, speed] (the score an integer already).
#[wasm_bindgen]
pub fn encode_info(strings: &str, numbers: &[f64], left_handed: bool) -> Vec<u8> {
    let strings = parse(strings);
    let s = |k: usize| {
        strings
            .as_array()
            .and_then(|a| a.get(k))
            .map_or_else(String::new, Json::to_js_string)
    };
    let n = |k: usize| numbers.get(k).copied().unwrap_or(0.0);
    ReplayInfo {
        version: s(0),
        game_version: s(1),
        timestamp: s(2),
        player_id: s(3),
        player_name: s(4),
        platform: s(5),
        tracking_system: s(6),
        hmd: s(7),
        controller: s(8),
        hash: s(9),
        song_name: s(10),
        mapper: s(11),
        difficulty: s(12),
        score: n(0) as i32,
        mode: s(13),
        environment: s(14),
        modifiers: s(15),
        jump_distance: n(1) as f32,
        left_handed,
        height: n(2) as f32,
        start_time: n(3) as f32,
        fail_time: n(4) as f32,
        speed: n(5) as f32,
    }
    .encode()
}

/// [Info.dat, the difficulty, the replay info, its struct].
#[wasm_bindgen]
pub fn menu_map(environment: &str, player_id: &str, player_name: &str) -> js_sys::Array {
    let m = stand_in_map(environment, player_id, player_name);
    let mut replay_info = m.replay_info.to_json();
    if let Json::Obj(fields) = &mut replay_info {
        // the page's object holds the height as written; the struct its f32
        let height = m.replay_info.height.to_string().parse().unwrap_or(0.0);
        json::obj_set(fields, "height", Json::Num(height));
    }
    let out = js_sys::Array::new();
    out.push(&js_sys::Uint8Array::from(m.info.as_slice()));
    out.push(&js_sys::Uint8Array::from(m.difficulty.as_slice()));
    out.push(&JsValue::from_str(&replay_info.stringify()));
    out.push(&js_sys::Uint8Array::from(m.info_bytes.as_slice()));
    out
}

#[wasm_bindgen]
pub fn rebase_frames(records: &[u8], t0: f64) -> Vec<u8> {
    sec::rebase_frames(records, t0)
}

/// `{url, dev, ignored}` from ?liveSocket= and ?as=.
#[wasm_bindgen]
pub fn live_socket_url(live_socket: Option<String>, login_as: Option<String>) -> String {
    let u = channel::live_socket_url(live_socket.as_deref(), login_as.as_deref());
    object([
        ("url", Json::Str(u.url)),
        ("dev", Json::Bool(u.dev)),
        ("ignored", Json::Bool(u.ignored)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn live_player_id(value: &str) -> Option<String> {
    channel::live_player_id(value)
}

/// The wait before reconnect attempt `n` (0-based); NaN for a fractional `n`, as the page's table lookup.
#[wasm_bindgen]
pub fn backoff_ms(n: f64, random: f64) -> f64 {
    if n.is_nan() || n.fract() != 0.0 {
        return f64::NAN;
    }
    clock::backoff_ms(n.clamp(0.0, 5.0) as u32, random)
}

/// The live clock's step (called every frame): [action, to] with action 0 none, 1 hold, 2 resume, 3 seek to `to`.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn live_step(
    t: f64,
    edge: Option<f64>,
    finished: bool,
    following: bool,
    holding: bool,
    delay: f64,
    low: f64,
    catch_up: f64,
) -> Vec<f64> {
    let step = clock::live_step(LiveClock {
        t,
        edge,
        finished,
        following,
        holding,
        delay,
        low,
        catch_up,
    });
    match step {
        None => vec![0.0, 0.0],
        Some(StepAction::Hold) => vec![1.0, 0.0],
        Some(StepAction::Resume) => vec![2.0, 0.0],
        Some(StepAction::Seek(to)) => vec![3.0, to],
    }
}

#[wasm_bindgen]
pub fn recording_map(summary: &str) -> String {
    let summary = some(parse(summary));
    channel::recording_map(summary.as_ref())
        .map_or(Json::Null, |m| {
            object([
                ("hash", Json::Str(m.hash)),
                ("mode", Json::Str(m.mode)),
                ("difficulty", Json::Str(m.difficulty)),
                ("jumpDistance", Json::Num(m.jump_distance)),
            ])
        })
        .stringify()
}

#[wasm_bindgen]
pub fn same_recording_map(a: &str, b: &str) -> bool {
    let (a, b) = (some(parse(a)), some(parse(b)));
    channel::same_recording_map(a.as_ref(), b.as_ref())
}

#[wasm_bindgen]
pub fn up_next_key(u: &str) -> Option<String> {
    channel::up_next_key(some(parse(u)).as_ref())
}

#[wasm_bindgen]
pub fn up_next_matches(u: &str, summary: &str) -> bool {
    let (u, summary) = (some(parse(u)), some(parse(summary)));
    channel::up_next_matches(u.as_ref(), summary.as_ref())
}

#[wasm_bindgen]
pub fn countdown_text(starts_at: Option<f64>, now: f64) -> String {
    channel::countdown_text(starts_at, now)
}

/// The recording copy alone (the socket holds its own).
#[wasm_bindgen]
pub struct LiveMirror(RecordingMirror);

pub(crate) fn mirror_state(m: &RecordingMirror) -> Json {
    let rec = m.rec.as_ref().map_or(Json::Null, |r| {
        object([
            ("id", r.id.clone()),
            ("summary", r.summary.clone().unwrap_or(Json::Null)),
            ("length", Json::Num(r.bytes.len() as f64)),
            ("taken", Json::Num(r.taken as f64)),
            ("finished", Json::Bool(r.finished)),
        ])
    });
    object([
        ("rec", rec),
        ("awaiting", Json::Num(f64::from(m.awaiting))),
        ("dump", Json::Bool(m.dump_next)),
        ("generation", Json::Num(f64::from(m.generation))),
    ])
}

pub(crate) fn resume_json(r: ResumeRequest) -> Json {
    match r {
        ResumeRequest::Whole => Json::Obj(Vec::new()),
        ResumeRequest::From {
            recording_id,
            from_offset,
        } => object([
            ("recordingId", recording_id),
            ("fromOffset", Json::Num(from_offset as f64)),
        ]),
    }
}

/// [generation, id (JSON), from, bytes], or undefined.
pub(crate) fn take_out(m: &mut RecordingMirror) -> Option<js_sys::Array> {
    let t = m.take()?;
    let out = js_sys::Array::new();
    out.push(&JsValue::from_f64(f64::from(t.generation)));
    out.push(&JsValue::from_str(&t.id.stringify()));
    out.push(&JsValue::from_f64(t.from as f64));
    out.push(&js_sys::Uint8Array::from(t.bytes.as_slice()));
    Some(out)
}

#[wasm_bindgen]
impl LiveMirror {
    #[wasm_bindgen(constructor)]
    pub fn new() -> LiveMirror {
        LiveMirror(RecordingMirror::default())
    }

    pub fn started(&mut self, summary: &str) {
        self.0.started(some(parse(summary)).as_ref());
    }

    pub fn ended(&mut self, summary: &str) {
        self.0.ended(some(parse(summary)).as_ref());
    }

    pub fn joined(&mut self, summary: &str, fresh: bool) {
        self.0.joined(some(parse(summary)).as_ref(), fresh);
    }

    pub fn reset(&mut self) {
        self.0.reset();
    }

    pub fn resume_request(&mut self) -> String {
        resume_json(self.0.resume_request()).stringify()
    }

    pub fn header(&mut self, msg: &str) {
        self.0.header(&parse(msg));
    }

    pub fn binary(&mut self, bytes: &[u8]) -> String {
        self.0.binary(bytes).as_str().to_owned()
    }

    pub fn take(&mut self) -> Option<js_sys::Array> {
        take_out(&mut self.0)
    }

    pub fn all(&self) -> Vec<u8> {
        self.0.all().to_vec()
    }

    pub fn rewind(&mut self) {
        self.0.rewind();
    }

    pub fn state(&self) -> String {
        mirror_state(&self.0).stringify()
    }
}

impl Default for LiveMirror {
    fn default() -> LiveMirror {
        LiveMirror::new()
    }
}

#[wasm_bindgen]
pub struct LiveClockOffset(ClockOffset);

#[wasm_bindgen]
impl LiveClockOffset {
    #[wasm_bindgen(constructor)]
    pub fn new(keep: Option<u32>) -> LiveClockOffset {
        LiveClockOffset(keep.map_or_else(ClockOffset::default, |k| ClockOffset::new(k as usize)))
    }

    pub fn add(&mut self, sent: f64, received: f64, server_ts: f64) {
        self.0.add(sent, received, server_ts);
    }

    /// `{rtt, offset}` of the lowest-rtt sample, or null.
    pub fn best(&self) -> String {
        clock_best(&self.0).stringify()
    }

    pub fn offset(&self) -> f64 {
        self.0.offset()
    }
}

pub(crate) fn clock_best(c: &ClockOffset) -> Json {
    c.best().map_or(Json::Null, |b| {
        object([("rtt", Json::Num(b.rtt)), ("offset", Json::Num(b.offset))])
    })
}

#[wasm_bindgen]
pub struct LiveCommandBudget(CommandBudget);

#[wasm_bindgen]
impl LiveCommandBudget {
    #[wasm_bindgen(constructor)]
    pub fn new(max: Option<u32>, window_ms: Option<f64>) -> LiveCommandBudget {
        LiveCommandBudget(CommandBudget::new(
            max.unwrap_or(25) as usize,
            window_ms.unwrap_or(10000.0),
        ))
    }

    pub fn wait(&mut self, now: f64) -> f64 {
        self.0.wait(now)
    }

    pub fn spend(&mut self, now: f64) {
        self.0.spend(now);
    }
}
