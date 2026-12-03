//! The map view (web/map-view.js, leaderboard.js, stage.js): beat steps and bookmarks, the leaderboard, the bar's
//! pictures, and switches between a score's replay and the preview on the map the player keeps (its environment, song
//! and Vivify content stay). While a session plays, a switch is staged beside it and swapped in on one frame.

use std::collections::HashMap;
use std::sync::Arc;

use bsr_shell::json::Json;
use bsr_shell::mapview::{self, Wheel};
use bsr_shell::sources;
use serde_json::{json, Value};

use super::{cover_host_ok, App, Load};
use crate::load::{Loader, PreviewMap, Source};
use crate::net::{Cache, Reply};
use crate::ui::mapview::{LbRow, LbState, MapViewUi};

/// A staged replay's frames reach this far past the song's time (s) before the switch.
const SWAP_LEAD: f64 = 2.0;

const LB_COUNT: u32 = 10;
const LB_MS: f64 = 5.0 * 60_000.0;

/// What "Map preview" opens again.
#[derive(Clone, Debug)]
pub(super) struct MapView {
    pub map: PreviewMap,
}

enum LbId {
    Loading,
    Found(Option<String>),
    Failed,
}

enum LbPage {
    Loading,
    Rows(Vec<LbRow>, u32),
    Failed,
}

enum LbReq {
    Id(String),
    Page(String, u32),
    Avatar(String),
    Score(String),
    Replay,
}

#[derive(Default)]
pub(super) struct Leaderboards {
    /// By "hash|difficulty|mode".
    ids: HashMap<String, (f64, LbId)>,
    pages: HashMap<(String, u32), (f64, LbPage)>,
    avatars: HashMap<String, Option<Arc<Vec<u8>>>>,
    reqs: Vec<(u64, LbReq)>,
    prefetched: HashMap<String, f64>,
    /// A local folder's or zip's SongCore hash: (load serial, the hash once computed, its thread).
    local: Option<(
        u32,
        Option<String>,
        Option<std::sync::mpsc::Receiver<Option<String>>>,
    )>,
}

pub(super) fn folder_hash(dir: &std::path::Path) -> Option<String> {
    let info = crate::load::find_file(dir, "Info.dat")?;
    let bytes = std::fs::read(info).ok()?;
    bsr_shell::songcore::level_hash(&bytes, &mut |name| {
        crate::load::find_file(dir, name).and_then(|p| std::fs::read(p).ok())
    })
}

/// Info.dat at the root or in one folder; names matched without case.
fn zip_hash(zip: &[u8]) -> Option<String> {
    let entries = bsr_format::zip::read_zip(zip).ok()?;
    let info = entries.iter().find(|e| {
        e.name
            .rsplit('/')
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case("info.dat"))
    })?;
    let base = info
        .name
        .rsplit_once('/')
        .map_or(String::new(), |(d, _)| format!("{d}/"));
    bsr_shell::songcore::level_hash(&info.data, &mut |name| {
        let want = format!("{base}{name}").to_lowercase();
        entries
            .iter()
            .find(|e| e.name.to_lowercase() == want)
            .map(|e| e.data.clone())
    })
}

/// The bar's cover and avatar.
#[derive(Default)]
pub(super) struct Art {
    /// hash -> BeatSaver cover URL (None: asked, or none).
    hash_urls: HashMap<String, Option<String>>,
    /// image URL -> bytes (None: on its way, or failed).
    images: HashMap<String, Option<Arc<Vec<u8>>>>,
    reqs: Vec<(u64, Option<String>, Option<String>)>,
    pub avatar_url: Option<String>,
}

/// encodeURIComponent
pub(super) fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

fn score_row(s: &Value) -> LbRow {
    let p = &s["player"];
    let text = |v: &Value| {
        v.as_str()
            .map(str::to_owned)
            .or_else(|| v.as_u64().map(|n| n.to_string()))
            .unwrap_or_default()
    };
    LbRow {
        id: text(&s["id"]),
        rank: s["rank"].as_u64().unwrap_or(0),
        name: text(&p["name"]),
        avatar_url: text(&p["avatar"]),
        avatar: None,
        country: Some(text(&p["country"]))
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| text(&s["country"])),
        accuracy: s["accuracy"].as_f64().unwrap_or(0.0),
        pp: s["pp"].as_f64().unwrap_or(0.0),
        modifiers: text(&s["modifiers"]),
        fc: s["fullCombo"].as_bool().unwrap_or(false),
    }
}

impl App {
    pub fn in_map_view(&self) -> bool {
        self.load.as_ref().is_some_and(|l| l.map_view.is_some())
    }

