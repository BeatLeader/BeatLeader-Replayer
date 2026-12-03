//! Playlists (web/playlist.js; the pure part in bsr_shell::playlist): BeatLeader's (public ones, without the login),
//! .bplist / .bsorlist files (a map playlist plays each map's picked BeatLeader score), and the app's own .bplist files
//! made by "Add to playlist" (the page's own playlists are BeatLeader's, after the login).

use std::path::PathBuf;
use std::sync::Arc;

use bsr_shell::json::Json;
use bsr_shell::playlist::{self as pl, Bplist, MapItem};
use serde_json::{json, Value};

use super::App;
use crate::load::Source;
use crate::net::{Cache, Reply};

const AUTOPLAY_DELAY: f64 = 5.0;
const LOCAL_SCORES: u32 = 10;
const MAX_SKIPPED: usize = 30;

/// A map's difficulty with its score, or a replay item itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub difficulty: String,
    pub mode: String,
    pub score_id: Option<String>,
    pub player: String,
    pub accuracy: Option<f64>,
    pub song: String,
    /// An attempt's replay URL: attempts have no score page and play by their link.
    pub link: Option<String>,
}

impl Entry {
    fn key(&self) -> String {
        format!("{}/{}", self.difficulty, self.mode)
    }

    /// A score, or an attempt's replay; the item's hidden flag apart.
    pub fn playable(&self) -> bool {
        self.score_id.is_some() || self.link.is_some()
    }

