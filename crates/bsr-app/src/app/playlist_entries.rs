//! A playlist's items and their entries from BeatLeader: a remote playlist's replays and /scores, a map's boards and
//! a board's picked score.

use std::collections::HashMap;
use std::sync::Mutex;

use bsr_shell_core::json::Json;
use bsr_shell_library::playlist as pl;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::playlist::{playlist_url, DifficultyMode, Entry, Item, LOCAL_ID};
use super::App;
use crate::net::{json, Cache, Reply};

/// A board's scores asked for to pick one.
const BOARD_SCORES: u32 = 10;
/// A remote map playlist's /scores covers this many items at a time.
const SCORES_ITEMS: usize = 3;

pub(super) enum PlaylistRequest {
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

/// A string or an integer as its digits; else empty.
fn text_of(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_u64().map(|n| n.to_string()))
        .or_else(|| value.as_i64().map(|n| n.to_string()))
        .unwrap_or_default()
}

fn text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(text_of(&Value::deserialize(d)?))
}

/// None when null or missing.
fn non_null_text<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let value = Value::deserialize(d)?;
    Ok((!value.is_null()).then(|| text_of(&value)))
}

fn integer<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(Value::deserialize(d)?.as_i64().unwrap_or(0))
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Named {
    #[serde(deserialize_with = "text")]
    name: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct PlaylistInfo {
    #[serde(rename = "type", deserialize_with = "json::opt_string")]
    kind: Option<String>,
    #[serde(deserialize_with = "text")]
    title: String,
    #[serde(deserialize_with = "json::object")]
    owner: Named,
    #[serde(deserialize_with = "text")]
    description: String,
    #[serde(deserialize_with = "json::list")]
    items: Vec<InfoItem>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct InfoItem {
    #[serde(deserialize_with = "text")]
    id: String,
    #[serde(deserialize_with = "text")]
    hash: String,
    #[serde(rename = "songName", deserialize_with = "text")]
    song_name: String,
    #[serde(rename = "levelAuthorName", deserialize_with = "text")]
    level_author_name: String,
    #[serde(deserialize_with = "json::list")]
    difficulties: Vec<InfoDifficulty>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct InfoDifficulty {
    #[serde(deserialize_with = "text")]
    name: String,
    #[serde(deserialize_with = "text")]
    characteristic: String,
}

/// A /replays item or a /scores entry.
#[derive(Default, Deserialize)]
#[serde(default)]
struct ScoreEntry {
    #[serde(deserialize_with = "text")]
    id: String,
    #[serde(rename = "itemId", deserialize_with = "text")]
    item_id: String,
    #[serde(deserialize_with = "non_null_text")]
    difficulty: Option<String>,
    #[serde(deserialize_with = "non_null_text")]
    mode: Option<String>,
    #[serde(rename = "scoreId", deserialize_with = "text")]
    score_id: String,
    #[serde(deserialize_with = "json::object")]
    player: Named,
    #[serde(deserialize_with = "json::opt_number")]
    accuracy: Option<f64>,
    #[serde(deserialize_with = "json::opt_string")]
    replay: Option<String>,
    #[serde(deserialize_with = "json::flag")]
    hidden: bool,
    #[serde(deserialize_with = "json::object")]
    leaderboard: EntryBoard,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct EntryBoard {
    #[serde(rename = "difficultyName", deserialize_with = "text")]
    difficulty_name: String,
    #[serde(rename = "modeName", deserialize_with = "text")]
    mode_name: String,
    #[serde(rename = "songName", deserialize_with = "text")]
    song_name: String,
    #[serde(rename = "songHash", deserialize_with = "text")]
    song_hash: String,
    #[serde(deserialize_with = "text")]
    mapper: String,
    #[serde(rename = "coverImage", deserialize_with = "text")]
    cover_image: String,
}

impl ScoreEntry {
    fn entry(&self) -> Entry {
        let board = &self.leaderboard;
        Entry {
            difficulty: self
                .difficulty
                .clone()
                .unwrap_or_else(|| board.difficulty_name.clone()),
            mode: self.mode.clone().unwrap_or_else(|| board.mode_name.clone()),
            score_id: Some(self.score_id.clone()).filter(|id| !id.is_empty()),
            player: self.player.name.clone(),
            accuracy: self.accuracy,
            song: board.song_name.clone(),
            link: self.replay.clone().filter(|r| r.starts_with("https://")),
        }
    }

    fn replay_item(&self) -> Item {
        let entry = self.entry();
        let board = &self.leaderboard;
        Item {
            id: self.id.clone(),
            hash: board.song_hash.to_lowercase(),
            song: board.song_name.clone(),
            sub: board.mapper.clone(),
            cover_url: board.cover_image.clone(),
            difficulties: vec![(entry.difficulty.clone(), entry.mode.clone())],
            hidden: self.hidden,
            entries: Some(vec![entry]),
            loading: false,
        }
    }
}

/// /leaderboards/hash/<hash>
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct MapBoards {
    #[serde(deserialize_with = "json::object")]
    song: Named,
    #[serde(deserialize_with = "json::list")]
    leaderboards: Vec<Board>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Board {
    #[serde(deserialize_with = "text")]
    id: String,
    #[serde(deserialize_with = "json::object")]
    difficulty: BoardDifficulty,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct BoardDifficulty {
    #[serde(rename = "difficultyName", deserialize_with = "text")]
    difficulty_name: String,
    #[serde(rename = "modeName", deserialize_with = "text")]
    mode_name: String,
    #[serde(deserialize_with = "integer")]
    mode: i64,
    #[serde(deserialize_with = "integer")]
    value: i64,
}

impl Board {
    fn key(&self) -> String {
        format!(
            "{}/{}",
            self.difficulty.difficulty_name, self.difficulty.mode_name
        )
    }

    /// Standard first, then by mode id, easiest first.
    fn play_order(&self) -> (u8, i64, i64) {
        let d = &self.difficulty;
        (u8::from(d.mode_name != "Standard"), d.mode, d.value)
    }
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
        let data = reply
            .result
            .as_ref()
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(b).ok());
        let status = reply.result.as_ref().err().and_then(|e| e.status);
        match what {
            PlaylistRequest::Info => match data {
                Some(data) => self.playlist_info_in(json::from_value(data)),
                None => {
                    let text = match status {
                        Some(401) => "This playlist is private. If it was shared with you, log in on BeatLeader.",
                        Some(404) => "Playlist not found.",
                        _ => "Couldn't load the playlist.",
                    };
                    self.set_playlist_status(text, true);
                }
            },
            PlaylistRequest::Replays => {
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
                        self.playlist.items = list
                            .into_iter()
                            .map(|item| json::from_value::<ScoreEntry>(item).replay_item())
                            .collect();
                        self.playlist_loaded();
                    }
                }
            }
            PlaylistRequest::Scores(ids) => self.playlist_scores_in(ids, data),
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
            } => self.playlist_board_in(item, difficulty, mode, song, data),
        }
        true
    }

    fn playlist_info_in(&mut self, info: PlaylistInfo) {
        self.playlist.maps = info.kind.as_deref() == Some("maps");
        self.playlist.title = info.title;
        self.playlist.author = info.owner.name;
        self.playlist.description = info.description;
        if self.playlist.maps {
            self.playlist.items = info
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
        }
        self.playlist_loaded();
    }

    fn playlist_scores_in(&mut self, ids: Vec<String>, data: Option<Value>) {
        let list: Vec<ScoreEntry> = match data {
            Some(Value::Array(list)) => list.into_iter().map(json::from_value).collect(),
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
        difficulty: String,
        mode: String,
        song: String,
        data: Option<Value>,
    ) {
        let pick = self.playlist_pick();
        // pick_score reads bsr_shell's JSON.
        let scores: Vec<Json> = data
            .as_ref()
            .and_then(|d| d["scores"].as_array())
            .map(|list| {
                list.iter()
                    .map(|v| bsr_shell_core::json::parse(&v.to_string()).unwrap_or(Json::Null))
                    .collect()
            })
            .unwrap_or_default();
        let score = pl::pick_score(&scores, &pick).cloned();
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
        let api = bsr_shell_core::sources::api_url("replayx.beatleader.com");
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
        found.entries = Some(entries);
        if ask.is_empty() {
            found.loading = false;
            self.playlist_continue();
            return;
        }
        let api = bsr_shell_core::sources::api_url("replayx.beatleader.com");
        for board in ask {
            let request = self.net.get(
                &format!("{api}/leaderboard/{}?page=1&count={BOARD_SCORES}", board.id),
                Cache::Mutable,
                false,
            );
            self.playlist.requests.push((
                request,
                PlaylistRequest::Board {
                    item: item.to_owned(),
                    difficulty: board.difficulty.difficulty_name,
                    mode: board.difficulty.mode_name,
                    song: map.song.name.clone(),
                },
            ));
        }
    }

    /// A remote map playlist's /scores (SCORES_ITEMS items at a time), a local one's leaderboards. True when the
    /// item's entries are in.
    pub(super) fn playlist_entries(&mut self, i: usize) -> bool {
        let Some(item) = self.playlist.items.get_mut(i) else {
            return true;
        };
        // An item whose boards are still being scored has part of its entries already.
        if item.loading {
            return false;
        }
        if item.entries.is_some() {
            return true;
        }
        item.loading = true;
        if self.playlist.id == LOCAL_ID {
            let id = item.id.clone();
            self.playlist_boards(&id);
            return false;
        }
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
        false
    }
}
