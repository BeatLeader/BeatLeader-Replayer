//! ReeSabers (web/reesabers-ui.js, reesabers-adapter.js, ext.js; the model in bsr_shell::reesabers): which setup shows
//! (the link's, the replay player's, the viewer's own in the settings, none), the presets portal's records and preset
//! files, the extension module's calls (`plan`), the portal browser. The module is the library bundled beside the
//! program; a build without it says so in the Sabers tab.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bsr_engine::ext::{ExtBridge, LibraryBridge};
use bsr_shell::json::{js_number, to_uint32, Json};
use bsr_shell::query::Params;
use bsr_shell::reesabers::{
    self as rs, Applied, Link, Op, Origin, Outcome, Planned, PlayerSetup, Setup, Shown, Source,
};
use serde_json::{json, Value};

use super::App;
use crate::net::{Cache, Reply};

pub const PAGE_SIZE: u32 = 24;
const APPLY_DELAY: Duration = Duration::from_millis(120);
/// Preset files kept for a module restart (some are tens of megabytes).
const FILE_CACHE: usize = 4;
pub const SORTS: [(&str, &str); 7] = [
    ("new", "Newest"),
    ("trending", "Trending"),
    ("updated", "Updated"),
    ("top", "Top rated"),
    ("downloads", "Downloads"),
    ("comments", "Comments"),
    ("name", "Name"),
];
pub const SETUP_KEY: &str = "reesabersSetup";
pub const SOURCE_KEY: &str = "reesabersSource";
/// Where a setup is saved to the BeatLeader profile while the app has no login.
const PAGE: &str = "https://replayx.beatleader.com/";

/// Where the module sits relative to the program's folder: beside it on Windows and in the AppImage's usr/bin, in the
/// macOS bundle's Contents/Frameworks, in the iOS app's Frameworks as a framework (the App Store takes no loose
/// dylibs).
#[cfg(windows)]
const MODULE_FILE: &str = "reesabers.dll";
#[cfg(target_os = "macos")]
const MODULE_FILE: &str = "../Frameworks/libreesabers.dylib";
#[cfg(target_os = "ios")]
const MODULE_FILE: &str = "Frameworks/ReeSabers.framework/ReeSabers";
#[cfg(not(any(windows, target_vendor = "apple")))]
const MODULE_FILE: &str = "libreesabers.so";

/// The module bundled with the program.
pub fn bundled_module() -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.parent()?.join(MODULE_FILE);
    p.is_file().then_some(p)
}

/// The portal browser's query.
#[derive(Clone, Debug, PartialEq)]
pub struct Browse {
    pub search: String,
    pub sort: &'static str,
    pub desc: bool,
    pub parts: u32,
    pub tags: u32,
    pub page: u32,
}

impl Default for Browse {
    fn default() -> Browse {
        Browse {
            search: String::new(),
            sort: "new",
            desc: true,
            parts: 0,
            tags: 0,
            page: 1,
        }
    }
}

/// What the Sabers tab asks of the app.
#[derive(Clone, Debug)]
pub enum ReeAction {
    Source(Source),
    /// The link's setup kept as the viewer's own.
    KeepLink,
    /// The replay player's setup copied to the viewer's own.
    CopyPlayer,
    /// The viewer's own setup as the editor changed it.
    Mine(Setup),
    /// A portal file added to lists: its card's record, the card's cover.
    Add {
        record: Json,
        cover: Option<String>,
        file_id: f64,
        lists: Vec<&'static str>,
    },
    Browse(Browse),
    CopyLink,
    SaveOnWeb,
}