    /// The leaderboard's (hash, difficulty, mode); a local map's hash once computed.
    fn map_view_target(&self) -> Option<(Option<String>, String, String)> {
        let l = self.load.as_ref().filter(|l| l.map_view.is_some())?;
        let mode = if l.loader.mode.is_empty() {
            "Standard".to_owned()
        } else {
            l.loader.mode.clone()
        };
        let local = self
            .lb
            .local
            .as_ref()
            .filter(|x| x.0 == self.serial)
            .and_then(|x| x.1.clone());
        Some((
            l.loader.map_hash.clone().or(local),
            l.loader.difficulty.clone(),
            mode,
        ))
    }

    /// A local or zip map's SongCore hash, once computed.
    pub(super) fn map_view_hash(&self) -> Option<String> {
        self.lb
            .local
            .as_ref()
            .filter(|x| x.0 == self.serial)
            .and_then(|x| x.1.clone())
    }

    /// A local or zip map's SongCore hash is computed on a thread once the map is in; then its leaderboard is asked for.
    pub(super) fn local_hash_tick(&mut self) {
        let serial = self.serial;
        let Some(l) = self.load.as_ref().filter(|l| {
            l.map_view.is_some() && l.loader.map_hash.is_none() && l.loader.map_complete
        }) else {
            return;
        };
        match &mut self.lb.local {
            Some((s, hash, rx)) if *s == serial => {
                if let Some(r) = rx.as_ref().and_then(|r| r.try_recv().ok()) {
                    *hash = r;
                    *rx = None;
                    let h = hash.clone();
                    self.event("localHash", json!({"hash": h}));
                    if h.is_some() {
                        self.lb_want(1);
                    }
                }
            }
            _ => {
                let (tx, rx) = std::sync::mpsc::channel();
                if let Some(local) = &l.loader.local {
                    let dir = local.dir.clone();
                    let _ = std::thread::Builder::new()
                        .name("map hash".into())
                        .spawn(move || tx.send(folder_hash(&dir)));
                } else if let Some(zip) = &l.loader.zip {
                    let z = zip.clone();
                    let _ = std::thread::Builder::new()
                        .name("map hash".into())
                        .spawn(move || tx.send(zip_hash(&z)));
                } else {
                    return;
                }
                self.lb.local = Some((serial, None, Some(rx)));
            }
        }
    }

    pub(super) fn map_key(&self) -> String {
        self.map_view_target()
            .map_or_else(String::new, |(h, d, m)| {
                format!("{}|{d}|{m}", h.unwrap_or_default())
            })
    }

    /// A precision box's beats (box 0: the wheel, 1: Ctrl + wheel) along the BPM regions.
    pub fn map_view_step(&mut self, b: usize, dir: i32) {
        if !self.in_map_view()
            || !self
                .load
                .as_ref()
                .is_some_and(|l| l.loader.session.is_some())
        {
            return;
        }
        let regions = self.player.bpm_regions();
        let mut origins: Vec<f64> = regions.chunks(3).map(|r| r[0] as f64).collect();
        if origins.is_empty() {
            origins.push(0.0);
        }
        let t = self.current_time();
        let beat = self.player.time_to_beat(t as f32) as f64;
        let [n, d] = self.precision[b.min(1)];
        let target = mapview::step_beat(beat, n as f64 / d as f64, dir, &origins);
        let to = self.player.beat_to_time(target as f32) as f64;
        self.seek(to.max(0.0).min(self.duration()));
    }

    /// False: not the map view (the replay's wheel seek handles it).
    pub fn map_view_wheel(&mut self, w: Wheel, ctrl: bool) -> bool {
        if !self.in_map_view()
            || !self
                .load
                .as_ref()
                .is_some_and(|l| l.loader.session.is_some())
            || !self.settings.truthy("wheelSeek")
        {
            return false;
        }
        let now = self.ms();
        let steps = self.wheel_steps.take(w, now);
        if steps != 0 {
            self.map_view_step(ctrl as usize, steps);
        }
        true
    }

    /// The previous / next bookmark (0.4 s back tolerance while playing).
    pub fn bookmark_step(&mut self, dir: i32) {
        if !self.in_map_view()
            || !self
                .load
                .as_ref()
                .is_some_and(|l| l.loader.session.is_some())
        {
            return;
        }
        let Some(list) = self.bookmarks.clone().filter(|b| !b.is_empty()) else {
            return;
        };
        let times: Vec<f64> = list.iter().map(|b| b.time).collect();
        let t = self.current_time();
        let i = if dir > 0 {
            mapview::bookmark_after(&times, t)
        } else {
            mapview::bookmark_before(&times, t, if self.audio.clock.playing { 0.4 } else { 0.01 })
        };
        match i {
            None => self.notify(
                if dir > 0 {
                    "No later bookmark"
                } else {
                    "No earlier bookmark"
                },
                "bookmark",
            ),
            Some(i) => {
                self.seek(list[i].time);
                let name = if list[i].name.is_empty() {
                    "Bookmark".to_owned()
                } else {
                    list[i].name.clone()
                };
                self.notify(&name, "bookmark");
            }
        }
    }

