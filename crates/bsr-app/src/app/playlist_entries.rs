//! A playlist's items and their entries from BeatLeader: a remote playlist's replays and /scores, a map's boards and
//! a board's picked score.

use std::collections::HashMap;
use std::sync::Mutex;

use bsr_shell_core::json::Json;
use bsr_shell_library::playlist::{self as pl, ScorePick};
use serde_json::Value;

use super::playlist::{playlist_url, DifficultyMode, Entry, Item, LOCAL_ID};
use super::playlist_edit::{EditCall, RemoteInfo};
use super::playlist_replies::{Board, MapBoards, PlaylistInfo, ScoreEntry};
use super::shell_json::shell_json;
use super::App;
use crate::account;
use crate::net::{json, Cache, Reply};

/// A board's scores asked for to pick one.
const BOARD_SCORES: u32 = 10;
/// A remote map playlist's /scores covers this many items at a time.
const SCORES_ITEMS: usize = 3;
/// What BeatLeader answers /scores?pick=player without a logged-in viewer.
const NO_PLAYER: u16 = 400;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Fetch {
    Open,
    Reload,
}

pub(super) enum PlaylistRequest {
    Info(Fetch),
    Replays(Fetch),
    /// A remote map playlist's scores for these items.
    Scores(Vec<String>),
    /// A map item's leaderboards by hash, then a leaderboard's scores.
    Boards(String),
    Board {
        item: String,
        difficulty: String,
        mode: String,
        song: String,
        /// The logged-in viewer's own score on it.
        own: bool,
    },
    Edit(EditCall),
}

/// An item's entries: in, on their way, or not to be had (the answer's status).
pub(super) enum Entries {
    Ready,
    Loading,
    Failed(Option<u16>),
}

/// Whose score of a board plays.
enum ScorePlayer {
    /// The pick's (top, without modifiers).
    Any,
    /// "My score", the logged-in viewer's.
    Own(String),
    /// Logged in, BeatLeader has not said who yet.
    Unknown,
    LoggedOut,
}

/// Per hash for the app's life (None: not on BeatLeader); a failed request is asked again next time.
static BOARDS: Mutex<Option<HashMap<String, Option<MapBoards>>>> = Mutex::new(None);

fn boards_cached(hash: &str) -> Option<Option<MapBoards>> {
    BOARDS.lock().ok()?.as_ref()?.get(hash).cloned()
}

/// The boards a map plays under the mode: All every board in play order, Playlist the picked (difficulty,
/// characteristic) ones in that order (none picked: as Top), Top the hardest (Standard first, highest value, lowest
/// mode id).
fn mode_boards(boards: &[Board], picked: &[(String, String)], mode: DifficultyMode) -> Vec<Board> {
    let mut play = boards.to_vec();
    play.sort_by_key(Board::play_order);
    if mode == DifficultyMode::All {
        return play;
    }
    if mode == DifficultyMode::Playlist && !picked.is_empty() {
        let wanted: Vec<String> = picked
            .iter()
            .map(|(name, characteristic)| {
                let characteristic = if characteristic.is_empty() {
                    "standard".into()
                } else {
                    characteristic.to_lowercase()
                };
                format!("{}/{characteristic}", name.to_lowercase())
            })
            .collect();
        return play
            .into_iter()
            .filter(|b| wanted.contains(&b.key().to_lowercase()))
            .collect();
    }
    let mut hardest = boards.to_vec();
    hardest.sort_by_key(|b| {
        let (standard, mode, value) = b.play_order();
        (standard, -value, mode)
    });
    hardest.truncate(1);
    hardest
}

