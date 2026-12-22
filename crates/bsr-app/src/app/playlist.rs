//! Playlists (the pure part in bsr_shell_library::playlist): BeatLeader's public ones, .bplist / .bsorlist files (a map
//! playlist plays each map's picked BeatLeader score), and the app's own .bplist files (own_playlists).

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use bsr_shell_core::json::Json;
use bsr_shell_library::playlist::picker::ReplayRef;
use bsr_shell_library::playlist::{self as pl, Bplist, MapItem};
use serde_json::json;

use super::playlist_edit::{HeaderView, Mutation, RemoteInfo};
use super::playlist_entries::{Entries, Fetch, PlaylistRequest};
use super::playlist_vote::{VoteState, VoteUi};
use super::App;
use crate::app::setting_keys as keys;
use crate::load::Source;
use crate::net::Cache;

const AUTOPLAY_DELAY: f64 = 5.0;
const MAX_SKIPPED: usize = 30;
/// The id of a playlist read from a file.
pub(super) const LOCAL_ID: &str = "local";

/// playlistDifficulties: which boards of a map play.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DifficultyMode {
    /// The hardest.
    Top,
    /// The ones the playlist picked.
    Playlist,
    All,
}

impl DifficultyMode {
    fn id(self) -> &'static str {
        match self {
            DifficultyMode::Top => "top",
            DifficultyMode::Playlist => "playlist",
            DifficultyMode::All => "all",
        }
    }
}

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
    /// The replay as the playlist API names it.
    pub replay: Option<ReplayRef>,
}

impl Entry {
    pub(super) fn key(&self) -> String {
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

#[derive(Clone, Debug)]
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
    /// playlistPick
    pub pick: String,
    pub header: HeaderView,
    pub vote: Option<VoteUi>,
}

/// A step waiting for items' entries.
#[derive(Clone, Copy)]
pub(super) struct PendingStep {
    pub(super) direction: i32,
    pub(super) item: usize,
    pub(super) skipped: usize,
}

#[derive(Default)]
pub(super) struct PlaylistState {
    pub(super) active: bool,
    /// BeatLeader's id / guid, or LOCAL_ID.
    pub(super) id: String,
    pub(super) path: Option<PathBuf>,
    pub(super) own: bool,
    pub(super) title: String,
    pub(super) author: String,
    pub(super) description: String,
    pub(super) maps: bool,
    pub(super) items: Vec<Item>,
    pub(super) current: Option<(usize, Option<String>)>,
    status: (String, bool),
    pub(super) requests: Vec<(u64, PlaylistRequest)>,
    /// The score the playlist opened: a load of another one leaves the panel.
    playing: Option<String>,
    pub(super) pending: Option<PendingStep>,
    countdown: Option<Instant>,
    /// The autoplay's step is on its way: its replay's watch is not counted.
    pub(super) autoplaying: bool,
    /// ?playlist= with a score: marked when the playlist comes in.
    pub(super) want_score: Option<String>,
    /// 'top' / 'all' on a remote item with picks: its /scores entries, kept while its map's boards come.
    pub(super) served: HashMap<String, Vec<Entry>>,
    /// Each item's boards in the mode's order; its entries are sorted by them once in.
    pub(super) order: HashMap<String, Vec<String>>,
    pub(super) remote: RemoteInfo,
    /// A flash's status clears then.
    pub(super) status_until: Option<Instant>,
    pub(super) mutations: VecDeque<Mutation>,
    pub(super) mutating: bool,
    /// The edit in flight failed or was not the next revision: the reload's answer lets the next one go.
    pub(super) reload_ends_mutation: bool,
    pub(super) vote: VoteState,
}

/// BeatLeader playlists by numeric id or guid.
pub(super) fn playlist_url(id: &str) -> String {
    let api = bsr_shell_core::sources::api_url("replayer.beatleader.com");
    let guid = !id.bytes().all(|c| c.is_ascii_digit());
    if guid {
        format!("{api}/v2/playlist/guid/{id}")
    } else {
        format!("{api}/v2/playlist/{id}")
    }
}

/// A .bsorlist's replay, as the API's /replays item.
fn item_of_replay(replay: pl::ReplayItem) -> Item {
    let entry = Entry {
        difficulty: replay.difficulty.clone(),
        mode: replay.mode.clone(),
        score_id: replay.score_id.clone(),
        player: replay
            .player
            .as_ref()
            .map(|p| p.1.clone())
            .unwrap_or_default(),
        accuracy: None,
        song: replay.song_name.clone(),
        link: if replay.score_id.is_none() {
            replay.replay.clone()
        } else {
            None
        },
        replay: Some(ReplayRef {
            replay_type: replay.replay_type,
            id: replay.replay_id,
        })
        .filter(|r| r.id != 0.0),
    };
    Item {
        id: replay.id.to_string(),
        hash: replay.hash.clone().unwrap_or_default(),
        song: replay.song_name,
        sub: replay.mapper,
        cover_url: replay.cover_image.unwrap_or_default(),
        difficulties: vec![(replay.difficulty, replay.mode)],
        entries: Some(vec![entry]),
        loading: false,
        hidden: replay.hidden,
    }
}

/// A score added with its map is the item's one entry.
pub(super) fn item_of_map(map: MapItem) -> Item {
    let entries = map.score_id.as_ref().map(|id| {
        let (difficulty, mode) = map.difficulties.first().cloned().unwrap_or_default();
        vec![Entry {
            difficulty,
            mode,
            score_id: Some(id.clone()),
            player: String::new(),
            accuracy: None,
            song: map.song_name.clone(),
            link: None,
            replay: None,
        }]
    });
    Item {
        id: map.id.to_string(),
        cover_url: format!("https://cdn.beatsaver.com/{}.jpg", map.hash),
        hash: map.hash,
        song: map.song_name,
        sub: map.level_author_name,
        difficulties: map.difficulties,
        entries,
        loading: false,
        hidden: false,
    }
}

impl App {
    pub(super) fn set_playlist_status(&mut self, text: &str, error: bool) {
        self.playlist.status = (text.to_owned(), error);
        self.playlist.status_until = None;
        if !text.is_empty() {
            self.event("playlist", json!({"status": text, "error": error}));
        }
    }