    /// The latest one only.
    pub fn notify(&mut self, text: &str, icon: &'static str) {
        self.notice = Some((text.to_owned(), icon, std::time::Instant::now()));
        self.event("notice", json!({"text": text}));
    }

    pub(super) fn notice_view(&self) -> Option<crate::ui::extras::Notice> {
        let (text, icon, at) = self.notice.as_ref()?;
        let age = at.elapsed().as_secs_f32();
        (age < crate::ui::extras::NOTICE_SECONDS + 0.3).then(|| crate::ui::extras::Notice {
            text: text.clone(),
            icon,
            age,
        })
    }

    pub fn set_precision(&mut self, v: [[u32; 2]; 2]) {
        self.precision = v;
        self.store.set(
            mapview::STORAGE_KEY,
            Json::str(&mapview::precision_text(&v)),
        );
    }

    // ---- the leaderboard ----

    /// The shown difficulty's leaderboard id, then `page`, unless in memory (5 minutes).
    pub fn lb_want(&mut self, page: u32) {
        let Some((Some(hash), difficulty, mode)) = self.map_view_target() else {
            return;
        };
        let now = self.ms();
        let api = sources::api_url("replayx.beatleader.com");
        let key = format!("{hash}|{difficulty}|{mode}");
        let fresh_id = self
            .lb
            .ids
            .get(&key)
            .is_some_and(|(at, s)| !matches!(s, LbId::Failed) && now - at < LB_MS);
        if !fresh_id
            && !self
                .lb
                .reqs
                .iter()
                .any(|(_, r)| matches!(r, LbReq::Id(k) if *k == key))
        {
            let r = self.net.get(
                &format!(
                    "{api}/leaderboard/{}/{}/{}",
                    enc(&hash),
                    enc(&difficulty),
                    enc(&mode)
                ),
                Cache::Mutable,
                false,
            );
            self.lb.reqs.push((r, LbReq::Id(key.clone())));
            self.lb.ids.insert(key.clone(), (now, LbId::Loading));
            return;
        }
        let Some((_, LbId::Found(Some(id)))) = self.lb.ids.get(&key) else {
            return;
        };
        let id = id.clone();
        let pk = (id.clone(), page);
        let fresh = self
            .lb
            .pages
            .get(&pk)
            .is_some_and(|(at, s)| !matches!(s, LbPage::Failed) && now - at < LB_MS);
        if !fresh
            && !self
                .lb
                .reqs
                .iter()
                .any(|(_, r)| matches!(r, LbReq::Page(i, p) if *i == id && *p == page))
        {
            let r = self.net.get(
                &format!(
                    "{api}/leaderboard/{}?page={page}&count={LB_COUNT}",
                    enc(&id)
                ),
                Cache::Mutable,
                false,
            );
            self.lb.reqs.push((r, LbReq::Page(id, page)));
            self.lb.pages.insert(pk, (now, LbPage::Loading));
        }
    }