    /// The score's id, else the replay's link.
    fn what(&self) -> Option<String> {
        self.score_id.clone().or_else(|| self.link.clone())
    }
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub hash: String,
    pub song: String,
    pub sub: String,
    /// The panel draws no covers yet.
    #[allow(dead_code)]
    pub cover_url: String,
    /// The difficulties a map playlist names, known before its entries.
    pub difficulties: Vec<(String, String)>,
    /// None: a map item not loaded yet.
    pub entries: Option<Vec<Entry>>,
    pub loading: bool,
    pub hidden: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PlaylistView {
    pub title: String,
    pub author: String,
    pub description: String,
    pub status: String,
    pub error: bool,
    pub items: Vec<Item>,
    pub current: Option<(usize, Option<String>)>,
    pub countdown: Option<u32>,
    pub own: bool,
    pub can_next: bool,
    pub can_prev: bool,
    /// A map playlist: its difficulties choice shows.
    pub maps: bool,
    /// playlistDifficulties
    pub difficulties: String,
}

/// The app's own playlists: (file, title, maps).
#[derive(Clone, Debug, Default)]
pub struct OwnPlaylists {
    pub list: Vec<(PathBuf, String, usize)>,
}

enum Req {
    Info,
    Replays,
    /// A remote map playlist's scores for these items.
    Scores(Vec<String>),
    /// A map item's leaderboards by hash, then a leaderboard's scores.
    Boards(String),
    Board {
        item: String,
        difficulty: String,
        mode: String,
        song: String,
    },
}

#[derive(Default)]
pub(super) struct PlaylistState {
    pub active: bool,
    /// BeatLeader's id / guid, or "local".
    id: String,
    path: Option<PathBuf>,
    pub own: bool,
    title: String,
    author: String,
    description: String,
    maps: bool,
    items: Vec<Item>,
    pub current: Option<(usize, Option<String>)>,
    status: (String, bool),
    reqs: Vec<(u64, Req)>,
    info: Option<Value>,
    /// The score the playlist opened: a load of another one leaves the panel.
    playing: Option<String>,
    /// A step waiting for entries: (direction, item, skipped).
    pending: Option<(i32, usize, usize)>,
    countdown: Option<std::time::Instant>,
    /// ?playlist= with a score: marked when the playlist comes in.
    pub want_score: Option<String>,
    /// 'top' / 'all' on a remote item with picks: its /scores entries, kept while its map's boards come.
    served: std::collections::HashMap<String, Vec<Entry>>,
    /// Each item's boards in the mode's order; its entries are sorted by them once in.
    order: std::collections::HashMap<String, Vec<String>>,
}

/// /leaderboards/hash/<hash> per hash for the app's life (Null: not on BeatLeader).
static BOARDS: std::sync::Mutex<Option<std::collections::HashMap<String, Value>>> =
    std::sync::Mutex::new(None);

fn boards_cached(hash: &str) -> Option<Value> {
    BOARDS.lock().ok()?.as_ref()?.get(hash).cloned()
}

/// BeatLeader playlists by numeric id or guid.
fn playlist_url(id: &str) -> String {
    let api = bsr_shell::sources::api_url("replayx.beatleader.com");
    let guid = !id.bytes().all(|c| c.is_ascii_digit());
    if guid {
        format!("{api}/v2/playlist/guid/{id}")
    } else {
        format!("{api}/v2/playlist/{id}")
    }
}

/// The boards a map plays under playlistDifficulties: 'all' every board in play order (Standard first, then by mode id, easiest first),
/// 'playlist' the picked (difficulty, characteristic) ones in that order (none picked: as 'top'), 'top' the hardest
/// (Standard first, highest value, lowest mode id).
fn mode_boards(boards: &[Value], picked: &[(String, String)], mode: &str) -> Vec<Value> {
    let d = |b: &Value| {
        (
            if b["difficulty"]["modeName"] == "Standard" {
                0
            } else {
                1
            },
            b["difficulty"]["mode"].as_i64().unwrap_or(0),
            b["difficulty"]["value"].as_i64().unwrap_or(0),
        )
    };
    let mut play = boards.to_vec();
    play.sort_by_key(|b| d(b));
    if mode == "all" {
        return play;
    }
    if mode == "playlist" && !picked.is_empty() {
        let key = |b: &Value| {
            format!(
                "{}/{}",
                s(&b["difficulty"]["difficultyName"]).to_lowercase(),
                s(&b["difficulty"]["modeName"]).to_lowercase()
            )
        };
        let wanted: Vec<String> = picked
            .iter()
            .map(|(n, c)| {
                format!(
                    "{}/{}",
                    n.to_lowercase(),
                    if c.is_empty() {
                        "standard".into()
                    } else {
                        c.to_lowercase()
                    }
                )
            })
            .collect();
        return play
            .into_iter()
            .filter(|b| wanted.contains(&key(b)))
            .collect();
    }
    let mut hard = boards.to_vec();
    hard.sort_by_key(|b| {
        let (st, m, v) = d(b);
        (st, -v, m)
    });
    hard.truncate(1);
    hard
}

fn s(v: &Value) -> String {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
        .or_else(|| v.as_i64().map(|n| n.to_string()))
        .unwrap_or_default()
}

fn entry_of(v: &Value) -> Entry {
    let lb = &v["leaderboard"];
    Entry {
        difficulty: if v["difficulty"].is_null() {
            s(&lb["difficultyName"])
        } else {
            s(&v["difficulty"])
        },
        mode: if v["mode"].is_null() {
            s(&lb["modeName"])
        } else {
            s(&v["mode"])
        },
        score_id: Some(s(&v["scoreId"])).filter(|x| !x.is_empty()),
        player: s(&v["player"]["name"]),
        accuracy: v["accuracy"].as_f64(),
        song: s(&lb["songName"]),
        link: v["replay"]
            .as_str()
            .filter(|r| r.starts_with("https://"))
            .map(str::to_owned),
    }
}

/// A .bsorlist's replay, as the API's /replays item.
fn item_of_replay(r: pl::ReplayItem) -> Item {
    let entry = Entry {
        difficulty: r.difficulty.clone(),
        mode: r.mode.clone(),
        score_id: r.score_id.clone(),
        player: r.player.as_ref().map(|p| p.1.clone()).unwrap_or_default(),
        accuracy: None,
        song: r.song_name.clone(),
        link: if r.score_id.is_none() {
            r.replay.clone()
        } else {
            None
        },
    };
    Item {
        id: r.id.to_string(),
        hash: r.hash.clone().unwrap_or_default(),
        song: r.song_name,
        sub: r.mapper,
        cover_url: r.cover_image.unwrap_or_default(),
        difficulties: vec![(r.difficulty, r.mode)],
        entries: Some(vec![entry]),
        loading: false,
        hidden: r.hidden,
    }
}

impl App {
    fn playlists_dir(&self) -> PathBuf {
        let base = self
            .settings_path
            .as_ref()
            .and_then(|p| p.parent().map(PathBuf::from))
            .or_else(|| crate::platform::user_dirs().config)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("playlists")
    }

    pub(super) fn own_playlists(&self) -> OwnPlaylists {
        let mut list = Vec::new();
        if let Ok(rd) = std::fs::read_dir(self.playlists_dir()) {
            for e in rd.flatten() {
                let p = e.path();
                if !p
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("bplist"))
                {
                    continue;
                }
                let name = p
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if let Ok(Bplist::Local { title, items, .. }) = std::fs::read_to_string(&p)
                    .map_err(|e| e.to_string())
                    .and_then(|t| pl::read_bplist(&t, &name))
                {
                    list.push((p, title, items.len()));
                }
            }
        }
        list.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        OwnPlaylists { list }
    }