    pub(super) fn difficulty_mode(&self) -> DifficultyMode {
        let mode = self
            .settings
            .get(keys::PLAYLIST_DIFFICULTIES)
            .map(Json::to_js_string);
        match mode.as_deref() {
            Some("playlist") => DifficultyMode::Playlist,
            Some("all") => DifficultyMode::All,
            _ => DifficultyMode::Top,
        }
    }

    pub(super) fn playlist_pick(&self) -> String {
        self.settings
            .get(keys::PLAYLIST_PICK)
            .map(Json::to_js_string)
            .unwrap_or_else(|| "nomods".into())
    }

    pub(super) fn playlist_open(&mut self, id: &str) {
        let id = id.trim().to_lowercase();
        self.playlist = PlaylistState {
            active: true,
            id: id.clone(),
            want_score: self.playlist.want_score.take(),
            ..Default::default()
        };
        self.set_playlist_status("Loading the playlist...", false);
        let url = playlist_url(&id);
        let request = self.net.get(&url, Cache::None, false);
        self.playlist
            .requests
            .push((request, PlaylistRequest::Info(Fetch::Open)));
        let request = self.net.get(&format!("{url}/replays"), Cache::None, false);
        self.playlist
            .requests
            .push((request, PlaylistRequest::Replays(Fetch::Open)));
        self.event("playlistOpen", json!({"id": id}));
    }

    /// A .bplist file: a BeatLeader playlist by its syncURL, else a local map playlist.
    pub(super) fn playlist_open_file(&mut self, path: &Path, own: bool) {
        let name = path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let read = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|t| pl::read_bplist(&t, &name));
        let (maps, title, author, description, items) = match read {
            Ok(Bplist::Remote(id)) => return self.playlist_open(&id),
            Ok(Bplist::Replays {
                title,
                author,
                description,
                items,
                ..
            }) => {
                let items: Vec<Item> = items.into_iter().map(item_of_replay).collect();
                (false, title, author, description, items)
            }
            Ok(Bplist::Local {
                title,
                author,
                description,
                items,
                ..
            }) => {
                let items: Vec<Item> = items.into_iter().map(item_of_map).collect();
                (true, title, author, description, items)
            }
            Err(e) => {
                self.playlist = PlaylistState {
                    active: true,
                    ..Default::default()
                };
                return self.set_playlist_status(&format!("Couldn't read the playlist: {e}"), true);
            }
        };
        self.playlist = PlaylistState {
            active: true,
            id: LOCAL_ID.into(),
            path: Some(path.to_path_buf()),
            own,
            title,
            author,
            description,
            maps,
            items,
            ..Default::default()
        };
        let file = path.display().to_string();
        let count = self.playlist.items.len();
        if maps {
            self.event("playlistOpen", json!({"file": file, "items": count}));
        } else {
            let hidden = self.playlist.items.iter().filter(|i| i.hidden).count();
            self.event(
                "playlistOpen",
                json!({"file": file, "items": count, "hidden": hidden, "replays": true}),
            );
        }
        self.playlist_go(1);
    }