impl App {
    pub(super) fn playlist_reply(&mut self, reply: &Reply) -> bool {
        let Some(k) = self
            .playlist
            .requests
            .iter()
            .position(|(r, _)| *r == reply.id)
        else {
            return false;
        };
        let (_, what) = self.playlist.requests.remove(k);
        if let PlaylistRequest::Edit(call) = what {
            self.playlist_edit_reply(call, reply);
            return true;
        }
        let data = reply
            .result
            .as_ref()
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(b).ok());
        let status = reply.result.as_ref().err().and_then(|e| e.status);
        match what {
            PlaylistRequest::Info(fetch) => match (data, fetch) {
                (Some(data), _) => self.playlist_info_in(json::from_value(data), fetch),
                (None, Fetch::Reload) => self.playlist_reloaded(true),
                (None, Fetch::Open) => {
                    let text = match status {
                        Some(401) => "This playlist is private. If it was shared with you, log in on BeatLeader.",
                        Some(404) => "Playlist not found.",
                        _ => "Couldn't load the playlist.",
                    };
                    self.set_playlist_status(text, true);
                }
            },
            PlaylistRequest::Replays(fetch) => {
                let list = data.and_then(|data| match data {
                    Value::Array(list) => Some(list),
                    Value::Object(mut fields) => match fields.remove("items") {
                        Some(Value::Array(list)) => Some(list),
                        _ => None,
                    },
                    _ => None,
                });
                if let Some(list) = list {
                    if !self.playlist.maps {
                        let items = list
                            .into_iter()
                            .map(|item| json::from_value::<ScoreEntry>(item).replay_item())
                            .collect();
                        match fetch {
                            Fetch::Open => {
                                self.playlist.items = items;
                                self.playlist_loaded();
                            }
                            Fetch::Reload => self.playlist_items_replaced(items),
                        }
                    }
                }
            }
            PlaylistRequest::Scores(ids) => match data {
                Some(data) => self.playlist_scores_in(ids, data),
                None => self.playlist_entries_failed(&ids, status),
            },
            PlaylistRequest::Boards(item) => {
                let hash = self
                    .playlist
                    .items
                    .iter()
                    .find(|i| i.id == item)
                    .map(|i| i.hash.clone())
                    .unwrap_or_default();
                if data.is_some() || status == Some(404) {
                    let cached = data.clone().filter(|d| !d.is_null()).map(json::from_value);
                    if let Ok(mut cache) = BOARDS.lock() {
                        cache
                            .get_or_insert_with(Default::default)
                            .insert(hash, cached);
                    }
                }
                self.playlist_boards_in(&item, data.map(json::from_value));
            }
            PlaylistRequest::Board {
                item,
                difficulty,
                mode,
                song,
                own,
            } => self.playlist_board_in(item, (difficulty, mode, song), own, data),
            PlaylistRequest::Edit(_) => {}
        }
        true
    }

    fn playlist_info_in(&mut self, info: PlaylistInfo, fetch: Fetch) {
        self.playlist.maps = info.kind.as_deref() == Some("maps");
        self.playlist.remote = RemoteInfo::of(&info);
        self.playlist.title = info.title;
        self.playlist.author = info.owner.name;
        self.playlist.description = info.description;
        if self.playlist.maps {
            let items = info
                .items
                .into_iter()
                .map(|item| {
                    let hash = item.hash.to_lowercase();
                    Item {
                        id: item.id,
                        cover_url: format!("https://cdn.beatsaver.com/{hash}.jpg"),
                        hash,
                        song: item.song_name.trim().to_owned(),
                        sub: item.level_author_name,
                        difficulties: item
                            .difficulties
                            .into_iter()
                            .map(|d| (d.name, d.characteristic))
                            .collect(),
                        entries: None,
                        loading: false,
                        hidden: false,
                    }
                })
                .collect();
            match fetch {
                Fetch::Open => self.playlist.items = items,
                Fetch::Reload => self.playlist_items_replaced(items),
            }
        }
        match fetch {
            Fetch::Open => self.playlist_loaded(),
            Fetch::Reload => self.playlist_reloaded(false),
        }
        self.playlist_sync_vote();
    }

    /// A reload's items: a map item keeps its entries, the open one stays open.
    fn playlist_items_replaced(&mut self, mut items: Vec<Item>) {
        let old = std::mem::take(&mut self.playlist.items);
        if self.playlist.maps {
            for item in items.iter_mut() {
                if let Some(before) = old.iter().find(|o| o.id == item.id) {
                    item.entries = before.entries.clone();
                    item.loading = before.loading;
                }
            }
        }
        self.playlist.current = self.playlist.current.take().and_then(|(i, key)| {
            let id = &old.get(i)?.id;
            Some((items.iter().position(|item| item.id == *id)?, key))
        });
        self.playlist.items = items;
    }

    /// The items' scores did not come: none are kept, and a step waiting on them stops with the page's words.
    fn playlist_entries_failed(&mut self, ids: &[String], status: Option<u16>) {
        for item in self
            .playlist
            .items
            .iter_mut()
            .filter(|item| ids.contains(&item.id))
        {
            item.loading = false;
            item.entries = None;
        }
        self.playlist.served.retain(|id, _| !ids.contains(id));
        if self.playlist.pending.take().is_some() {
            let pick = self.playlist_pick();
            self.playlist_flash(pl::scores_failed_message(status, &pick), true);
        }
    }

    fn playlist_score_player(&self) -> ScorePlayer {
        if self.playlist_pick() != ScorePick::Player.as_str() {
            return ScorePlayer::Any;
        }
        match self.account_player() {
            Some(player) => ScorePlayer::Own(player.id.clone()),
            None if account::signed_in() && !self.account_known() => ScorePlayer::Unknown,
            None => ScorePlayer::LoggedOut,
        }
    }

    fn playlist_scores_in(&mut self, ids: Vec<String>, data: Value) {
        let list: Vec<ScoreEntry> = match data {
            Value::Array(list) => list.into_iter().map(json::from_value).collect(),
            _ => Vec::new(),
        };
        let mode = self.difficulty_mode();
        let mut boards_for = Vec::new();
        for id in ids {
            let Some(item) = self.playlist.items.iter_mut().find(|i| i.id == id) else {
                continue;
            };
            let entries: Vec<Entry> = list
                .iter()
                .filter(|e| e.item_id == id)
                .map(ScoreEntry::entry)
                .collect();
            // 'top' / 'all' on an item with picks: /scores gave its picks only; its map's boards next.
            if mode != DifficultyMode::Playlist
                && !item.difficulties.is_empty()
                && !item.hash.is_empty()
            {
                self.playlist.served.insert(id.clone(), entries);
                boards_for.push(id);
                continue;
            }
            item.entries = Some(entries);
            item.loading = false;
        }
        for id in boards_for {
            self.playlist_boards(&id);
        }
        self.playlist_continue();
    }

    fn playlist_board_in(
        &mut self,
        item: String,
        (difficulty, mode, song): (String, String, String),
        own: bool,
        data: Option<Value>,
    ) {
        let score = if own {
            data.filter(|score| {
                score
                    .get("playerId")
                    .is_some_and(|id| shell_json(id).truthy())
            })
            .map(|score| shell_json(&score))
        } else {
            let pick = self.playlist_pick();
            let scores: Vec<Json> = data
                .as_ref()
                .and_then(|d| d["scores"].as_array())
                .map(|list| list.iter().map(shell_json).collect())
                .unwrap_or_default();
            pl::pick_score(&scores, &pick).cloned()
        };
        let more = self
            .playlist
            .requests
            .iter()
            .any(|(_, r)| matches!(r, PlaylistRequest::Board { item: i, .. } if *i == item));
        if let Some(found) = self.playlist.items.iter_mut().find(|i| i.id == item) {
            let entry = Entry {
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
                replay: None,
            };
            found.entries.get_or_insert_with(Vec::new).push(entry);
            if !more {
                found.loading = false;
                // The replies come in the network's order: back to the boards' order.
                if let (Some(order), Some(entries)) =
                    (self.playlist.order.get(&item), found.entries.as_mut())
                {
                    entries.sort_by_key(|e| {
                        order
                            .iter()
                            .position(|k| k.eq_ignore_ascii_case(&e.key()))
                            .unwrap_or(usize::MAX)
                    });
                }
            }
        }
        if !more {
            self.playlist_continue();
        }
    }

    /// The item's map boards, from the cache or asked for.
    fn playlist_boards(&mut self, item: &str) {
        let hash = self
            .playlist
            .items
            .iter()
            .find(|i| i.id == item)
            .map(|i| i.hash.clone())
            .unwrap_or_default();
        if let Some(boards) = boards_cached(&hash) {
            self.playlist_boards_in(item, boards);
            return;
        }
        let api = bsr_shell_core::sources::api_url("replayer.beatleader.com");
        let request = self.net.get(
            &format!("{api}/leaderboards/hash/{hash}"),
            Cache::Mutable,
            false,
        );
        self.playlist
            .requests
            .push((request, PlaylistRequest::Boards(item.to_owned())));
    }

    /// The mode's boards, each the server's entry where /scores returned it, else scored here.
    fn playlist_boards_in(&mut self, item: &str, boards: Option<MapBoards>) {
        let mode = self.difficulty_mode();
        let player = self.playlist_score_player();
        let served = self.playlist.served.remove(item);
        let Some(found) = self.playlist.items.iter_mut().find(|i| i.id == item) else {
            return;
        };
        let Some(map) = boards else {
            // Not on BeatLeader: a remote item's server entries, else none.
            found.hidden = served.is_none();
            found.entries = Some(served.unwrap_or_default());
            found.loading = false;
            self.playlist_continue();
            return;
        };
        let picked = if served.is_some() {
            Vec::new()
        } else {
            found.difficulties.clone()
        };
        let boards = mode_boards(&map.leaderboards, &picked, mode);
        self.playlist
            .order
            .insert(item.to_owned(), boards.iter().map(Board::key).collect());
        let mut entries = Vec::new();
        let mut ask = Vec::new();
        for board in boards {
            let served_entry = served.as_ref().and_then(|list| {
                list.iter()
                    .find(|e| e.key().eq_ignore_ascii_case(&board.key()))
            });
            match served_entry {
                Some(entry) => entries.push(entry.clone()),
                None => ask.push(board),
            }
        }
        if ask.is_empty() {
            found.entries = Some(entries);
            found.loading = false;
            self.playlist_continue();
            return;
        }
        let player = match player {
            ScorePlayer::Any => None,
            ScorePlayer::Own(player) => Some(player),
            // asked again once BeatLeader says who is logged in
            ScorePlayer::Unknown => {
                found.loading = false;
                return;
            }
            ScorePlayer::LoggedOut => {
                return self.playlist_entries_failed(&[item.to_owned()], Some(NO_PLAYER));
            }
        };
        found.entries = Some(entries);
        let hash = found.hash.clone();
        let api = bsr_shell_core::sources::api_url("replayer.beatleader.com");
        for board in ask {
            let (difficulty, mode) = (board.difficulty.difficulty_name, board.difficulty.mode_name);
            let url = match &player {
                Some(player) => bsr_shell_core::sources::player_score_url(
                    api,
                    "general",
                    player,
                    &hash,
                    &difficulty,
                    &mode,
                ),
                None => format!("{api}/leaderboard/{}?page=1&count={BOARD_SCORES}", board.id),
            };
            let request = self.net.get(&url, Cache::Mutable, false);
            self.playlist.requests.push((
                request,
                PlaylistRequest::Board {
                    item: item.to_owned(),
                    difficulty,
                    mode,
                    song: map.song.name.clone(),
                    own: player.is_some(),
                },
            ));
        }
    }

    /// A remote map playlist's /scores (SCORES_ITEMS items at a time), a local one's leaderboards.
    pub(super) fn playlist_entries(&mut self, i: usize) -> Entries {
        let player = self.playlist_score_player();
        let Some(item) = self.playlist.items.get_mut(i) else {
            return Entries::Ready;
        };
        // An item whose boards are still being scored has part of its entries already.
        if item.loading {
            return Entries::Loading;
        }
        if item.entries.is_some() {
            return Entries::Ready;
        }
        if self.playlist.id == LOCAL_ID {
            match player {
                ScorePlayer::Unknown => return Entries::Loading,
                ScorePlayer::LoggedOut => return Entries::Failed(Some(NO_PLAYER)),
                ScorePlayer::Any | ScorePlayer::Own(_) => {}
            }
            item.loading = true;
            let id = item.id.clone();
            self.playlist_boards(&id);
            return Entries::Loading;
        }
        item.loading = true;
        let ids: Vec<String> = self.playlist.items[i..]
            .iter()
            .filter(|x| x.entries.is_none())
            .take(SCORES_ITEMS)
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
        let url = playlist_url(&self.playlist.id);
        let pick = self.playlist_pick();
        let all = self.difficulty_mode() == DifficultyMode::All;
        let request = self.net.get(
            &format!(
                "{url}/scores?itemIds={}&pick={pick}&allDifficulties={all}",
                ids.join("%2C")
            ),
            Cache::None,
            false,
        );
        self.playlist
            .requests
            .push((request, PlaylistRequest::Scores(ids)));
        Entries::Loading
    }
}