/// A preset file as the UI lists it.
#[derive(Clone, Debug)]
pub struct FileView {
    pub id: f64,
    pub name: String,
    pub root_type: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct RecordView {
    pub id: f64,
    pub name: String,
    pub author: String,
    pub files: Vec<FileView>,
    /// The cover's URL and bytes once in.
    pub cover: Option<(String, Option<Arc<Vec<u8>>>)>,
}

#[derive(Clone, Debug)]
pub struct CardView {
    pub id: f64,
    pub name: String,
    pub owner: String,
    pub parts: u32,
    pub cover: Option<(String, Option<Arc<Vec<u8>>>)>,
    /// The card's record (normalize_record); None when its id isn't one.
    pub record: Option<Json>,
    pub files: Vec<FileView>,
}

#[derive(Clone, Debug)]
pub struct ReeView {
    /// The module is bundled.
    pub available: bool,
    pub status: String,
    pub error: String,
    pub note: String,
    pub source: Source,
    /// A link sets it (its text); Keep is offered for a link's setup.
    pub link: Option<(String, bool)>,
    pub player_line: String,
    pub player_copy: bool,
    /// The player's setup draws.
    pub player_drawn: bool,
    /// "Your setup shows when ..." and whether Show mine is offered.
    pub mine_note: Option<(String, bool)>,
    pub mine: Setup,
    pub records: Vec<RecordView>,
    pub missing: Vec<f64>,
    pub browse: Browse,
    pub cards: Option<Vec<CardView>>,
    pub total: u32,
    pub browse_error: String,
    pub browse_loading: bool,
    pub message: Option<(String, bool)>,
}

impl ReeView {
    pub fn record(&self, id: f64) -> Option<&RecordView> {
        self.records.iter().find(|r| r.id == id)
    }
}

/// What a frame's apply works towards.
#[derive(Clone, Debug)]
enum Eff {
    Wait,
    Nothing,
    Setup(Setup, Origin),
}

impl Eff {
    fn key(&self) -> String {
        match self {
            Eff::Wait => "wait".into(),
            Eff::Nothing => "none".into(),
            Eff::Setup(s, o) => format!("{o:?}:{}", s.to_json().stringify()),
        }
    }
}

struct PlayerState {
    id: String,
    name: String,
    setup: PlayerSetup,
    req: Option<u64>,
}

struct Job {
    setup: Option<Setup>,
    /// Once the records are in: the plan waiting for its files.
    pending: Option<rs::Pending>,
    /// The presets the portal doesn't have (left out of the plan).
    missing: Vec<String>,
}

/// What the module's answers said: the Error log lines of the last one, and why it stopped once a call failed.
#[derive(Default)]
struct Calls {
    errors: Vec<String>,
    dead: Option<String>,
}

/// The module's library as the player calls it, its answers' errors kept (ext.js loadModule's `call.errors`, `onDead`).
struct Bridge {
    library: LibraryBridge,
    calls: Arc<Mutex<Calls>>,
}

impl ExtBridge for Bridge {
    fn call(&mut self, message: &[u8]) -> Result<Vec<u8>, String> {
        let answer = self.library.call(message);
        let mut calls = self.calls.lock().unwrap_or_else(|e| e.into_inner());
        match &answer {
            Ok(a) => calls.errors = error_lines(a),
            Err(e) => {
                calls.dead.get_or_insert_with(|| e.clone());
            }
        }
        answer
    }
}

/// The texts of an answer's Error log lines: its commands are a u16 tag, a u32 length and the payload; a Log (tag 1)
/// is a level byte (Error 0) and u32-counted UTF-8.
fn error_lines(answer: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 6 <= answer.len() {
        let tag = u16::from_le_bytes([answer[at], answer[at + 1]]);
        let len = u32::from_le_bytes([
            answer[at + 2],
            answer[at + 3],
            answer[at + 4],
            answer[at + 5],
        ]) as usize;
        let payload = &answer[at + 6..at.saturating_add(6).saturating_add(len).min(answer.len())];
        if tag == 1 && payload.len() >= 5 && payload[0] == 0 {
            let n = u32::from_le_bytes([payload[1], payload[2], payload[3], payload[4]]) as usize;
            out.push(
                String::from_utf8_lossy(&payload[5..5usize.saturating_add(n).min(payload.len())])
                    .into_owned(),
            );
        }
        at = at.saturating_add(6).saturating_add(len);
    }
    out
}

#[derive(Default)]
pub struct ReeState {
    module: Option<PathBuf>,
    /// The module's library held open: a restart reuses it (its Hello starts the session over).
    pin: Option<LibraryBridge>,
    /// The running module's answers.
    calls: Option<Arc<Mutex<Calls>>>,
    /// Why the module stopped (it failed in a call), until an apply starts it over.
    failure: String,
    /// The module got calls since the last frame: the next frame builds their groups (pipelines compile then).
    build_frame: bool,
    /// The CPU time of the last such frame (ms).
    pub first_frame_ms: Option<f64>,
    api: String,
    /// --reesabers-api: preset files may come over http from that host (tests).
    test_host: Option<String>,
    link: Option<Link>,
    link_error: Option<&'static str>,
    player: Option<PlayerState>,
    /// normalize_record records by preset id.
    records: Vec<(f64, Json)>,
    covers: Vec<(f64, String)>,
    images: Vec<(String, Option<Arc<Vec<u8>>>)>,
    image_reqs: Vec<(u64, String)>,
    /// The portal answered 404: not asked again.
    missing: Vec<(f64, String)>,
    /// Other failures, asked again by the next apply.
    failed: Vec<(f64, String)>,
    record_reqs: Vec<(u64, f64)>,
    files: Vec<(f64, Arc<Vec<u8>>)>,
    file_reqs: Vec<(u64, f64)>,
    file_failed: Vec<(f64, String)>,
    applied: Applied,
    apply_at: Option<Instant>,
    job: Option<Job>,
    input: String,
    view_key: String,
    drawn: Option<Outcome>,
    apply_error: String,
    browse: Browse,
    cards: Option<Vec<CardView>>,
    total: u32,
    browse_error: String,
    browse_req: Option<u64>,
    message: Option<(String, bool)>,
    serial: u64,
    view: Option<(u64, Arc<ReeView>)>,
}

/// ext.js's rule: a module whose status is unreadable or failed starts over.
fn status_failed(status: &str) -> bool {
    match bsr_shell::json::parse(status) {
        Ok(s) => !s.truthy() || s.get("failed").is_some_and(Json::truthy),
        Err(_) => true,
    }
}

fn to_json(v: &Value) -> Json {
    bsr_shell::json::parse(&v.to_string()).unwrap_or(Json::Null)
}

fn files_of(record: &Json) -> Vec<FileView> {
    record
        .get("files")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .map(|f| FileView {
            id: f.get("id").and_then(Json::as_f64).unwrap_or(0.0),
            name: f.get("name").map(Json::to_js_string).unwrap_or_default(),
            root_type: f.get("rootType").and_then(Json::as_f64).map(|r| r as u32),
        })
        .collect()
}

/// encodeURIComponent.
fn uri_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'a'..=b'z'
            | b'A'..=b'Z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(b as char),
            _ => out += &format!("%{b:02X}"),
        }
    }
    out
}

fn text_of(v: Option<&Json>) -> String {
    v.filter(|v| !matches!(v, Json::Null))
        .map(Json::to_js_string)
        .unwrap_or_default()
}

/// "X by A (file) on both sabers", or each hand's stack.
fn hands_text(slots: &[rs::SlotInfo]) -> String {
    let hand = |list: &str| {
        let parts: Vec<String> = slots
            .iter()
            .filter(|s| s.list == list && s.drawn)
            .map(|s| {
                let author = text_of(s.author.as_ref());
                format!(
                    "{}{} ({})",
                    text_of(s.preset.as_ref()),
                    if author.is_empty() {
                        String::new()
                    } else {
                        format!(" by {author}")
                    },
                    text_of(s.file.as_ref())
                )
            })
            .collect();
        if parts.is_empty() {
            "the base game saber".to_owned()
        } else {
            parts.join(" + ")
        }
    };
    let (left, right) = (hand("leftSabers"), hand("rightSabers"));
    if left == right {
        format!("{left} on both sabers")
    } else {
        format!("{left} on the left saber, {right} on the right")
    }
}