    /// The opened score's item is marked, else the first playable one plays.
    pub(super) fn playlist_loaded(&mut self) {
        self.set_playlist_status("", false);
        let want = self
            .playlist
            .want_score
            .take()
            .or_else(|| self.playlist.playing.clone());
        if let Some(score) = want {
            let found = self
                .playlist
                .items
                .iter()
                .enumerate()
                .find_map(|(i, item)| {
                    let entry = item
                        .entries
                        .as_ref()?
                        .iter()
                        .find(|e| e.score_id.as_deref() == Some(&score))?;
                    Some((i, entry.key()))
                });
            if let Some((i, key)) = found {
                self.playlist.current = Some((i, Some(key)));
                self.playlist.playing = Some(score);
                return;
            }
            if self.playlist.maps {
                self.playlist.playing = Some(score);
                return;
            }
        }
        if self.playlist.current.is_none() && self.playlist.pending.is_none() {
            self.playlist_go(1);
        }
    }

    /// The next (+1) or previous (-1) playable entry, within the current item first. The search waits for items'
    /// entries as they come, skipping at most MAX_SKIPPED.
    pub(super) fn playlist_go(&mut self, direction: i32) {
        self.playlist.countdown = None;
        if let Some((i, Some(key))) = self.playlist.current.clone() {
            if let Some(entries) = self.playlist.items.get(i).and_then(|it| it.entries.clone()) {
                if let Some(at) = entries.iter().position(|e| e.key() == key) {
                    let mut k = at as i32 + direction;
                    while k >= 0 && (k as usize) < entries.len() {
                        if entries[k as usize].playable() {
                            self.playlist_play(i, Some(entries[k as usize].key()));
                            return;
                        }
                        k += direction;
                    }
                }
            }
        }
        let start = match self.playlist.current {
            Some((i, _)) => i as i32 + direction,
            None if direction > 0 => 0,
            None => -1,
        };
        if start < 0 || start as usize >= self.playlist.items.len() {
            if self.playlist.items.is_empty() {
                self.set_playlist_status("There are no replays to watch in this playlist.", true);
            }
            return;
        }
        self.playlist.pending = Some(PendingStep {
            direction,
            item: start as usize,
            skipped: 0,
        });
        self.playlist_continue();
    }

    pub(super) fn playlist_continue(&mut self) {
        let Some(PendingStep {
            direction,
            item: mut i,
            mut skipped,
        }) = self.playlist.pending
        else {
            return;
        };
        while i < self.playlist.items.len() && skipped < MAX_SKIPPED {
            match self.playlist_entries(i) {
                Entries::Ready => {}
                Entries::Loading => {
                    self.playlist.pending = Some(PendingStep {
                        direction,
                        item: i,
                        skipped,
                    });
                    return;
                }
                Entries::Failed(status) => {
                    self.playlist.pending = None;
                    let pick = self.playlist_pick();
                    return self.playlist_flash(pl::scores_failed_message(status, &pick), true);
                }
            }
            let entries = self.playlist.items[i].entries.clone().unwrap_or_default();
            let playable: Vec<&Entry> = entries.iter().filter(|e| e.playable()).collect();
            let chosen = if direction > 0 {
                playable.first()
            } else {
                playable.last()
            };
            if let Some(entry) = chosen.filter(|_| !self.playlist.items[i].hidden) {
                let key = Some(entry.key());
                self.playlist.pending = None;
                self.playlist_play(i, key);
                return;
            }
            skipped += 1;
            if direction < 0 && i == 0 {
                break;
            }
            i = (i as i32 + direction) as usize;
        }
        self.playlist.pending = None;
        if self.playlist.current.is_none() {
            self.set_playlist_status("There are no replays to watch in this playlist.", true);
        }
    }

