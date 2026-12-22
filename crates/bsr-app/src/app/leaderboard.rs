//! The map view's leaderboard.

use std::collections::HashMap;
use std::sync::Arc;

use bsr_shell_core::json::Json;
use bsr_shell_core::loading::{is_other_replay, Score};
use bsr_shell_core::sources;
use bsr_shell_library::leaderboard::{self, ScoreRow};
use serde::Deserialize;
use serde_json::json;

use super::{image_host_allowed, App};
use crate::net::{json, Cache, Reply};
use crate::ui::mapview::{LbRow, LbState, MapViewUi};

const KEEP_MS: f64 = 5.0 * 60_000.0;

enum BoardId {
    Loading,
    Found(Option<String>),
    Failed,
}

enum Page {
    Loading,
    Rows(Vec<LbRow>, u32),
    Failed,
}

enum Request {
    Id(String),
    Page(String, u32),
    Avatar(String),
    Score(String),
    Replay,
}

#[derive(Default)]
pub(super) struct Leaderboards {
    /// By "hash|difficulty|mode".
    ids: HashMap<String, (f64, BoardId)>,
    pages: HashMap<(String, u32), (f64, Page)>,
    avatars: HashMap<String, Option<Arc<Vec<u8>>>>,
    requests: Vec<(u64, Request)>,
    prefetched: HashMap<String, f64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BoardReply {
    #[serde(deserialize_with = "json::id")]
    id: Option<String>,
}

/// A leaderboard page's score as its row shows it (bsr-shell-library's leaderboard).
fn row(score: ScoreRow) -> LbRow {
    LbRow {
        id: match &score.id {
            Json::Null => String::new(),
            id => id.to_js_string(),
        },
        rank: score
            .rank
            .as_f64()
            .filter(|r| *r > 0.0)
            .map_or(0, |r| r as u64),
        name: score.name,
        avatar_url: score.avatar,
        avatar: None,
        country: score.country,
        accuracy: score.accuracy,
        pp: score.pp,
        modifiers: score.modifiers,
        fc: score.fc,
    }
}

fn shell_json(bytes: &[u8]) -> Option<Json> {
    bsr_shell_core::json::parse(std::str::from_utf8(bytes).ok()?).ok()
}

impl App {
    fn request_board_id(&mut self, hash: &str, difficulty: &str, mode: &str) {
        let url = leaderboard::board_id_url(
            sources::api_url("replayer.beatleader.com"),
            hash,
            difficulty,
            mode,
        );
        let key = format!("{hash}|{difficulty}|{mode}");
        let request = self.net.get(&url, Cache::Mutable, false);
        self.leaderboards
            .requests
            .push((request, Request::Id(key.clone())));
        let now = self.ms();
        self.leaderboards.ids.insert(key, (now, BoardId::Loading));
    }

    /// A difficulty's leaderboard id from the map view's lookups, asked for once when there is none.
    pub(super) fn board_id(&mut self, hash: &str, difficulty: &str, mode: &str) -> Option<String> {
        match self
            .leaderboards
            .ids
            .get(&format!("{hash}|{difficulty}|{mode}"))
        {
            Some((_, BoardId::Found(id))) => id.clone(),
            Some(_) => None,
            None => {
                self.request_board_id(hash, difficulty, mode);
                None
            }
        }
    }

    /// The shown difficulty's leaderboard id, then `page`, unless in memory (5 minutes).
    pub(super) fn leaderboard_want(&mut self, page: u32) {
        let Some((Some(hash), difficulty, mode)) = self.map_view_target() else {
            return;
        };
        let now = self.ms();
        let api = sources::api_url("replayer.beatleader.com");
        let key = format!("{hash}|{difficulty}|{mode}");
        let boards = &self.leaderboards;
        let fresh_id = boards
            .ids
            .get(&key)
            .is_some_and(|(at, s)| !matches!(s, BoardId::Failed) && now - at < KEEP_MS);
        let id_asked = boards
            .requests
            .iter()
            .any(|(_, r)| matches!(r, Request::Id(k) if *k == key));
        if !fresh_id && !id_asked {
            self.request_board_id(&hash, &difficulty, &mode);
            return;
        }
        let Some((_, BoardId::Found(Some(id)))) = self.leaderboards.ids.get(&key) else {
            return;
        };
        let id = id.clone();
        let page_key = (id.clone(), page);
        let boards = &self.leaderboards;
        let fresh = boards
            .pages
            .get(&page_key)
            .is_some_and(|(at, s)| !matches!(s, Page::Failed) && now - at < KEEP_MS);
        let page_asked = boards
            .requests
            .iter()
            .any(|(_, r)| matches!(r, Request::Page(i, p) if *i == id && *p == page));
        if !fresh && !page_asked {
            let url = leaderboard::board_page_url(api, &id, page, leaderboard::PAGE_SIZE);
            let request = self.net.get(&url, Cache::Mutable, false);
            self.leaderboards
                .requests
                .push((request, Request::Page(id, page)));
            self.leaderboards
                .pages
                .insert(page_key, (now, Page::Loading));
        }
    }