/// What the module draws: the sabers (hands_text) when a saber slot draws, then the notes, bombs, platform and headset
/// ("ReeNote on the notes, Christmas_Tree on the platform"); empty when nothing.
fn drawn_text(slots: &[rs::SlotInfo]) -> String {
    let drawn: Vec<&rs::SlotInfo> = slots.iter().filter(|s| s.drawn).collect();
    let names = |list: &str| {
        let mut names: Vec<String> = Vec::new();
        for n in drawn
            .iter()
            .filter(|s| s.list == list)
            .map(|s| text_of(s.preset.as_ref()))
        {
            if !names.contains(&n) {
                names.push(n);
            }
        }
        names.join(" + ")
    };
    let mut parts = Vec::new();
    if drawn
        .iter()
        .any(|s| s.list == "leftSabers" || s.list == "rightSabers")
    {
        parts.push(hands_text(slots));
    }
    let (left, right) = (names("leftNotes"), names("rightNotes"));
    if !left.is_empty() && left == right {
        parts.push(format!("{left} on the notes"));
    } else {
        if !left.is_empty() {
            parts.push(format!("{left} on the left notes"));
        }
        if !right.is_empty() {
            parts.push(format!("{right} on the right notes"));
        }
    }
    for (list, place) in [
        ("bombs", "the bombs"),
        ("platform", "the platform"),
        ("headset", "the headset"),
    ] {
        let n = names(list);
        if !n.is_empty() {
            parts.push(format!("{n} on {place}"));
        }
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(
        list: &'static str,
        preset: &str,
        author: Option<&str>,
        file: &str,
        drawn: bool,
    ) -> rs::SlotInfo {
        rs::SlotInfo {
            list,
            index: 0,
            preset_id: 1.0,
            file_id: 2.0,
            file: Some(Json::str(file)),
            preset: Some(Json::str(preset)),
            author: author.map(Json::str),
            drawn,
        }
    }

    #[test]
    fn hands_as_the_page_words_them() {
        let both = [
            slot("leftSabers", "X", Some("A"), "x.reesaber", true),
            slot("rightSabers", "X", Some("A"), "x.reesaber", true),
        ];
        assert_eq!(hands_text(&both), "X by A (x.reesaber) on both sabers");
        let stack = [
            slot("leftSabers", "X", None, "x", true),
            slot("leftSabers", "Y", None, "y", true),
            slot("rightSabers", "Z", None, "z", false),
            slot("leftNotes", "N", None, "n", true),
        ];
        assert_eq!(
            hands_text(&stack),
            "X (x) + Y (y) on the left saber, the base game saber on the right"
        );
        assert_eq!(drawn_text(&stack), "X (x) + Y (y) on the left saber, the base game saber on the right, N on the left notes");
        let things = [
            slot("leftNotes", "N", None, "n", true),
            slot("rightNotes", "N", None, "n", true),
            slot("platform", "T", None, "t", true),
            slot("platform", "T", None, "t2", true),
            slot("headset", "H", None, "h", true),
            slot("leftMenu", "M", None, "m", false),
        ];
        assert_eq!(
            drawn_text(&things),
            "N on the notes, T on the platform, H on the headset"
        );
        assert_eq!(drawn_text(&things[5..]), "");
    }

    #[test]
    fn module_status_and_ids() {
        assert!(
            status_failed("null")
                && status_failed("not json")
                && status_failed(r#"{"failed":"trap"}"#)
        );
        assert!(!status_failed(
            r#"{"name":"ReeSabers","failed":null,"errors":[]}"#
        ));
        assert_eq!(uri_component("76561198 a/b"), "76561198%20a%2Fb");
        assert_eq!(MODULE_FILE.is_empty(), false);
    }

    #[test]
    fn answer_errors() {
        let command = |tag: u16, payload: &[u8]| {
            [
                &tag.to_le_bytes()[..],
                &(payload.len() as u32).to_le_bytes(),
                payload,
            ]
            .concat()
        };
        let log = |level: u8, text: &str| {
            [
                &[level][..],
                &(text.len() as u32).to_le_bytes(),
                text.as_bytes(),
            ]
            .concat()
        };
        let answer = [
            command(2, b"shader"),
            command(1, &log(2, "a.reesaber: 3 sabers")),
            command(1, &log(0, "b.reesaber: Corrupted zip archive")),
            command(1, &log(0, "")),
            command(1, &[0, 9]),
        ]
        .concat();
        assert_eq!(
            error_lines(&answer),
            ["b.reesaber: Corrupted zip archive", ""]
        );
        // a cut answer reads no further
        assert_eq!(
            error_lines(&answer[..answer.len() - 3]),
            ["b.reesaber: Corrupted zip archive", ""]
        );
        assert!(error_lines(&[1, 0, 255, 255, 255, 255, 0]).is_empty());
    }
}

impl App {
    /// The module beside the program (or --reesabers-module), the API, the link's setup.
    pub(super) fn ree_init(&mut self) {
        self.ree.module = match &self.opts.reesabers_module {
            Some(p) => Some(p.clone()).filter(|p| p.is_file()),
            None => bundled_module(),
        };
        self.ree.api =
            self.opts.reesabers_api.clone().unwrap_or_else(|| {
                bsr_shell::sources::api_url("replayx.beatleader.com").to_owned()
            });
        self.ree.test_host = self
            .opts
            .reesabers_api
            .as_ref()
            .and_then(|a| a.split("://").nth(1))
            .and_then(|r| r.split('/').next())
            .map(str::to_owned);
        let (setup, saber) = (self.opts.reesetup.clone(), self.opts.reesaber.clone());
        self.ree_link(setup.as_deref(), saber.as_deref());
        self.event(
            "reesabersModule",
            json!({"path": self.ree.module.as_ref().map(|p| p.display().to_string())}),
        );
    }

    /// A link's `?reesetup=` / `?reesaber=` (None for both: no link setup).
    pub(super) fn ree_link(&mut self, reesetup: Option<&str>, reesaber: Option<&str>) {
        let (link, error) = Link::read(reesetup, reesaber);
        if let Some(Link::Pending { entries, .. }) = &link {
            for id in entries.iter().map(|e| e.preset_id).collect::<Vec<_>>() {
                self.ree_want_record(id);
            }
        }
        self.ree.link = link;
        self.ree.link_error = error;
        self.ree.serial += 1;
    }

    fn ree_want_record(&mut self, id: f64) {
        let r = &mut self.ree;
        if r.module.is_none()
            || r.records.iter().any(|(k, _)| *k == id)
            || r.missing.iter().any(|(k, _)| *k == id)
            || r.record_reqs.iter().any(|(_, k)| *k == id)
        {
            return;
        }
        r.failed.retain(|(k, _)| *k != id);
        let url = format!("{}/reepreset/{}/viewer", r.api, js_number(id));
        let q = self.net.get(&url, Cache::Mutable, false);
        self.ree.record_reqs.push((q, id));
    }

    /// A record as it comes in, with its card's cover.
    fn ree_remember(&mut self, raw: &Json, cover: Option<String>) {
        let Some(rec) = rs::normalize_record(raw) else {
            return;
        };
        let id = rec.get("id").and_then(Json::as_f64).unwrap_or(0.0);
        match self.ree.records.iter_mut().find(|(k, _)| *k == id) {
            Some(e) => e.1 = rec,
            None => self.ree.records.push((id, rec)),
        }
        if let Some(c) = cover.filter(|c| super::cover_host_ok(c)) {
            self.ree.covers.retain(|(k, _)| *k != id);
            self.ree.covers.push((id, c.clone()));
            self.ree_want_image(&c);
        }
        self.ree.serial += 1;
    }

    fn ree_want_image(&mut self, url: &str) {
        if self.ree.images.iter().any(|(u, _)| u == url) || !super::cover_host_ok(url) {
            return;
        }
        self.ree.images.push((url.to_owned(), None));
        let q = self.net.get(url, Cache::Immutable, false);
        self.ree.image_reqs.push((q, url.to_owned()));
    }

    /// The replay's BeatLeader player (None between replays): its saved setup, unless the game's view.
    pub(super) fn ree_player(&mut self, p: Option<&Value>) {
        let id = p.and_then(|p| match &p["id"] {
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        });
        let Some(id) = id else {
            if self.ree.player.take().is_some() {
                self.ree.serial += 1;
            }
            return;
        };
        if self.ree.module.is_none()
            || self.applier.game_view
            || self.ree.player.as_ref().is_some_and(|x| x.id == id)
        {
            return;
        }
        let name = p
            .and_then(|p| p["name"].as_str())
            .filter(|n| !n.is_empty())
            .unwrap_or(&id)
            .to_owned();
        let q = self.net.get(
            &format!("{}/player/{}/reesabers", self.ree.api, uri_component(&id)),
            Cache::Mutable,
            false,
        );
        self.ree.player = Some(PlayerState {
            id,
            name,
            setup: PlayerSetup::Loading,
            req: Some(q),
        });
        self.ree.serial += 1;
    }

    fn ree_want_file(&mut self, id: f64, file: &Json) {
        let r = &mut self.ree;
        if r.files.iter().any(|(k, _)| *k == id) || r.file_reqs.iter().any(|(_, k)| *k == id) {
            return;
        }
        r.file_failed.retain(|(k, _)| *k != id);
        let link = text_of(file.get("link"));
        let test = r
            .test_host
            .as_ref()
            .is_some_and(|h| link.starts_with(&format!("http://{h}/")));
        if !(link.starts_with("https://") || test) {
            r.file_failed
                .push((id, format!("{link}: not an https link")));
            return;
        }
        let q = self.net.get(&link, Cache::None, false);
        self.ree.file_reqs.push((q, id));
    }

    pub(super) fn ree_reply(&mut self, reply: &Reply) -> bool {
        let fail = |reply: &Reply| match &reply.result {
            Err(f) => f
                .status
                .map_or_else(|| f.message.clone(), |s| s.to_string()),
            Ok(_) => String::new(),
        };
        if let Some(k) = self
            .ree
            .record_reqs
            .iter()
            .position(|(q, _)| *q == reply.id)
        {
            let (_, id) = self.ree.record_reqs.remove(k);
            let what = format!("preset {}", js_number(id));
            match &reply.result {
                Ok(b) => match serde_json::from_slice::<Value>(b)
                    .ok()
                    .map(|v| to_json(&v))
                    .filter(|j| rs::normalize_record(j).is_some())
                {
                    Some(j) => self.ree_remember(&j, None),
                    None => self
                        .ree
                        .failed
                        .push((id, format!("{what}: not a preset record"))),
                },
                Err(f) if f.status == Some(404) => {
                    self.ree.missing.push((id, format!("{what}: 404")))
                }
                Err(_) => self
                    .ree
                    .failed
                    .push((id, format!("{what}: {}", fail(reply)))),
            }
            self.ree.serial += 1;
            return true;
        }
        if let Some(k) = self.ree.file_reqs.iter().position(|(q, _)| *q == reply.id) {
            let (_, id) = self.ree.file_reqs.remove(k);
            match &reply.result {
                Ok(b) => self.ree.files.push((id, Arc::new(b.clone()))),
                Err(_) => {
                    let link = match &reply.target {
                        crate::net::Target::Url(u) => u.clone(),
                        crate::net::Target::File(p) => p.display().to_string(),
                    };
                    self.ree
                        .file_failed
                        .push((id, format!("{link}: {}", fail(reply))));
                }
            }
            return true;
        }
        if let Some(k) = self.ree.image_reqs.iter().position(|(q, _)| *q == reply.id) {
            let (_, url) = self.ree.image_reqs.remove(k);
            if let (Ok(b), Some(e)) = (
                &reply.result,
                self.ree.images.iter_mut().find(|(u, _)| *u == url),
            ) {
                e.1 = Some(Arc::new(b.clone()));
            }
            self.ree.serial += 1;
            return true;
        }
        if self
            .ree
            .player
            .as_ref()
            .is_some_and(|p| p.req == Some(reply.id))
        {
            // A 404 (none saved) or any failure: no setup.
            let body = reply
                .result
                .as_ref()
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(b).ok())
                .filter(Value::is_object);
            let setup = match &body {
                Some(b) => {
                    for x in b["presets"].as_array().cloned().unwrap_or_default() {
                        self.ree_remember(&to_json(&x), None);
                    }
                    PlayerSetup::Setup(Setup::normalize(Some(&to_json(&b["setup"]))))
                }
                None => PlayerSetup::Missing,
            };
            if let Some(p) = &mut self.ree.player {
                p.setup = setup;
                p.req = None;
            }
            self.ree.serial += 1;
            return true;
        }
        if self.ree.browse_req == Some(reply.id) {
            self.ree.browse_req = None;
            match &reply.result {
                Ok(b) => {
                    let body = serde_json::from_slice::<Value>(b).unwrap_or(Value::Null);
                    let list = body["data"].as_array().cloned().unwrap_or_default();
                    let mut cards = Vec::new();
                    for c in &list {
                        let owner = c["owner"]["name"].as_str().unwrap_or("").to_owned();
                        let record = rs::normalize_record(&to_json(
                            &json!({"id": c["id"], "name": c["name"], "author": owner, "files": c["files"]}),
                        ));
                        let cover = c["coverLink"]
                            .as_str()
                            .filter(|u| !u.is_empty())
                            .map(str::to_owned);
                        if let Some(u) = &cover {
                            self.ree_want_image(u);
                        }
                        cards.push(CardView {
                            id: rs::id_of(Some(&to_json(&c["id"]))).unwrap_or(0.0),
                            name: c["name"].as_str().unwrap_or("").to_owned(),
                            owner,
                            parts: c["parts"].as_u64().unwrap_or(0) as u32,
                            cover: cover.map(|u| (u, None)),
                            files: record.as_ref().map(files_of).unwrap_or_default(),
                            record,
                        });
                    }
                    self.ree.total = body["metadata"]["total"]
                        .as_u64()
                        .map_or(cards.len() as u32, |t| t as u32);
                    self.ree.cards = Some(cards);
                    self.ree.browse_error.clear();
                }
                Err(_) => {
                    self.ree.cards = Some(Vec::new());
                    self.ree.browse_error = format!(
                        "Presets could not load: the portal answered {}",
                        fail(reply)
                    );
                }
            }
            self.ree.serial += 1;
            return true;
        }
        false
    }

    fn ree_effective(&self) -> (Source, Eff) {
        let r = &self.ree;
        let source = rs::source_of(r.link.as_ref(), self.settings.get(SOURCE_KEY));
        let mine = Setup::normalize(self.settings.get(SETUP_KEY));
        let player = r.player.as_ref().map(|p| &p.setup);
        let eff = match rs::effective(
            r.link.as_ref(),
            self.applier.game_view,
            source,
            player,
            &mine,
        ) {
            Shown::Wait => Eff::Wait,
            Shown::Nothing => Eff::Nothing,
            Shown::Setup(s, o) => Eff::Setup(s.clone(), o),
        };
        (source, eff)
    }

    /// Once per frame: the link's presets, the apply 120 ms after the last change, the calls once their files are in.
    pub(super) fn ree_tick(&mut self) {
        if self.ree.module.is_none() {
            return;
        }
        // The module failed in a call: the player dropped its draws and the base sabers show; the next apply starts it
        // over.
        if let Some(e) = self
            .ree
            .calls
            .as_ref()
            .and_then(|c| c.lock().unwrap_or_else(|e| e.into_inner()).dead.take())
        {
            self.event("reesabersFailed", json!({"error": e}));
            self.ree.failure = e;
            self.ree.drawn = None;
            self.ree.serial += 1;
        }
        if let Some(Link::Pending { entries, .. }) = &self.ree.link {
            let waiting = entries
                .iter()
                .any(|e| self.ree.record_reqs.iter().any(|(_, k)| *k == e.preset_id));
            if !waiting {
                let records = self.ree.records.clone();
                if let Some(error) = self.ree.link.as_mut().and_then(|l| l.resolve(&records)) {
                    self.ree.apply_error = error;
                }
                self.ree.serial += 1;
            }
        }
        // The names of the setups the tab shows (the page's fetchNames).
        let mine = Setup::normalize(self.settings.get(SETUP_KEY));
        let view_key = format!(
            "{}|{}|{}",
            mine.to_json().stringify(),
            self.settings
                .get(SOURCE_KEY)
                .map(Json::to_js_string)
                .unwrap_or_default(),
            self.applier.game_view
        );
        if view_key != self.ree.view_key {
            self.ree.view_key = view_key;
            for id in mine.preset_ids() {
                self.ree_want_record(id);
            }
            self.ree.serial += 1;
        }
        let (_, eff) = self.ree_effective();
        let key = eff.key();
        if key != self.ree.input {
            self.ree.input = key;
            self.ree.apply_at = Some(Instant::now() + APPLY_DELAY);
            self.ree.serial += 1;
        }
        if self.ree.apply_at.is_some_and(|t| Instant::now() >= t) {
            self.ree.apply_at = None;
            self.ree_start(eff);
        }
        self.ree_progress();
    }

    fn ree_start(&mut self, eff: Eff) {
        let setup = match eff {
            Eff::Wait => {
                self.ree.job = None;
                return;
            }
            Eff::Nothing => None,
            Eff::Setup(s, _) => Some(s),
        };
        // the setup already on its way isn't applied again
        if self.ree.job.as_ref().is_some_and(|j| j.setup == setup) {
            return;
        }
        for id in setup.as_ref().map(Setup::preset_ids).unwrap_or_default() {
            self.ree_want_record(id);
        }
        self.ree.job = Some(Job {
            setup,
            pending: None,
            missing: Vec::new(),
        });
    }

    fn ree_progress(&mut self) {
        let Some(mut job) = self.ree.job.take() else {
            return;
        };
        if job.pending.is_none() {
            let ids = job
                .setup
                .as_ref()
                .map(Setup::preset_ids)
                .unwrap_or_default();
            if ids
                .iter()
                .any(|id| self.ree.record_reqs.iter().any(|(_, k)| k == id))
            {
                self.ree.job = Some(job);
                return;
            }
            // reesabers-adapter.js: the portal's 404s left out with their errors, other failures in the plan's
            let gone: Vec<f64> = ids
                .iter()
                .copied()
                .filter(|id| self.ree.missing.iter().any(|(k, _)| k == id))
                .collect();
            job.missing = gone
                .iter()
                .filter_map(|id| {
                    self.ree
                        .missing
                        .iter()
                        .find(|(k, _)| k == id)
                        .map(|(_, e)| e.clone())
                })
                .collect();
            let kept = job
                .setup
                .as_ref()
                .map(|s| s.without_presets(&gone))
                .unwrap_or_default();
            let records: Vec<(f64, Result<Json, String>)> = kept
                .preset_ids()
                .into_iter()
                .map(|id| {
                    let r = match self.ree.records.iter().find(|(k, _)| *k == id) {
                        Some((_, rec)) => Ok(rec.clone()),
                        None => Err(self.ree.failed.iter().find(|(k, _)| *k == id).map_or_else(
                            || format!("preset {}: not loaded", js_number(id)),
                            |(_, e)| e.clone(),
                        )),
                    };
                    (id, r)
                })
                .collect();
            let failed = self.ree.applied.module && status_failed(&self.player.ext_status());
            match rs::plan(&self.ree.applied, failed, &kept, &records) {
                Planned::Done(plan) => {
                    let mut result = Ok(());
                    for op in &plan.ops {
                        result =
                            result.and_then(|()| self.ree_call(op, &mut None, false).map(drop));
                    }
                    return self.ree_applied(result.map(|()| plan), job.missing);
                }
                Planned::Fetch(pending) => {
                    for (id, file) in &pending.files {
                        self.ree_want_file(*id, file);
                    }
                    job.pending = Some(pending);
                }
            }
        }
        let files: Vec<(f64, Json)> = job
            .pending
            .as_ref()
            .map(|p| p.files.clone())
            .unwrap_or_default();
        if files
            .iter()
            .any(|(id, _)| self.ree.file_reqs.iter().any(|(_, k)| k == id))
        {
            self.ree.job = Some(job);
            return;
        }
        // a failed download leaves its groups out; the next apply asks for it again
        let downloads: Vec<Result<(), String>> = files
            .iter()
            .map(|(id, file)| {
                if self.ree.files.iter().any(|(k, _)| k == id) {
                    Ok(())
                } else {
                    Err(self
                        .ree
                        .file_failed
                        .iter()
                        .find(|(k, _)| k == id)
                        .map_or_else(
                            || format!("{}: not loaded", text_of(file.get("link"))),
                            |(_, e)| e.clone(),
                        ))
                }
            })
            .collect();
        let Job {
            pending, missing, ..
        } = job;
        let Some(pending) = pending else { return };
        // the module loads before anything is called: a load that fails changes nothing
        let mut library = None;
        if pending.fresh {
            let Some(path) = self.ree.module.clone() else {
                return;
            };
            match LibraryBridge::open(&path) {
                Ok(b) => library = Some(b),
                Err(e) => {
                    self.ree.apply_error = format!("The ReeSabers module did not start: {e}");
                    self.event(
                        "reesabersNotStarted",
                        json!({"error": self.ree.apply_error}),
                    );
                    self.ree.serial += 1;
                    return;
                }
            }
        }
        let fresh = pending.fresh;
        let result = pending.finish(&downloads, |op| self.ree_call(op, &mut library, fresh));
        self.ree_applied(result, missing);
    }

    /// One of the plan's calls on the player; an Asset's answer gives back the module's Error lines. `fresh`: the plan
    /// started this module.
    fn ree_call(
        &mut self,
        op: &Op,
        library: &mut Option<LibraryBridge>,
        fresh: bool,
    ) -> Result<Vec<String>, String> {
        match op {
            Op::Stop => {
                // The library stays loaded with the module's state (the next Hello starts it over): its presets go
                // first.
                if !fresh && !status_failed(&self.player.ext_status()) {
                    for (_, s) in &self.ree.applied.slots {
                        self.player.ext_unequip(s.category, s.hand, s.index);
                    }
                    for id in &self.ree.applied.assets {
                        self.player.ext_drop_asset(to_uint32(*id));
                    }
                }
                let _ = self.player.set_ext(None);
                self.ree.calls = None;
            }
            Op::Start => {
                let Some(library) = library.take() else {
                    return Err("The ReeSabers module did not start: it isn't loaded".into());
                };
                let calls = Arc::new(Mutex::new(Calls::default()));
                match self.player.set_ext(Some(Box::new(Bridge {
                    library,
                    calls: calls.clone(),
                }))) {
                    Ok(name) => {
                        if self.ree.pin.is_none() {
                            self.ree.pin = self
                                .ree
                                .module
                                .as_ref()
                                .and_then(|p| LibraryBridge::open(p).ok());
                        }
                        self.ree.calls = Some(calls);
                        self.event("reesabersStart", json!({"module": name}));
                    }
                    Err(e) => {
                        self.ree.calls = None;
                        return Err(format!("The ReeSabers module did not start: {e}"));
                    }
                }
            }
            Op::Asset { file_id, file } => {
                let Some(k) = self.ree.files.iter().position(|(k, _)| k == file_id) else {
                    return Ok(Vec::new());
                };
                // the most recently used last
                let entry = self.ree.files.remove(k);
                let calls = self.ree.calls.clone();
                let errors = |c: &Arc<Mutex<Calls>>| {
                    std::mem::take(&mut c.lock().unwrap_or_else(|e| e.into_inner()).errors)
                };
                if let Some(c) = &calls {
                    errors(c);
                }
                self.player
                    .ext_asset(to_uint32(*file_id), &text_of(file.get("name")), &entry.1);
                self.ree.files.push(entry);
                return Ok(calls.as_ref().map(errors).unwrap_or_default());
            }
            Op::Unequip {
                category,
                hand,
                index,
            } => self.player.ext_unequip(*category, *hand, *index),
            Op::Equip {
                category,
                hand,
                index,
                file_id,
                settings,
            } => {
                if let Err(e) =
                    self.player
                        .ext_equip(*category, *hand, *index, to_uint32(*file_id), settings)
                {
                    eprintln!("reesabers: equip: {e}");
                }
            }
            Op::Settings {
                category,
                hand,
                index,
                settings,
            } => {
                if let Err(e) = self.player.ext_settings(*category, *hand, *index, settings) {
                    eprintln!("reesabers: settings: {e}");
                }
            }
            Op::DropAsset { file_id } => self.player.ext_drop_asset(to_uint32(*file_id)),
        }
        Ok(Vec::new())
    }

    /// A plan carried out (Err: a call failed, and the player has no module any more).
    fn ree_applied(&mut self, result: Result<rs::Plan, String>, missing: Vec<String>) {
        let n = self.ree.files.len();
        if n > FILE_CACHE {
            self.ree.files.drain(..n - FILE_CACHE);
        }
        let plan = match result {
            Ok(plan) => plan,
            Err(e) => {
                self.event("reesabersNotStarted", json!({"error": e}));
                self.ree.applied = Applied::default();
                self.ree.calls = None;
                self.ree.drawn = None;
                self.ree.apply_error = e;
                self.ree.serial += 1;
                return;
            }
        };
        // the module builds what the calls changed in the next frame
        self.ree.build_frame |= !plan.ops.is_empty() && plan.applied.module;
        self.ree.applied = plan.applied;
        self.ree.failure.clear();
        let drawn = match plan.outcome {
            Some(mut o) => {
                o.errors.splice(0..0, missing);
                Some(o)
            }
            None if !missing.is_empty() => Some(Outcome {
                slots: Vec::new(),
                errors: missing,
            }),
            None => None,
        };
        // A link whose presets drew nothing keeps its own error.
        if !matches!(&self.ree.link, Some(Link::Setup { setup, .. }) if setup.is_empty()) {
            self.ree.apply_error = drawn
                .as_ref()
                .map(|o| o.errors.join("; "))
                .unwrap_or_default();
        }
        let slots: Vec<Value> = drawn.as_ref().map_or_else(Vec::new, |o| o.slots.iter().map(|s| json!({"list": s.list, "index": s.index, "presetId": s.preset_id, "fileId": s.file_id, "drawn": s.drawn})).collect());
        self.event("reesabers", json!({"slots": slots, "errors": drawn.as_ref().map(|o| o.errors.clone()).unwrap_or_default(), "status": self.player.ext_status()}));
        self.ree.drawn = drawn;
        self.ree.serial += 1;
    }

    /// Nothing waits: held shots and the bench start once the setup is on, its groups are built and their pipelines are
    /// too (the module draws).
    pub(super) fn ree_settled(&self) -> bool {
        let r = &self.ree;
        r.module.is_none()
            || (r.job.is_none()
                && r.apply_at.is_none()
                && !r.build_frame
                && !matches!(r.link, Some(Link::Pending { .. }))
                && !matches!(self.ree_effective().1, Eff::Wait)
                && self.player.ext_ready())
    }

    /// A frame was drawn (its CPU time, ms): the first after the module's calls built their groups.
    pub(super) fn ree_frame_drawn(&mut self, cpu: f64) {
        if std::mem::take(&mut self.ree.build_frame) {
            self.ree.first_frame_ms = Some(cpu);
            self.event(
                "reesabersBuilt",
                json!({"frameMs": (cpu * 10.0).round() / 10.0}),
            );
        }
    }

    fn ree_save_mine(&mut self, setup: &Setup) {
        self.set(SETUP_KEY, setup.to_json());
    }

    fn ree_say(&mut self, text: &str, error: bool) {
        self.ree.message = Some((text.to_owned(), error));
        self.ree.serial += 1;
    }

    pub(super) fn ree_action(&mut self, a: ReeAction) {
        match a {
            ReeAction::Source(s) => self.set(SOURCE_KEY, Json::str(s.key())),
            ReeAction::KeepLink => {
                if let Some(Link::Setup { setup, .. }) = self.ree.link.clone() {
                    self.ree_save_mine(&setup);
                    self.set(SOURCE_KEY, Json::str("mine"));
                    self.ree_say("Kept as your setup.", false);
                }
            }
            ReeAction::CopyPlayer => {
                if let Some(PlayerSetup::Setup(s)) =
                    self.ree.player.as_ref().map(|p| p.setup.clone())
                {
                    self.ree_save_mine(&s);
                    self.set(SOURCE_KEY, Json::str("mine"));
                    self.ree_say("Kept as your setup.", false);
                }
            }
            ReeAction::Mine(s) => self.ree_save_mine(&s),
            ReeAction::Add {
                record,
                cover,
                file_id,
                lists,
            } => {
                self.ree_remember(&record, cover);
                let (Some(pid), name) = (record.get("id").cloned(), text_of(record.get("name")))
                else {
                    return;
                };
                let mut mine = Setup::normalize(self.settings.get(SETUP_KEY));
                for k in &lists {
                    if let (Some(i), Some(g)) =
                        (rs::list_index(k), rs::Group::new(&pid, &Json::Num(file_id)))
                    {
                        if mine.lists[i].len() < rs::MAX_GROUPS {
                            mine.lists[i].push(g);
                        }
                    }
                }
                self.ree_save_mine(&mine);
                let source = rs::source_of(self.ree.link.as_ref(), self.settings.get(SOURCE_KEY));
                if source == Source::None
                    && !matches!(
                        self.ree.link,
                        Some(Link::Setup { .. } | Link::Source { .. })
                    )
                {
                    self.set(SOURCE_KEY, Json::str("mine"));
                }
                let file = files_of(&record)
                    .into_iter()
                    .find(|f| f.id == file_id)
                    .map(|f| f.name)
                    .unwrap_or_default();
                let names: Vec<&str> = lists
                    .iter()
                    .filter_map(|k| rs::list_of(k))
                    .map(|l| l.name)
                    .collect();
                self.ree_say(
                    &format!("{name} ({file}) added to {}.", names.join(" and ")),
                    false,
                );
            }
            ReeAction::Browse(b) => {
                self.ree.browse = b;
                self.ree_search();
            }
            ReeAction::CopyLink => {
                let mine = Setup::normalize(self.settings.get(SETUP_KEY));
                let base = self
                    .copy_url(false, false)
                    .unwrap_or_else(|| PAGE.to_owned());
                let (head, query) = base.split_once('?').unwrap_or((base.as_str(), ""));
                let mut p = Params::parse(query);
                p.delete("reesaber");
                p.set("reesetup", &rs::encode_setup(&mine));
                let url = format!("{head}?{}", p.to_query());
                crate::platform::set_clipboard_text(&url);
                self.event("copied", json!({"url": url, "reesabers": true}));
                self.ree_say(
                    "Link copied: it shows your setup to anyone opening it.",
                    false,
                );
            }
            ReeAction::SaveOnWeb => {
                let mine = Setup::normalize(self.settings.get(SETUP_KEY));
                let url = format!("{PAGE}?reesetup={}", rs::encode_setup(&mine));
                crate::platform::open_url(&url);
                self.event("reesabersSaveOnWeb", json!({"url": url}));
                self.ree_say("The page opened with your setup: there, Keep it as mine, then Save to my profile.", false);
            }
        }
    }

    /// GET /reepresets with the browser's query.
    fn ree_search(&mut self) {
        let b = self.ree.browse.clone();
        let mut p = Params::default();
        p.set("page", &b.page.to_string());
        p.set("count", &PAGE_SIZE.to_string());
        p.set("sort", b.sort);
        p.set("order", if b.desc { "desc" } else { "asc" });
        if !b.search.trim().is_empty() {
            p.set("search", b.search.trim());
        }
        if b.parts != 0 {
            p.set("parts", &b.parts.to_string());
        }
        if b.tags != 0 {
            p.set("tags", &b.tags.to_string());
        }
        let q = self.net.get(
            &format!("{}/reepresets?{}", self.ree.api, p.to_query()),
            Cache::Mutable,
            false,
        );
        self.ree.browse_req = Some(q);
        self.ree.serial += 1;
    }

    fn ree_record_view(&self, id: f64, rec: &Json) -> RecordView {
        let cover = self
            .ree
            .covers
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, u)| {
                (
                    u.clone(),
                    self.ree
                        .images
                        .iter()
                        .find(|(x, _)| x == u)
                        .and_then(|(_, b)| b.clone()),
                )
            });
        RecordView {
            id,
            name: text_of(rec.get("name")),
            author: text_of(rec.get("author")),
            files: files_of(rec),
            cover,
        }
    }

    /// The Sabers tab's ReeSabers section (made again only when something changed).
    pub(super) fn ree_view(&mut self) -> Option<Arc<ReeView>> {
        if let Some((s, v)) = &self.ree.view {
            if *s == self.ree.serial {
                return Some(v.clone());
            }
        }
        let available = self.ree.module.is_some();
        let (source, eff) = self.ree_effective();
        let r = &self.ree;
        let mine = Setup::normalize(self.settings.get(SETUP_KEY));
        let from = match &eff {
            Eff::Setup(_, Origin::Player) => "the player's setup",
            Eff::Setup(_, Origin::Link) => "the link",
            _ => "your setup",
        };
        let drawn = r
            .drawn
            .as_ref()
            .map(|o| drawn_text(&o.slots))
            .unwrap_or_default();
        let status = match (&r.link, &eff) {
            (Some(Link::Pending { text, .. }), _) => format!("Loading {text}..."),
            (_, Eff::Wait) => "Looking for the player's setup...".to_owned(),
            _ if !r.failure.is_empty() => "ReeSabers stopped with an error: the base game sabers show. A change to the setup starts it again.".to_owned(),
            _ if !drawn.is_empty() => format!("Drawing {drawn}, from {from}."),
            (_, Eff::Nothing) => "The base game sabers show.".to_owned(),
            (_, Eff::Setup(s, _)) if !s.has_sabers() => format!("No saber preset in {from}: the base game sabers show."),
            _ => if r.apply_error.is_empty() { "Loading the sabers...".to_owned() } else { "The base game sabers show.".to_owned() },
        };
        let error = [
            r.link_error.unwrap_or(""),
            r.apply_error.as_str(),
            r.failure.as_str(),
        ]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" ");
        let missing = if let Eff::Setup(s, _) = &eff {
            s.not_drawn()
        } else {
            Vec::new()
        };
        let note = if missing.is_empty() {
            String::new()
        } else {
            let notes: Vec<&str> = rs::CATEGORIES
                .iter()
                .filter(|c| !c.drawn && missing.contains(&c.name.to_lowercase()))
                .filter_map(|c| c.note)
                .collect();
            format!("Not drawn: {}. {}", missing.join(", "), notes.join(" "))
        };
        let name_of = |id: f64| {
            r.records
                .iter()
                .find(|(k, _)| *k == id)
                .map(|(_, rec)| text_of(rec.get("name")))
                .unwrap_or_else(|| format!("#{}", js_number(id)))
        };
        let summary = |s: &Setup| {
            let parts: Vec<String> = rs::CATEGORIES
                .iter()
                .filter_map(|c| {
                    let mut names: Vec<String> = Vec::new();
                    for k in c.lists {
                        for g in s.list(k) {
                            let n = name_of(g.preset_id);
                            if !names.contains(&n) {
                                names.push(n);
                            }
                        }
                    }
                    (!names.is_empty()).then(|| format!("{}: {}", c.name, names.join(", ")))
                })
                .collect();
            if parts.is_empty() {
                "empty".to_owned()
            } else {
                parts.join("; ")
            }
        };
        let linked = matches!(r.link, Some(Link::Setup { .. } | Link::Pending { .. }));
        let (player_line, player_copy) = match &r.player {
            None => (
                if self.applier.game_view {
                    String::new()
                } else {
                    "Player's setups show on BeatLeader replays of supporters who saved one."
                        .to_owned()
                },
                false,
            ),
            Some(p) => match &p.setup {
                PlayerSetup::Loading => (format!("Looking for {}'s setup...", p.name), false),
                PlayerSetup::Missing => (
                    format!(
                        "{} has no saved setup{}",
                        p.name,
                        if source == Source::Player && !linked {
                            ": yours shows instead, if you have one."
                        } else {
                            "."
                        }
                    ),
                    false,
                ),
                PlayerSetup::Setup(s) => {
                    let n = s.group_count();
                    (
                        format!(
                            "{}'s setup: {n} group{} ({}).",
                            p.name,
                            if n == 1 { "" } else { "s" },
                            summary(s)
                        ),
                        true,
                    )
                }
            },
        };
        let mine_note = match &eff {
            Eff::Setup(_, o) if *o != Origin::Mine && !mine.is_empty() => Some((
                format!(
                    "Your setup shows when {}.",
                    if *o == Origin::Link {
                        "the link sets none"
                    } else {
                        "Show is Mine, or the player has none"
                    }
                ),
                r.link.is_none(),
            )),
            _ => None,
        };
        let records = r
            .records
            .iter()
            .map(|(id, rec)| self.ree_record_view(*id, rec))
            .collect();
        let image = |c: &Option<(String, Option<Arc<Vec<u8>>>)>| {
            c.as_ref().map(|(u, _)| {
                (
                    u.clone(),
                    self.ree
                        .images
                        .iter()
                        .find(|(x, _)| x == u)
                        .and_then(|(_, b)| b.clone()),
                )
            })
        };
        let cards = r.cards.as_ref().map(|cs| {
            cs.iter()
                .map(|c| CardView {
                    cover: image(&c.cover),
                    ..c.clone()
                })
                .collect()
        });
        let v = Arc::new(ReeView {
            available,
            status,
            error,
            note,
            source,
            link: r
                .link
                .as_ref()
                .map(|l| (l.text().to_owned(), matches!(l, Link::Setup { .. }))),
            player_line,
            player_copy,
            player_drawn: matches!(eff, Eff::Setup(_, Origin::Player))
                && r.drawn
                    .as_ref()
                    .is_some_and(|o| o.slots.iter().any(|s| s.drawn)),
            mine_note,
            mine,
            records,
            missing: r.missing.iter().map(|(k, _)| *k).collect(),
            browse: r.browse.clone(),
            cards,
            total: r.total,
            browse_error: r.browse_error.clone(),
            browse_loading: r.browse_req.is_some(),
            message: r.message.clone(),
        });
        self.ree.view = Some((self.ree.serial, v.clone()));
        Some(v)
    }
}