    /// The panel stays.
    pub(super) fn playlist_play(&mut self, i: usize, key: Option<String>) {
        let Some(item) = self.playlist.items.get(i) else {
            return;
        };
        let entries = item.entries.clone().unwrap_or_default();
        let entry = key
            .as_ref()
            .and_then(|k| entries.iter().find(|e| e.key() == *k))
            .or_else(|| entries.iter().find(|e| e.playable()));
        let Some(what) = entry.and_then(Entry::what) else {
            match self.playlist_entries(i) {
                Entries::Loading => {
                    self.playlist.pending = Some(PendingStep {
                        direction: 1,
                        item: i,
                        skipped: 0,
                    });
                }
                Entries::Ready => {
                    self.set_playlist_status("There is no score to watch on this map.", true)
                }
                Entries::Failed(_) => {
                    self.playlist_flash("Couldn't load the scores for this map.", true)
                }
            }
            return;
        };
        self.playlist.current = Some((i, entry.map(Entry::key)));
        self.playlist.playing = Some(what.clone());
        self.playlist.countdown = None;
        self.event(
            "playlistPlay",
            json!({"item": i, "score": what, "entry": entry.map(Entry::key)}),
        );
        let source = if entry.is_some_and(|e| e.score_id.is_none()) {
            Source::Link(what)
        } else {
            Source::Score(what)
        };
        self.auto_load = std::mem::take(&mut self.playlist.autoplaying);
        self.open_query(source, &bsr_shell_core::query::Params::default());
    }

    /// A load the playlist did not open leaves the panel.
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

    /// The countdown at a replay's end, then the step.
    pub(super) fn playlist_tick(&mut self) {
        self.playlist_flash_tick();
        self.playlist_vote_tick();
        self.playlist_picker_tick();
        if !self.playlist.active || self.playlist.playing.is_none() {
            return;
        }
        let finished = self.load.as_ref().is_some_and(|l| l.finished);
        if !finished {
            self.playlist.countdown = None;
            return;
        }
        if !self.settings.truthy(keys::PLAYLIST_AUTOPLAY) || !self.playlist_has_next() {
            return;
        }
        match self.playlist.countdown {
            None => {
                self.playlist.countdown = Some(Instant::now());
                self.event("playlistCountdown", json!({}));
            }
            Some(t) if t.elapsed().as_secs_f64() >= AUTOPLAY_DELAY => {
                self.playlist.countdown = None;
                self.playlist.autoplaying = true;
                self.playlist_go(1);
                if self.playlist.pending.is_none() {
                    self.playlist.autoplaying = false;
                }
            }
            _ => {}
        }
    }

    fn playlist_has_next(&self) -> bool {
        match &self.playlist.current {
            Some((i, _)) => {
                *i + 1 < self.playlist.items.len()
                    || self
                        .playlist
                        .items
                        .get(*i)
                        .and_then(|it| it.entries.as_ref())
                        .is_some_and(|entries| entries.len() > 1)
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
            can_next: self.playlist_has_next(),
            can_prev: p.current.as_ref().is_some_and(|(i, _)| *i > 0),
            maps: p.maps,
            difficulties: self.difficulty_mode().id().to_owned(),
            pick: self.playlist_pick(),
            header: self.playlist_header_view(),
            vote: self.playlist_vote_view(),
        }))
    }

    /// The playing entry's replay as the playlist API names it.
    pub(super) fn playlist_current_replay(&self) -> Option<ReplayRef> {
        let p = &self.playlist;
        let (i, key) = p.current.as_ref().filter(|_| p.active)?;
        let item = p.items.get(*i).filter(|item| !item.hidden)?;
        let entries = item.entries.as_ref()?;
        let entry = match key {
            Some(key) => entries.iter().find(|e| e.key() == *key),
            None => entries.first(),
        };
        entry?.replay
    }

    /// The map items' entries load again, the playing one's first.
    pub(super) fn playlist_difficulties_changed(&mut self) {
        if !self.playlist.maps {
            return;
        }
        for item in self.playlist.items.iter_mut() {
            // An own playlist's item added with its score keeps that entry.
            if item.loading
                || item.entries.as_ref().is_some_and(|e| {
                    e.len() == 1 && e[0].player.is_empty() && e[0].score_id.is_some()
                })
            {
                continue;
            }
            item.entries = None;
        }
        self.playlist.served.clear();
        self.playlist.order.clear();
        if let Some((i, _)) = self.playlist.current.clone() {
            self.playlist_entries(i);
        }
    }

    /// The panel's ×: the playlist stays, inactive.
    pub(super) fn playlist_close(&mut self) {
        self.playlist.active = false;
    }
}