    pub(super) fn lb_reply(&mut self, reply: &Reply) -> bool {
        let Some(k) = self.lb.reqs.iter().position(|(r, _)| *r == reply.id) else {
            return false;
        };
        let (_, what) = self.lb.reqs.remove(k);
        let now = self.ms();
        let data = reply
            .result
            .as_ref()
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(b).ok());
        let missing = reply
            .result
            .as_ref()
            .err()
            .is_some_and(|e| e.status == Some(404));
        match what {
            LbReq::Id(key) => {
                let state = match (&data, missing) {
                    (_, true) => LbId::Found(None),
                    (Some(d), _) => LbId::Found(
                        d["id"]
                            .as_str()
                            .map(str::to_owned)
                            .or_else(|| d["id"].as_u64().map(|n| n.to_string())),
                    ),
                    (None, _) => LbId::Failed,
                };
                self.lb.ids.insert(key, (now, state));
            }
            LbReq::Page(id, page) => {
                let state = match &data {
                    Some(d) => {
                        let rows: Vec<LbRow> = d["scores"]
                            .as_array()
                            .map(|s| s.iter().map(score_row).collect())
                            .unwrap_or_default();
                        let plays = d["plays"].as_f64().unwrap_or(0.0);
                        let pages = ((plays / LB_COUNT as f64).ceil() as u32).max(1);
                        for r in &rows {
                            if cover_host_ok(&r.avatar_url)
                                && !self.lb.avatars.contains_key(&r.avatar_url)
                            {
                                self.lb.avatars.insert(r.avatar_url.clone(), None);
                                let q = self.net.get(&r.avatar_url, Cache::Immutable, false);
                                self.lb.reqs.push((q, LbReq::Avatar(r.avatar_url.clone())));
                            }
                        }
                        LbPage::Rows(rows, pages)
                    }
                    None => LbPage::Failed,
                };
                self.lb.pages.insert((id, page), (now, state));
            }
            LbReq::Avatar(url) => {
                if let Ok(b) = &reply.result {
                    self.lb.avatars.insert(url, Some(Arc::new(b.clone())));
                }
            }
            LbReq::Score(id) => {
                // Then the replay's file, into the disk cache the switch reads.
                let replay = data
                    .as_ref()
                    .and_then(|d| d["replay"].as_str())
                    .map(|r| sources::replace_cdn_url(r, "replayx.beatleader.com"));
                if let Some(url) = replay.filter(|u| !u.is_empty()) {
                    let q = self.net.get(&url, Cache::Immutable, false);
                    self.lb.reqs.push((q, LbReq::Replay));
                    self.event("prefetch", json!({"score": id, "replay": url}));
                }
            }
            LbReq::Replay => {}
        }
        true
    }

    /// None: not in the map view.
    fn lb_view(&self, page: u32) -> Option<LbState> {
        let (hash, difficulty, mode) = self.map_view_target()?;
        let Some(hash) = hash else {
            return Some(LbState::NoHash);
        };
        let key = format!("{hash}|{difficulty}|{mode}");
        Some(match self.lb.ids.get(&key).map(|e| &e.1) {
            None | Some(LbId::Loading) => LbState::Loading,
            Some(LbId::Failed) => LbState::Failed,
            Some(LbId::Found(None)) => LbState::NoBoard,
            Some(LbId::Found(Some(id))) => {
                match self.lb.pages.get(&(id.clone(), page)).map(|e| &e.1) {
                    None | Some(LbPage::Loading) => LbState::Loading,
                    Some(LbPage::Failed) => LbState::Failed,
                    Some(LbPage::Rows(rows, pages)) => LbState::Page {
                        id: id.clone(),
                        page,
                        pages: *pages,
                        rows: rows
                            .iter()
                            .map(|r| LbRow {
                                avatar: self.lb.avatars.get(&r.avatar_url).cloned().flatten(),
                                ..r.clone()
                            })
                            .collect(),
                    },
                }
            }
        })
    }

    pub(super) fn map_view_ui(&self) -> Option<MapViewUi> {
        let l = self.load.as_ref().filter(|l| l.map_view.is_some())?;
        let (hash, difficulty, mode) = self.map_view_target()?;
        // A local or zip map's trophy shows once BeatLeader answered with its leaderboard.
        let lb_button = l.loader.map_hash.is_some()
            || hash.is_some_and(|h| {
                matches!(
                    self.lb
                        .ids
                        .get(&format!("{h}|{difficulty}|{mode}"))
                        .map(|e| &e.1),
                    Some(LbId::Found(Some(_)))
                )
            });
        // A staged switch's score once picked.
        let cur = self.pending.as_ref().unwrap_or(l);
        Some(MapViewUi {
            lb_button,
            replay: !l.loader.is_preview(),
            current: cur.score_id.clone().filter(|_| !cur.loader.is_preview()),
            pending: self.switching(),
            precision: self.precision,
            difficulty,
            mode,
            lb: self.lb_view(self.lb_page),
        })
    }

    /// --ui-script lbpick:<n>: the shown page's `n`-th row, as a click on it.
    pub fn lb_pick(&mut self, n: usize) {
        if let Some(LbState::Page { rows, .. }) = self.lb_view(self.lb_page) {
            if let Some(r) = rows.get(n) {
                let id = r.id.clone();
                self.event("lbPick", json!({"row": n, "score": id, "name": r.name}));
                self.open_map_score(id);
            }
        }
    }

    /// A row the pointer rests on: its score, then its replay's file.
    pub fn prefetch(&mut self, id: String) {
        let now = self.ms();
        if self.opts.held.is_some()
            || self.load.as_ref().and_then(|l| l.score_id.as_deref()) == Some(id.as_str())
            || self
                .lb
                .prefetched
                .get(&id)
                .is_some_and(|at| now - at < LB_MS)
        {
            return;
        }
        self.lb.prefetched.insert(id.clone(), now);
        let api = sources::api_url("replayx.beatleader.com");
        let r = self
            .net
            .get(&sources::score_url(api, &id), Cache::Mutable, false);
        self.lb.reqs.push((r, LbReq::Score(id)));
    }

    // ---- the bar's pictures ----

    /// A BeatLeader score's song cover, else the BeatSaver entry's by the map's hash; None: the map's own cover file.
    fn cover_url(&mut self) -> Option<String> {
        let l = self.load.as_ref()?;
        if let Some(c) = l
            .loader
            .score
            .as_ref()
            .and_then(|s| s["song"]["cover"].as_str())
            .filter(|c| !c.is_empty())
        {
            return Some(c.to_owned());
        }
        let hash = l.loader.map_hash.clone().filter(|h| h.len() == 40)?;
        match self.art.hash_urls.get(&hash) {
            Some(u) => u.clone(),
            None => {
                self.request_beatsaver(&hash);
                None
            }
        }
    }

    /// One request per hash serves the cover and the map card's key and mapper.
    fn request_beatsaver(&mut self, hash: &str) {
        self.art.hash_urls.insert(hash.to_owned(), None);
        let r = self.net.get(
            &format!("https://api.beatsaver.com/maps/hash/{hash}"),
            Cache::Mutable,
            false,
        );
        self.art.reqs.push((r, Some(hash.to_owned()), None));
    }

    /// BeatSaver's (key, mapper) of a hash.
    pub(super) fn beatsaver_entry(
        &mut self,
        hash: &str,
    ) -> Option<(Option<String>, Option<String>)> {
        if let Some(e) = self.card.beatsaver.get(hash) {
            return Some(e.clone());
        }
        if !self.art.hash_urls.contains_key(hash) {
            self.request_beatsaver(hash);
        }
        None
    }

    fn image(&mut self, url: &str) -> Option<Arc<Vec<u8>>> {
        if !cover_host_ok(url) {
            return None;
        }
        match self.art.images.get(url) {
            Some(b) => b.clone(),
            None => {
                self.art.images.insert(url.to_owned(), None);
                let r = self.net.get(url, Cache::Immutable, false);
                self.art.reqs.push((r, None, Some(url.to_owned())));
                None
            }
        }
    }

    /// This frame's cover and avatar, requested as needed.
    pub(super) fn art(&mut self) -> (Option<Arc<Vec<u8>>>, Option<Arc<Vec<u8>>>) {
        let cover = self.cover_url().and_then(|u| self.image(&u));
        let avatar = self.art.avatar_url.clone().and_then(|u| self.image(&u));
        (cover, avatar)
    }

    pub(super) fn art_reply(&mut self, reply: &Reply) -> bool {
        let Some(k) = self.art.reqs.iter().position(|(r, _, _)| *r == reply.id) else {
            return false;
        };
        let (_, hash, url) = self.art.reqs.remove(k);
        if let Some(hash) = hash {
            // The version of this hash, else the current one.
            let d = reply
                .result
                .as_ref()
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(b).ok());
            let versions = d
                .as_ref()
                .and_then(|d| d["versions"].as_array())
                .cloned()
                .unwrap_or_default();
            let v = versions
                .iter()
                .find(|v| {
                    v["hash"]
                        .as_str()
                        .is_some_and(|h| h.eq_ignore_ascii_case(&hash))
                })
                .or(versions.first());
            let cover = v.and_then(|v| v["coverURL"].as_str()).map(str::to_owned);
            let key = d.as_ref().and_then(|d| d["id"].as_str()).map(str::to_owned);
            let mapper = d
                .as_ref()
                .and_then(|d| d["metadata"]["levelAuthorName"].as_str())
                .filter(|m| !m.is_empty())
                .map(str::to_owned);
            self.card.beatsaver.insert(hash.clone(), (key, mapper));
            self.art.hash_urls.insert(hash, cover);
        }
        if let Some(url) = url {
            if let Ok(b) = &reply.result {
                self.art.images.insert(url, Some(Arc::new(b.clone())));
            }
        }
        true
    }

    // ---- the switches ----

    /// The current load's map session can be kept: its map files and song in, a map hash.
    fn swaps_from(&self) -> bool {
        !self.opts.no_swap
            && self.load.as_ref().is_some_and(|l| {
                l.map_view.is_some()
                    && l.loader.map_ready
                    && l.song_ready
                    && l.loader.map_hash.is_some()
            })
    }

    /// A score's replay in the map view, from the song's time now.
    pub fn open_map_score(&mut self, id: String) {
        let Some(mv) = self.load.as_ref().and_then(|l| l.map_view.clone()) else {
            return;
        };
        if self.load.as_ref().and_then(|l| l.score_id.as_deref()) == Some(id.as_str()) {
            // The playing score picked again gives up a staged switch.
            self.drop_pending();
            return;
        }
        let t = self.current_time();
        self.had_gesture = true;
        if self.swaps_from() {
            self.open_swap(Source::Score(id.clone()), t);
        } else {
            self.open(Source::Score(id.clone()));
            if let Some(l) = &mut self.load {
                l.map_view = Some(mv);
                l.start_time = t;
                l.gesture = true;
            }
        }
        // The leaderboard marks a staged switch's row while it loads.
        if let Some(l) = self.pending.as_mut().or(self.load.as_mut()) {
            l.score_id = Some(id);
        }
    }

    /// The preview at the replay's time, with its difficulty. A replay staged from the preview stages the preview again
    /// instead.
    pub fn back_to_preview(&mut self) {
        let staged = self.pending.is_some();
        let Some(l) = self
            .load
            .as_ref()
            .filter(|l| !l.loader.is_preview() || staged)
        else {
            return;
        };
        let Some(mv) = l.map_view.clone() else { return };
        let (mode, difficulty) = (l.loader.mode.clone(), l.loader.difficulty.clone());
        let source = Source::Preview {
            map: mv.map.clone(),
            mode: Some(mode),
            difficulty: Some(difficulty),
            pass_through: self.pass_through,
        };
        let t = self.current_time();
        self.had_gesture = true;
        if self.swaps_from() {
            self.open_swap(source, t);
        } else {
            self.open(source);
            if let Some(l) = &mut self.load {
                l.start_time = t;
                l.gesture = true;
            }
        }
    }

    /// A map-view switch: only the replay is fetched and its session set up. While the playing load has a session
    /// the switch is staged beside it and swapped in on one frame ([`App::try_commit`]); else the song holds at its
    /// time until the new session plays from there.
    fn open_swap(&mut self, mut source: Source, t: f64) {
        self.drop_pending();
        let Some(prev) = self.load.as_mut() else {
            return;
        };
        let staged = prev.loader.session.is_some();
        // A switch made while the previous one still held the song carries its resume over.
        let resume = !staged
            && self.opts.held.is_none()
            && (self.audio.clock.playing || (prev.swap && prev.resume && !prev.started));
        if !staged && self.audio.clock.playing {
            self.audio.pause();
        }
        let kept = prev.loader.take_map();
        let map_view = prev.map_view.clone();
        let held_pcm = prev.held_pcm;
        if let Source::Preview { pass_through, .. } = &mut source {
            *pass_through |= self.pass_through;
            self.pass_through = *pass_through;
        }
        let preview = source.is_preview();
        // A staged switch resets at its commit.
        if !staged {
            self.swap_resets(preview);
        }
        let zen_walls = (preview && self.zen).then(|| self.zen_walls_code());
        let mut loader = Loader::swap(
            source,
            kept,
            &mut self.player,
            &mut self.net,
            staged,
            zen_walls,
        );
        // A staged preview's constructor ends focused on the staged switch.
        self.player.stage_focus(false);
        loader.mark("open");
        // As a fresh load's (open_with); ready with frames past the switch's time.
        (loader.custom_levels, loader.hash_cache) = self.custom_levels_lookup();
        loader.stream_replays = !(self.settings.truthy("downloadFilesFirst") || self.opts.whole);
        loader.stream_songs = loader.stream_replays;
        loader.mirror = !self.opts.no_mirror;
        loader.start_time = t;
        if staged {
            loader.now = Some(t);
        }
        // The player could not keep the map for a staged preview: a fresh load replaces the playing one.
        let promoted = staged && loader.unswapped;
        if promoted {
            if self.audio.clock.playing {
                self.audio.pause();
            }
            self.swap_resets(preview);
        }
        let pending = staged && !promoted;
        let load = Load {
            loader,
            env: None,
            env_done: false,
            song_ready: true,
            song_handled: true,
            held_pcm,
            vivify: None,
            vivify_checked: false,
            vivify_done: false,
            vivify_map: false,
            session_seen: false,
            ready: false,
            started: false,
            drawn: false,
            shown: false,
            gesture: true,
            start_time: t,
            keep_song: true,
            watch: None,
            reload_at: None,
            finished: false,
            player_seen: false,
            player_req: None,
            map_view,
            swap: true,
            resume,
            score_id: None,
            song_note: None,
        };
        if pending {
            self.pending = Some(load);
        } else {
            self.load = Some(load);
            if promoted {
                self.check_unswap();
            }
        }
        self.event("open", json!({"preview": preview, "swap": true, "staged": pending, "promoted": promoted, "t": t}));
    }

    /// The per-load resets of a switch: the song, the spectrogram and the map's settings request (with the user's
    /// Revert / Apply) stay.
    fn swap_resets(&mut self, preview: bool) {
        self.loads += 1;
        self.serial += 1;
        self.skip = super::extras::IntroSkip::default();
        self.jd_new_load();
        let calls = self.applier.new_load(&self.settings, false);
        self.dispatch(calls);
        self.hits.reset(&mut self.audio);
        self.on_player(None);
        let calls = self.applier.set_preview(&self.settings, preview);
        self.dispatch(calls);
        let calls = self.cameras.set_preview(&mut self.settings, preview);
        self.dispatch(calls);
        if let Some(s) = &mut self.spectrum {
            s.0 = self.serial;
        }
    }

    // ---- the staged switch ----

    /// The playing load stays and gets the map zip back.
    pub(super) fn drop_pending(&mut self) {
        let Some(mut p) = self.pending.take() else {
            return;
        };
        self.player.stage_cancel();
        if let (Some(z), Some(l)) = (p.loader.take_zip(), self.load.as_mut()) {
            l.loader.give_zip(z);
        }
        self.event(
            "stageCancelled",
            json!({"preview": p.loader.is_preview(), "score": p.score_id}),
        );
    }

    /// Once per frame, every player call inside Player::stage_focus. A switch the player can't
    /// keep, or a failed one, becomes the load at once.
    pub(super) fn pending_tick(&mut self) {
        if self.pending.is_none() {
            return;
        }
        let t = self.current_time();
        let walls = self.zen_walls_code();
        let over = self.env_override();
        let Some(p) = self.pending.as_mut() else {
            return;
        };
        p.loader.now = Some(t);
        if !p.loader.started && p.loader.zen_walls.is_some() {
            p.loader.zen_walls = Some(walls);
        }
        self.player.stage_focus(true);
        p.loader.poll_replay(&mut self.player, &mut self.net);
        p.loader.poll_downloads(&mut self.player, &mut self.net);
        p.loader.step_setup(&mut self.player, super::SETUP_SLICE_MS);
        self.player.stage_focus(false);
        if p.env.is_none() {
            if let Some(scene) = p.loader.environment.clone() {
                let pack = p
                    .loader
                    .env_override
                    .clone()
                    .or(over)
                    .unwrap_or_else(|| self.data.pack_of(&scene));
                p.env = Some(pack.clone());
                p.loader.mark("environment");
                self.start_env(&pack);
            }
        }
        let Some(p) = self.pending.as_mut() else {
            return;
        };
        if !p.env_done && p.env.is_some() && self.env_loading.is_none() && self.loaded_env == p.env
        {
            p.env_done = true;
            p.loader.mark("envLoaded");
        }
        self.check_pending();
    }

    /// A staged switch's reply, its player calls focused on it; returns replies that aren't its.
    pub(super) fn pending_reply(&mut self, r: crate::net::Reply) -> Option<crate::net::Reply> {
        let Some(p) = self.pending.as_mut().filter(|p| p.loader.wants(r.id)) else {
            return Some(r);
        };
        self.player.stage_focus(true);
        p.loader.on_reply(&mut self.player, &mut self.net, r);
        self.player.stage_focus(false);
        self.check_pending();
        None
    }

    fn check_pending(&mut self) {
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.loader.unswapped || p.loader.failed.is_some())
        {
            self.promote();
        }
    }

    /// A staged switch that can't be made beside the playing load replaces it, as a fresh load.
    fn promote(&mut self) {
        let t = self.current_time();
        let Some(mut p) = self.pending.take() else {
            return;
        };
        self.player.stage_cancel();
        p.loader.staged = false;
        p.loader.now = None;
        p.start_time = t;
        p.loader.start_time = t;
        if self.audio.clock.playing {
            self.audio.pause();
        }
        let preview = p.loader.is_preview();
        let (unswapped, failed) = (p.loader.unswapped, p.loader.failed.clone());
        self.load = Some(p);
        self.swap_resets(preview);
        self.event(
            "promoted",
            json!({"t": t, "unswapped": unswapped, "failed": failed}),
        );
        self.check_unswap();
    }

    /// Before the frame it draws: once the staged session, the environment and the objects are in and the replay's
    /// frames reach the song's time + SWAP_LEAD, the session is swapped in and plays on at the song's time.
    pub(super) fn try_commit(&mut self) {
        let Some(p) = &self.pending else { return };
        if p.loader.session.is_none() || !p.env_done || !self.objects_loaded {
            return;
        }
        let t = self.current_time();
        self.player.stage_focus(true);
        let status: Value =
            serde_json::from_str(&self.player.replay_status()).unwrap_or(Value::Null);
        self.player.stage_focus(false);
        let covered = status["framesComplete"].as_bool() == Some(true)
            || status["lastFrameTime"]
                .as_f64()
                .is_some_and(|l| l >= t + SWAP_LEAD);
        if !covered {
            return;
        }
        let at = std::time::Instant::now();
        let json = match self.player.stage_commit() {
            Ok(Some(j)) => j,
            Ok(None) => return,
            Err(e) => {
                // The switch fails as a load does.
                if let Some(p) = self.pending.as_mut() {
                    p.loader.failed = Some(format!("This map does not play: {}", e.0));
                }
                self.promote();
                return;
            }
        };
        let commit_ms = (at.elapsed().as_secs_f64() * 10000.0).round() / 10.0;
        let Some(mut p) = self.pending.take() else {
            return;
        };
        let (prev_started, prev_gesture) = self
            .load
            .as_ref()
            .map_or((false, false), |l| (l.started, l.gesture));
        p.loader.staged = false;
        p.loader.now = None;
        p.loader.session = Some(serde_json::from_str(&json).unwrap_or(Value::Null));
        p.loader.mark("committed");
        p.start_time = t;
        p.resume = false;
        let held = self.opts.held.is_some();
        if prev_started && !held {
            p.started = true;
            p.ready = true;
        } else if !prev_started {
            // The load before it waited for a click: this one waits too.
            p.keep_song = false;
            p.gesture = prev_gesture;
        }
        let preview = p.loader.is_preview();
        let zen = p.loader.zen_walls.is_some();
        let started = p.started;
        let marks = p.loader.marks.clone();
        self.load = Some(p);
        self.swap_resets(preview);
        // The Notes choice changed while it was staged (Auto-cut <-> Pass-through stays in a session).
        if preview && !zen && self.player.preview_mode() != Some(self.pass_through) {
            self.player.set_preview_pass_through(self.pass_through);
        }
        self.event("committed", json!({"t": t, "commitMs": commit_ms, "started": started, "preview": preview, "marks": marks}));
        self.session_hooks();
        if started {
            self.hits.resync();
            self.event("playback", json!({"marks": self.load.as_ref().map(|l| l.loader.marks.clone()), "swap": true, "staged": true}));
        }
    }

    /// The staged switch: "preview", the score's id, or "" while its score is not known yet.
    pub(super) fn switching(&self) -> Option<String> {
        let p = self.pending.as_ref()?;
        Some(if p.loader.is_preview() {
            "preview".to_owned()
        } else {
            p.score_id.clone().unwrap_or_default()
        })
    }

    // ---- the Notes choice and Zen Mode's walls ----

    pub(super) fn zen_walls_code(&self) -> u32 {
        bsr_shell::query::zen_walls_code(self.settings.get("zenWalls").and_then(Json::as_str))
    }

    /// "cut", "pass" or "zen".
    pub fn notes_choice(&self) -> &'static str {
        if self.zen {
            "zen"
        } else if self.pass_through {
            "pass"
        } else {
            "cut"
        }
    }

    /// Auto-cut <-> Pass-through stays in the session; into or out of Zen Mode the level is another one, set up again
    /// on the kept map.
    pub fn set_notes(&mut self, choice: &str) {
        let zen = choice == "zen";
        if !zen {
            self.pass_through = choice == "pass";
        }
        let changed = zen != self.zen;
        self.zen = zen;
        self.event(
            "notes",
            json!({"choice": self.notes_choice(), "reload": changed}),
        );
        if !changed {
            let on = self.pass_through;
            return self.set_pass_through(on);
        }
        self.zen_reload();
    }

    /// The preview's session again at the song's time, as a map-view switch on the kept map (no hash needed); a map
    /// still loading loads anew.
    pub(super) fn zen_reload(&mut self) {
        let from = self
            .pending
            .as_ref()
            .filter(|p| p.loader.is_preview())
            .or(self.load.as_ref());
        let Some(l) = from.filter(|l| l.loader.is_preview()) else {
            return;
        };
        let Source::Preview { map, .. } = l.loader.source.clone() else {
            return;
        };
        let (mode, difficulty) = (l.loader.mode.clone(), l.loader.difficulty.clone());
        let source = Source::Preview {
            map,
            mode: Some(mode),
            difficulty: Some(difficulty),
            pass_through: self.pass_through,
        };
        let swap = !self.opts.no_swap
            && self
                .load
                .as_ref()
                .is_some_and(|l| l.loader.map_ready && l.song_ready);
        let t = self.current_time();
        if swap {
            self.open_swap(source, t);
        } else {
            let gesture = self.load.as_ref().is_some_and(|l| l.gesture);
            self.open(source);
            if let Some(l) = &mut self.load {
                l.start_time = t;
                l.loader.start_time = t;
                l.gesture |= gesture;
            }
        }
    }

    /// A Zen preview playing other walls, or staged, sets its session up again.
    pub(super) fn zen_walls_changed(&mut self) {
        let staged = self.pending.as_ref().is_some_and(|p| p.loader.is_preview());
        let l = if staged {
            self.pending.as_ref()
        } else {
            self.load.as_ref()
        };
        if !l.is_some_and(|l| l.loader.is_preview()) || !self.zen {
            return;
        }
        if staged {
            return self.zen_reload();
        }
        if self
            .player
            .preview_zen()
            .is_some_and(|w| w != self.zen_walls_code())
        {
            self.zen_reload();
        }
    }

    /// The player could not keep the map, so the load goes on as a fresh one.
    pub(super) fn check_unswap(&mut self) {
        let Some(l) = &mut self.load else { return };
        if !l.swap || !l.loader.unswapped {
            return;
        }
        l.swap = false;
        l.keep_song = false;
        l.song_ready = false;
        l.song_handled = false;
        l.resume = false;
        self.vivify_content = None;
        self.map_settings_new_load();
        self.event("unswap", json!({}));
        if self.opts.held.is_none() && self.opts.bench.is_none() {
            self.env_load_show(true);
        }
    }
}