    pub(super) fn leaderboard_reply(&mut self, reply: &Reply) -> bool {
        let Some(k) = self
            .leaderboards
            .requests
            .iter()
            .position(|(r, _)| *r == reply.id)
        else {
            return false;
        };
        let (_, what) = self.leaderboards.requests.remove(k);
        let now = self.ms();
        let bytes = reply.result.as_ref().ok();
        let missing = reply
            .result
            .as_ref()
            .err()
            .is_some_and(|e| e.status == Some(404));
        match what {
            Request::Id(key) => {
                let state = if missing {
                    BoardId::Found(None)
                } else {
                    match bytes.and_then(|b| json::parse::<BoardReply>(b)) {
                        Some(board) => BoardId::Found(board.id),
                        None => BoardId::Failed,
                    }
                };
                self.leaderboards.ids.insert(key, (now, state));
            }
            Request::Page(id, page) => {
                let state = match bytes.and_then(|b| shell_json(b)) {
                    Some(reply) => {
                        let (scores, pages) = leaderboard::board_page(&reply);
                        let rows: Vec<LbRow> = scores.into_iter().map(row).collect();
                        for row in &rows {
                            self.want_avatar(&row.avatar_url);
                        }
                        Page::Rows(rows, pages)
                    }
                    None => Page::Failed,
                };
                self.leaderboards.pages.insert((id, page), (now, state));
            }
            Request::Avatar(url) => {
                if let Some(b) = bytes {
                    self.leaderboards
                        .avatars
                        .insert(url, Some(Arc::new(b.clone())));
                }
            }
            Request::Score(id) => {
                // Then the replay's file, into the disk cache the switch reads.
                let replay = bytes
                    .and_then(|b| shell_json(b))
                    .and_then(|answer| Score::read(&answer, "replayer.beatleader.com").ok())
                    .map(|score| score.replay);
                if let Some(url) = replay.filter(|u| !u.is_empty() && !is_other_replay(u)) {
                    let request = self.net.get(&url, Cache::Immutable, false);
                    self.leaderboards.requests.push((request, Request::Replay));
                    self.event("prefetch", json!({"score": id, "replay": url}));
                }
            }
            Request::Replay => {}
        }
        true
    }

    fn want_avatar(&mut self, url: &str) {
        if image_host_allowed(url) && !self.leaderboards.avatars.contains_key(url) {
            self.leaderboards.avatars.insert(url.to_owned(), None);
            let request = self.net.get(url, Cache::Immutable, false);
            self.leaderboards
                .requests
                .push((request, Request::Avatar(url.to_owned())));
        }
    }

    /// None: not in the map view.
    fn leaderboard_view(&self, page: u32) -> Option<LbState> {
        let (hash, difficulty, mode) = self.map_view_target()?;
        let Some(hash) = hash else {
            return Some(LbState::NoHash);
        };
        let key = format!("{hash}|{difficulty}|{mode}");
        Some(match self.leaderboards.ids.get(&key).map(|e| &e.1) {
            None | Some(BoardId::Loading) => LbState::Loading,
            Some(BoardId::Failed) => LbState::Failed,
            Some(BoardId::Found(None)) => LbState::NoBoard,
            Some(BoardId::Found(Some(id))) => {
                match self
                    .leaderboards
                    .pages
                    .get(&(id.clone(), page))
                    .map(|e| &e.1)
                {
                    None | Some(Page::Loading) => LbState::Loading,
                    Some(Page::Failed) => LbState::Failed,
                    Some(Page::Rows(rows, pages)) => LbState::Page {
                        id: id.clone(),
                        page,
                        pages: *pages,
                        rows: rows
                            .iter()
                            .map(|r| LbRow {
                                avatar: self
                                    .leaderboards
                                    .avatars
                                    .get(&r.avatar_url)
                                    .cloned()
                                    .flatten(),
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
        let leaderboard_button = l.loader.map_hash.is_some()
            || hash.is_some_and(|h| {
                matches!(
                    self.leaderboards
                        .ids
                        .get(&format!("{h}|{difficulty}|{mode}"))
                        .map(|e| &e.1),
                    Some(BoardId::Found(Some(_)))
                )
            });
        // A staged switch's score once picked.
        let current = self.pending.as_ref().unwrap_or(l);
        Some(MapViewUi {
            leaderboard_button,
            replay: !l.loader.is_preview(),
            current: current
                .score_id
                .clone()
                .filter(|_| !current.loader.is_preview()),
            pending: self.switching(),
            precision: self.precision,
            precision_slot: self.precision_slot,
            difficulty,
            mode,
            lb: self.leaderboard_view(self.leaderboard_page),
        })
    }

    /// --ui-script lbpick:<n>: the shown page's `n`-th row, as a click on it.
    pub fn leaderboard_pick(&mut self, n: usize) {
        if let Some(LbState::Page { rows, .. }) = self.leaderboard_view(self.leaderboard_page) {
            if let Some(row) = rows.get(n) {
                let id = row.id.clone();
                self.event("lbPick", json!({"row": n, "score": id, "name": row.name}));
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
                .leaderboards
                .prefetched
                .get(&id)
                .is_some_and(|at| now - at < KEEP_MS)
        {
            return;
        }
        self.leaderboards.prefetched.insert(id.clone(), now);
        let api = sources::api_url("replayer.beatleader.com");
        let request = self
            .net
            .get(&sources::score_url(api, &id), Cache::Mutable, false);
        self.leaderboards
            .requests
            .push((request, Request::Score(id)));
    }
}