    fn pl_status(&mut self, text: &str, error: bool) {
        self.playlist.status = (text.to_owned(), error);
        if !text.is_empty() {
            self.event("playlist", json!({"status": text, "error": error}));
        }
    }

    /// open(playlistId)
    pub(super) fn playlist_open(&mut self, id: &str) {
        let id = id.trim().to_lowercase();
        self.playlist = PlaylistState {
            active: true,
            id: id.clone(),
            want_score: self.playlist.want_score.take(),
            ..Default::default()
        };
        self.pl_status("Loading the playlist...", false);
        let path = playlist_url(&id);
        let r = self.net.get(&path, Cache::None, false);
        self.playlist.reqs.push((r, Req::Info));
        let r = self.net.get(&format!("{path}/replays"), Cache::None, false);
        self.playlist.reqs.push((r, Req::Replays));
        self.event("playlistOpen", json!({"id": id}));
    }

    /// A .bplist file: a BeatLeader playlist by its syncURL, else a local map playlist (openLocal).
    pub(super) fn playlist_open_file(&mut self, path: &std::path::Path, own: bool) {
        let name = path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        match std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|t| pl::read_bplist(&t, &name))
        {
            Ok(Bplist::Remote(id)) => self.playlist_open(&id),
            Ok(Bplist::Replays {
                title,
                author,
                description,
                items,
                ..
            }) => {
                let items: Vec<Item> = items.into_iter().map(item_of_replay).collect();
                self.playlist = PlaylistState {
                    active: true,
                    id: "local".into(),
                    path: Some(path.to_path_buf()),
                    own,
                    title,
                    author,
                    description,
                    maps: false,
                    items,
                    ..Default::default()
                };
                let hidden = self.playlist.items.iter().filter(|i| i.hidden).count();
                self.event("playlistOpen", json!({"file": path.display().to_string(), "items": self.playlist.items.len(), "hidden": hidden, "replays": true}));
                self.playlist_go(1);
            }
            Ok(Bplist::Local {
                title,
                author,
                description,
                items,
                ..
            }) => {
                let items = items.into_iter().map(|m| self.item_of_map(m)).collect();
                self.playlist = PlaylistState {
                    active: true,
                    id: "local".into(),
                    path: Some(path.to_path_buf()),
                    own,
                    title,
                    author,
                    description,
                    maps: true,
                    items,
                    ..Default::default()
                };
                self.event(
                    "playlistOpen",
                    json!({"file": path.display().to_string(), "items": self.playlist.items.len()}),
                );
                self.playlist_go(1);
            }
            Err(e) => {
                self.playlist = PlaylistState {
                    active: true,
                    ..Default::default()
                };
                self.pl_status(&format!("Couldn't read the playlist: {e}"), true);
            }
        }
    }

    fn item_of_map(&self, m: MapItem) -> Item {
        // A score added with its map is the item's one entry.
        let entries = m.score_id.as_ref().map(|id| {
            let (d, mo) = m.difficulties.first().cloned().unwrap_or_default();
            vec![Entry {
                difficulty: d,
                mode: mo,
                score_id: Some(id.clone()),
                player: String::new(),
                accuracy: None,
                song: m.song_name.clone(),
                link: None,
            }]
        });
        Item {
            id: m.id.to_string(),
            cover_url: format!("https://cdn.beatsaver.com/{}.jpg", m.hash),
            hash: m.hash,
            song: m.song_name,
            sub: m.level_author_name,
            difficulties: m.difficulties,
            entries,
            loading: false,
            hidden: false,
        }
    }

    pub(super) fn playlist_reply(&mut self, reply: &Reply) -> bool {
        let Some(k) = self.playlist.reqs.iter().position(|(r, _)| *r == reply.id) else {
            return false;
        };
        let (_, what) = self.playlist.reqs.remove(k);
        let data = reply
            .result
            .as_ref()
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(b).ok());
        let status = reply.result.as_ref().err().and_then(|e| e.status);
        match what {
            Req::Info => match data {
                Some(d) => {
                    self.playlist.maps = d["type"].as_str() == Some("maps");
                    self.playlist.title = s(&d["title"]);
                    self.playlist.author = s(&d["owner"]["name"]);
                    self.playlist.description = s(&d["description"]);
                    if self.playlist.maps {
                        self.playlist.items = d["items"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .map(|i| {
                                        let hash = s(&i["hash"]).to_lowercase();
                                        let difficulties = i["difficulties"]
                                            .as_array()
                                            .map(|a| {
                                                a.iter()
                                                    .map(|d| {
                                                        (s(&d["name"]), s(&d["characteristic"]))
                                                    })
                                                    .collect()
                                            })
                                            .unwrap_or_default();
                                        Item {
                                            id: s(&i["id"]),
                                            cover_url: format!(
                                                "https://cdn.beatsaver.com/{hash}.jpg"
                                            ),
                                            hash,
                                            song: s(&i["songName"]).trim().to_owned(),
                                            sub: s(&i["levelAuthorName"]),
                                            difficulties,
                                            entries: None,
                                            loading: false,
                                            hidden: false,
                                        }
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                    }
                    self.playlist.info = Some(d);
                    self.pl_loaded();
                }
                None => {
                    let text = match status {
                        Some(401) => "This playlist is private. If it was shared with you, log in on BeatLeader.",
                        Some(404) => "Playlist not found.",
                        _ => "Couldn't load the playlist.",
                    };
                    self.pl_status(text, true);
                }
            },
            Req::Replays => {
                if let Some(a) = data.as_ref().and_then(|d| {
                    d.as_array()
                        .cloned()
                        .or_else(|| d["items"].as_array().cloned())
                }) {
                    if !self.playlist.maps {
                        self.playlist.items = a
                            .iter()
                            .map(|i| {
                                let lb = &i["leaderboard"];
                                let e = entry_of(i);
                                Item {
                                    id: s(&i["id"]),
                                    hash: s(&lb["songHash"]).to_lowercase(),
                                    song: s(&lb["songName"]),
                                    sub: s(&lb["mapper"]),
                                    cover_url: s(&lb["coverImage"]),
                                    difficulties: vec![(e.difficulty.clone(), e.mode.clone())],
                                    hidden: i["hidden"].as_bool().unwrap_or(false),
                                    entries: Some(vec![e]),
                                    loading: false,
                                }
                            })
                            .collect();
                        self.pl_loaded();
                    }
                }
            }
            Req::Scores(ids) => {
                let list: Vec<Value> = data.and_then(|d| d.as_array().cloned()).unwrap_or_default();
                let mode = self.difficulty_mode();
                let mut boards_for = Vec::new();
                for id in ids {
                    if let Some(it) = self.playlist.items.iter_mut().find(|i| i.id == id) {
                        let entries: Vec<Entry> = list
                            .iter()
                            .filter(|e| s(&e["itemId"]) == id)
                            .map(entry_of)
                            .collect();
                        // 'top' / 'all' on an item with picks: /scores gave its picks only; its map's boards next.
                        if mode != "playlist" && !it.difficulties.is_empty() && !it.hash.is_empty()
                        {
                            self.playlist.served.insert(id.clone(), entries);
                            boards_for.push(id);
                            continue;
                        }
                        it.entries = Some(entries);
                        it.loading = false;
                    }
                }
                for id in boards_for {
                    self.pl_boards(&id);
                }
                self.pl_continue();
            }
            Req::Boards(item) => {
                let hash = self
                    .playlist
                    .items
                    .iter()
                    .find(|i| i.id == item)
                    .map(|i| i.hash.clone())
                    .unwrap_or_default();
                if status.is_none_or(|c| c == 404) {
                    if let Ok(mut cache) = BOARDS.lock() {
                        cache
                            .get_or_insert_with(Default::default)
                            .insert(hash, data.clone().unwrap_or(Value::Null));
                    }
                }
                self.pl_boards_in(&item, data);
            }
            Req::Board {
                item,
                difficulty,
                mode,
                song,
            } => {
                let pick = self.playlist_pick();
                let scores: Vec<Json> = data
                    .as_ref()
                    .and_then(|d| d["scores"].as_array())
                    .map(|a| {
                        a.iter()
                            .map(|v| bsr_shell::json::parse(&v.to_string()).unwrap_or(Json::Null))
                            .collect()
                    })
                    .unwrap_or_default();
                let score = pl::pick_score(&scores, &pick).cloned();
                let more = self
                    .playlist
                    .reqs
                    .iter()
                    .any(|(_, r)| matches!(r, Req::Board { item: i, .. } if *i == item));
                if let Some(it) = self.playlist.items.iter_mut().find(|i| i.id == item) {
                    let e = Entry {
                        difficulty,
                        mode,
                        score_id: score
                            .as_ref()
                            .and_then(|s| s.get("id"))
                            .map(Json::to_js_string),
                        player: score
                            .as_ref()
                            .and_then(|s| s.get("player"))
                            .and_then(|p| p.get("name"))
                            .map(Json::to_js_string)
                            .unwrap_or_default(),
                        accuracy: score
                            .as_ref()
                            .and_then(|s| s.get("accuracy"))
                            .and_then(Json::as_f64),
                        song,
                        link: None,
                    };
                    it.entries.get_or_insert_with(Vec::new).push(e);
                    if !more {
                        it.loading = false;
                        // The replies come in the network's order: back to the boards' order.
                        if let (Some(order), Some(es)) =
                            (self.playlist.order.get(&item), it.entries.as_mut())
                        {
                            es.sort_by_key(|e| {
                                order
                                    .iter()
                                    .position(|k| k.eq_ignore_ascii_case(&e.key()))
                                    .unwrap_or(usize::MAX)
                            });
                        }
                    }
                }
                if !more {
                    self.pl_continue();
                }
            }
        }
        true
    }

    /// 'top' | 'playlist' | 'all' (else 'top').
    fn difficulty_mode(&self) -> String {
        let m = self
            .settings
            .get("playlistDifficulties")
            .map(Json::to_js_string)
            .unwrap_or_default();
        if m == "playlist" || m == "all" {
            m
        } else {
            "top".into()
        }
    }

    fn playlist_pick(&self) -> String {
        self.settings
            .get("playlistPick")
            .map(Json::to_js_string)
            .unwrap_or_else(|| "nomods".into())
    }

    /// The item's map boards, from the cache or asked for.
    fn pl_boards(&mut self, item: &str) {
        let hash = self
            .playlist
            .items
            .iter()
            .find(|i| i.id == item)
            .map(|i| i.hash.clone())
            .unwrap_or_default();
        if let Some(d) = boards_cached(&hash) {
            self.pl_boards_in(item, Some(d).filter(|d| !d.is_null()));
            return;
        }
        let api = bsr_shell::sources::api_url("replayx.beatleader.com");
        let r = self.net.get(
            &format!("{api}/leaderboards/hash/{hash}"),
            Cache::Mutable,
            false,
        );
        self.playlist.reqs.push((r, Req::Boards(item.to_owned())));
    }

    /// The mode's boards, each the server's entry where /scores returned it, else scored here.
    fn pl_boards_in(&mut self, item: &str, data: Option<Value>) {
        let mode = self.difficulty_mode();
        let served = self.playlist.served.remove(item);
        let Some(it) = self.playlist.items.iter_mut().find(|i| i.id == item) else {
            return;
        };
        let Some(d) = data else {
            // Not on BeatLeader: a remote item's server entries, else none.
            it.hidden = served.is_none();
            it.entries = Some(served.unwrap_or_default());
            it.loading = false;
            self.pl_continue();
            return;
        };
        let song = s(&d["song"]["name"]);
        let boards = d["leaderboards"].as_array().cloned().unwrap_or_default();
        let picked = if served.is_some() {
            Vec::new()
        } else {
            it.difficulties.clone()
        };
        let boards = mode_boards(&boards, &picked, &mode);
        let key = |l: &Value| {
            format!(
                "{}/{}",
                s(&l["difficulty"]["difficultyName"]),
                s(&l["difficulty"]["modeName"])
            )
        };
        self.playlist
            .order
            .insert(item.to_owned(), boards.iter().map(key).collect());
        let mut entries = Vec::new();
        let mut ask = Vec::new();
        for l in boards {
            match served
                .as_ref()
                .and_then(|es| es.iter().find(|e| e.key().eq_ignore_ascii_case(&key(&l))))
            {
                Some(e) => entries.push(e.clone()),
                None => ask.push(l),
            }
        }
        it.entries = Some(entries);
        if ask.is_empty() {
            it.loading = false;
            self.pl_continue();
            return;
        }
        let api = bsr_shell::sources::api_url("replayx.beatleader.com");
        for l in ask {
            let r = self.net.get(
                &format!(
                    "{api}/leaderboard/{}?page=1&count={LOCAL_SCORES}",
                    s(&l["id"])
                ),
                Cache::Mutable,
                false,
            );
            self.playlist.reqs.push((
                r,
                Req::Board {
                    item: item.to_owned(),
                    difficulty: s(&l["difficulty"]["difficultyName"]),
                    mode: s(&l["difficulty"]["modeName"]),
                    song: song.clone(),
                },
            ));
        }
    }

    /// onLoaded: the opened score's item is marked, else the first playable one plays.
    fn pl_loaded(&mut self) {
        self.pl_status("", false);
        let want = self
            .playlist
            .want_score
            .take()
            .or_else(|| self.playlist.playing.clone());
        if let Some(sid) = want {
            if let Some(i) = self.playlist.items.iter().position(|it| {
                it.entries
                    .as_ref()
                    .is_some_and(|e| e.iter().any(|e| e.score_id.as_deref() == Some(&sid)))
            }) {
                let key = self.playlist.items[i]
                    .entries
                    .as_ref()
                    .and_then(|e| e.iter().find(|e| e.score_id.as_deref() == Some(&sid)))
                    .map(Entry::key);
                self.playlist.current = Some((i, key));
                self.playlist.playing = Some(sid);
                return;
            }
            if self.playlist.maps {
                self.playlist.playing = Some(sid);
                return;
            }
        }
        if self.playlist.current.is_none() && self.playlist.pending.is_none() {
            self.playlist_go(1);
        }
    }

    /// loadEntries: a remote map playlist's /scores (three items at a time), a local one's leaderboards. True when the
    /// item's entries are in.
    fn pl_entries(&mut self, i: usize) -> bool {
        let Some(it) = self.playlist.items.get_mut(i) else {
            return true;
        };
        // An item whose boards are still being scored has part of its entries already.
        if it.loading {
            return false;
        }
        if it.entries.is_some() {
            return true;
        }
        it.loading = true;
        if self.playlist.id == "local" {
            let id = it.id.clone();
            self.pl_boards(&id);
        } else {
            let ids: Vec<String> = self.playlist.items[i..]
                .iter()
                .filter(|x| x.entries.is_none())
                .take(3)
                .map(|x| x.id.clone())
                .collect();
            for x in self
                .playlist
                .items
                .iter_mut()
                .filter(|x| ids.contains(&x.id))
            {
                x.loading = true;
            }
            let path = playlist_url(&self.playlist.id);
            let pick = self.playlist_pick();
            let all = self.difficulty_mode() == "all";
            let r = self.net.get(
                &format!(
                    "{path}/scores?itemIds={}&pick={pick}&allDifficulties={all}",
                    ids.join("%2C")
                ),
                Cache::None,
                false,
            );
            self.playlist.reqs.push((r, Req::Scores(ids)));
        }
        false
    }

    /// go / find: the next (+1) or previous (-1) playable entry, within the current item first. The search waits for
    /// items' entries as they come, skipping at most MAX_SKIPPED.
    pub(super) fn playlist_go(&mut self, dir: i32) {
        self.playlist.countdown = None;
        if let Some((i, Some(key))) = self.playlist.current.clone() {
            if let Some(es) = self.playlist.items.get(i).and_then(|it| it.entries.clone()) {
                if let Some(p) = es.iter().position(|e| e.key() == key) {
                    let mut k = p as i32 + dir;
                    while k >= 0 && (k as usize) < es.len() {
                        if es[k as usize].playable() {
                            self.playlist_play(i, Some(es[k as usize].key()));
                            return;
                        }
                        k += dir;
                    }
                }
            }
        }
        let start = match self.playlist.current {
            Some((i, _)) => i as i32 + dir,
            None if dir > 0 => 0,
            None => -1,
        };
        if start < 0 || start as usize >= self.playlist.items.len() {
            if self.playlist.items.is_empty() {
                self.pl_status("There are no replays to watch in this playlist.", true);
            }
            return;
        }
        self.playlist.pending = Some((dir, start as usize, 0));
        self.pl_continue();
    }

    fn pl_continue(&mut self) {
        let Some((dir, mut i, mut skipped)) = self.playlist.pending else {
            return;
        };
        while i < self.playlist.items.len() && skipped < MAX_SKIPPED {
            if !self.pl_entries(i) {
                self.playlist.pending = Some((dir, i, skipped));
                return;
            }
            let es = self.playlist.items[i].entries.clone().unwrap_or_default();
            let playable: Vec<&Entry> = es.iter().filter(|e| e.playable()).collect();
            if !self.playlist.items[i].hidden && !playable.is_empty() {
                let e = if dir > 0 {
                    playable[0]
                } else {
                    playable[playable.len() - 1]
                };
                let key = Some(e.key());
                self.playlist.pending = None;
                self.playlist_play(i, key);
                return;
            }
            skipped += 1;
            if dir < 0 && i == 0 {
                break;
            }
            i = (i as i32 + dir) as usize;
        }
        self.playlist.pending = None;
        if self.playlist.current.is_none() {
            self.pl_status("There are no replays to watch in this playlist.", true);
        }
    }

    /// playItem; the panel stays.
    pub(super) fn playlist_play(&mut self, i: usize, key: Option<String>) {
        let Some(it) = self.playlist.items.get(i) else {
            return;
        };
        let es = it.entries.clone().unwrap_or_default();
        let e = key
            .as_ref()
            .and_then(|k| es.iter().find(|e| e.key() == *k))
            .or_else(|| es.iter().find(|e| e.playable()));
        let Some(sid) = e.and_then(Entry::what) else {
            if !self.pl_entries(i) {
                self.playlist.pending = Some((1, i, 0));
            } else {
                self.pl_status("There is no score to watch on this map.", true);
            }
            return;
        };
        self.playlist.current = Some((i, e.map(Entry::key)));
        self.playlist.playing = Some(sid.clone());
        self.playlist.countdown = None;
        self.event(
            "playlistPlay",
            json!({"item": i, "score": sid, "entry": e.map(Entry::key)}),
        );
        let source = if e.is_some_and(|e| e.score_id.is_none()) {
            Source::Link(sid)
        } else {
            Source::Score(sid)
        };
        self.open_query(source, &bsr_shell::query::Params::default());
    }

    /// onReplayUnload: a load the playlist did not open leaves the panel.
    pub(super) fn playlist_note_open(&mut self, source: &Source) {
        if !self.playlist.active {
            return;
        }
        let ours = matches!(source, Source::Score(id) | Source::Link(id) if self.playlist.playing.as_deref() == Some(id.as_str()));
        if !ours {
            self.playlist.active = false;
            self.event("playlist", json!({"closed": "another load"}));
        }
    }

    /// startCountdown at a replay's end, then the step.
    pub(super) fn playlist_tick(&mut self) {
        if !self.playlist.active || self.playlist.playing.is_none() {
            return;
        }
        let finished = self.load.as_ref().is_some_and(|l| l.finished);
        if !finished {
            self.playlist.countdown = None;
            return;
        }
        if !self.settings.truthy("playlistAutoplay") || !self.pl_has_next() {
            return;
        }
        match self.playlist.countdown {
            None => {
                self.playlist.countdown = Some(std::time::Instant::now());
                self.event("playlistCountdown", json!({}));
            }
            Some(t) if t.elapsed().as_secs_f64() >= AUTOPLAY_DELAY => {
                self.playlist.countdown = None;
                self.playlist_go(1);
            }
            _ => {}
        }
    }

    fn pl_has_next(&self) -> bool {
        match &self.playlist.current {
            Some((i, _)) => {
                *i + 1 < self.playlist.items.len()
                    || self
                        .playlist
                        .items
                        .get(*i)
                        .and_then(|it| it.entries.as_ref())
                        .is_some_and(|es| es.len() > 1)
            }
            None => !self.playlist.items.is_empty(),
        }
    }

    pub(super) fn playlist_view(&self) -> Option<Arc<PlaylistView>> {
        let p = &self.playlist;
        if !p.active {
            return None;
        }
        let countdown = p
            .countdown
            .map(|t| (AUTOPLAY_DELAY - t.elapsed().as_secs_f64()).ceil().max(0.0) as u32);
        Some(Arc::new(PlaylistView {
            title: p.title.clone(),
            author: p.author.clone(),
            description: p.description.clone(),
            status: p.status.0.clone(),
            error: p.status.1,
            items: p.items.clone(),
            current: p.current.clone(),
            countdown,
            own: p.own,
            can_next: self.pl_has_next(),
            can_prev: p.current.as_ref().is_some_and(|(i, _)| *i > 0),
            maps: p.maps,
            difficulties: self.difficulty_mode(),
        }))
    }

    /// The map items' entries load again, the playing one's first.
    pub(super) fn playlist_difficulties_changed(&mut self) {
        if !self.playlist.maps {
            return;
        }
        for it in self.playlist.items.iter_mut() {
            // An own playlist's item added with its score keeps that entry.
            if it.loading
                || it.entries.as_ref().is_some_and(|e| {
                    e.len() == 1 && e[0].player.is_empty() && e[0].score_id.is_some()
                })
            {
                continue;
            }
            it.entries = None;
        }
        self.playlist.served.clear();
        self.playlist.order.clear();
        if let Some((i, _)) = self.playlist.current.clone() {
            self.pl_entries(i);
        }
    }

    /// The panel's ×: the playlist stays, inactive.
    pub(super) fn playlist_close(&mut self) {
        self.playlist.active = false;
    }

    // ---- the app's own playlists ----

    /// "Add to playlist": a map with its difficulty (and the score when a replay was added) into `file`, or a new
    /// playlist named `new`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn playlist_add(
        &mut self,
        file: Option<PathBuf>,
        new: Option<String>,
        hash: &str,
        song: &str,
        mapper: &str,
        difficulty: &str,
        mode: &str,
        score: Option<String>,
    ) {
        let dir = self.playlists_dir();
        let _ = std::fs::create_dir_all(&dir);
        let (path, title, author, description, mut items) = match file {
            Some(p) => match std::fs::read_to_string(&p)
                .map_err(|e| e.to_string())
                .and_then(|t| pl::read_bplist(&t, ""))
            {
                Ok(Bplist::Local {
                    title,
                    author,
                    description,
                    items,
                    ..
                }) => (p, title, author, description, items),
                _ => {
                    self.notify("That playlist could not be read", "list");
                    return;
                }
            },
            None => {
                let title = new
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| "My playlist".into())
                    .trim()
                    .to_owned();
                let stem: String = title
                    .chars()
                    .map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c })
                    .collect();
                let mut p = dir.join(format!("{stem}.bplist"));
                let mut k = 2;
                while p.exists() {
                    p = dir.join(format!("{stem} ({k}).bplist"));
                    k += 1;
                }
                (
                    p,
                    title,
                    "BeatLeader Replays".into(),
                    String::new(),
                    Vec::new(),
                )
            }
        };
        let difficulties = if difficulty.is_empty() {
            Vec::new()
        } else {
            vec![(
                difficulty.to_owned(),
                if mode.is_empty() {
                    "Standard".to_owned()
                } else {
                    mode.to_owned()
                },
            )]
        };
        if items.iter().any(|i| {
            i.hash == hash.to_lowercase() && i.difficulties == difficulties && i.score_id == score
        }) {
            self.notify(&format!("Already in \"{title}\""), "list");
            return;
        }
        items.push(MapItem {
            id: items.len() + 1,
            hash: hash.to_lowercase(),
            key: None,
            song_name: song.to_owned(),
            level_author_name: mapper.to_owned(),
            difficulties,
            score_id: score.clone(),
        });
        match std::fs::write(
            &path,
            pl::write_bplist(&title, &author, &description, &items),
        ) {
            Ok(()) => {
                self.notify(&format!("Added to \"{title}\""), "list");
                self.event("playlistAdd", json!({"file": path.display().to_string(), "hash": hash, "difficulty": difficulty, "score": score, "items": items.len()}));
                if self.playlist.path.as_ref() == Some(&path) {
                    let it = self.item_of_map(items.last().cloned().unwrap());
                    self.playlist.items.push(it);
                }
            }
            Err(e) => self.notify(&format!("Not added: {e}"), "list"),
        }
    }

    /// A My maps card by its SongCore hash, without a difficulty: the hardest Standard one plays.
    pub(super) fn playlist_add_folder(
        &mut self,
        file: Option<PathBuf>,
        new: Option<String>,
        dir: &std::path::Path,
    ) {
        let Some(hash) = super::mapview::folder_hash(dir) else {
            self.notify("That folder holds no map", "list");
            return;
        };
        let info = crate::load::find_file(dir, "Info.dat")
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok())
            .unwrap_or(Value::Null);
        let song = info["_songName"]
            .as_str()
            .or(info["song"]["title"].as_str())
            .unwrap_or("")
            .to_owned();
        let mapper = info["_levelAuthorName"]
            .as_str()
            .or(info["beatmapAuthors"]["mappers"][0].as_str())
            .unwrap_or("")
            .to_owned();
        self.playlist_add(file, new, &hash, &song, &mapper, "", "", None);
    }

    pub(super) fn playlist_remove(&mut self, i: usize) {
        let Some(path) = self.playlist.path.clone().filter(|_| self.playlist.own) else {
            return;
        };
        let Ok(Bplist::Local {
            title,
            author,
            description,
            mut items,
            ..
        }) = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| pl::read_bplist(&t, ""))
        else {
            return;
        };
        if i < items.len() {
            items.remove(i);
            let _ = std::fs::write(
                &path,
                pl::write_bplist(&title, &author, &description, &items),
            );
            self.playlist.items.remove(i);
            if let Some((c, _)) = &mut self.playlist.current {
                if *c == i {
                    self.playlist.current = None;
                } else if *c > i {
                    *c -= 1;
                }
            }
            self.event("playlistRemove", json!({"item": i, "left": items.len()}));
        }
    }

    /// What "Add to playlist" adds for the current load.
    pub(super) fn add_target_current(&self) -> Option<crate::ui::AddTarget> {
        let l = self.load.as_ref()?;
        let hash = l.loader.map_hash.clone().or_else(|| self.map_view_hash())?;
        let s = l.loader.session.as_ref();
        let str_of = |k: &str| s.and_then(|s| s[k].as_str()).unwrap_or("").to_owned();
        let score = l
            .loader
            .score
            .as_ref()
            .and_then(super::extras::score_id)
            .or_else(|| l.score_id.clone())
            .filter(|_| !l.loader.is_preview());
        Some(crate::ui::AddTarget {
            hash,
            song: str_of("songName"),
            mapper: str_of("levelAuthorName"),
            difficulty: l.loader.difficulty.clone(),
            mode: if l.loader.mode.is_empty() {
                "Standard".into()
            } else {
                l.loader.mode.clone()
            },
            score,
        })
    }
}
