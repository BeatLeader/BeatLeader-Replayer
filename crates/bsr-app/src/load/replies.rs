//! The load's requests answered: BeatLeader's score, player score and leaderboard, BeatSaver's map, the mirror's
//! folder, the replay and the map zip. The answers read by bsr-shell-core's loading rules.

use bsr_player::Player;
use bsr_shell_core::json::{self as shell_json, Json};
use bsr_shell_core::loading::{
    self, player_score_error, preview_failure, replay_failure, BeatSaverMap, Leaderboard,
    LoadFailure, MapFolder, Score,
};
use bsr_shell_core::sources;
use serde::Deserialize;
use serde_json::Value;

use super::downloads::SongDownload;
use super::map::{file_entry, MapInfo};
use super::replay_stream::ReplayStream;
use super::tarf::{is_tarf, Origin};
use super::{keep_map, Loader, Song, Source, Want, ZipError, ZipFor, CDN_HOST};
use crate::account::{HttpRequest, Method};
use crate::net::{json, Cache, Failure, Net, Reply, Target};

/// The fields of the replay's info a load reads.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct ReplayMap {
    #[serde(deserialize_with = "json::string")]
    pub(super) hash: String,
    #[serde(deserialize_with = "json::string")]
    pub(super) mode: String,
    #[serde(deserialize_with = "json::string")]
    pub(super) difficulty: String,
}

/// An answer's JSON as the rules read it: Null unless it came and parses (without a byte order mark, as the page's
/// text decoding drops it).
fn answer(body: Option<&[u8]>) -> Json {
    body.and_then(|b| std::str::from_utf8(b).ok())
        .map(|text| text.strip_prefix('\u{feff}').unwrap_or(text))
        .and_then(|text| shell_json::parse(text).ok())
        .unwrap_or(Json::Null)
}

/// As the page's String(error) writes a failed request: fetchOk's Error(`${status} ${url}`) for an answer, the
/// transport's words otherwise.
fn js_error(failure: &Failure) -> String {
    match failure.status {
        Some(_) => format!("Error: {failure}"),
        None => failure.to_string(),
    }
}

impl Loader {
    /// `false`: not this load's reply.
    pub fn on_reply(&mut self, player: &mut Player, net: &mut Net, reply: Reply) -> bool {
        let Some(want) = self.pending.remove(&reply.id) else {
            return false;
        };
        let reply_url = match &reply.target {
            Target::Url(u) => Some(u.clone()),
            Target::File(_) => None,
        };
        // Moved, not copied: a map zip is up to ~100 MB.
        let (body, failure) = match reply.result {
            Ok(b) => (Some(b), None),
            Err(e) => (None, Some(e)),
        };
        // The answer's HTTP status (a cached answer was a 200).
        let status = failure
            .as_ref()
            .and_then(|f| f.status)
            .or(reply.status)
            .unwrap_or(200);
        // No answer at all: the page's fetch threw.
        let thrown = failure.as_ref().filter(|f| f.status.is_none());
        match want {
            Want::Score => self.score_reply(player, net, body.as_deref(), &failure, reply.status),
            Want::PlayerScore => self.player_score_reply(net, body.as_deref(), thrown),
            Want::BeatSaverKey(key) => {
                self.beatsaver_key_reply(player, net, &key, status, body.as_deref(), thrown)
            }
            Want::BeatSaverHash { hash, folder } => {
                self.beatsaver_hash_reply(player, net, &hash, folder, body.as_deref())
            }
            Want::Leaderboard(id) => {
                self.leaderboard_reply(player, net, &id, status, body.as_deref(), thrown)
            }
            Want::MapFolderLookup => {
                let folder = loading::lookup_folder(&answer(body.as_deref()));
                match folder.filter(|_| self.mirror) {
                    Some(f) => self.fetch_folder(net, &f),
                    None => self.zips(net),
                }
            }
            Want::BeatSaverVersions(key) => {
                let list = loading::zip_fallbacks(&key, &answer(body.as_deref()));
                self.fetch_zip(net, list);
            }
            // A file's bytes tell a TARF recording (the page's dropped files).
            Want::Replay => match body {
                Some(bytes) if reply_url.is_none() && is_tarf(&bytes) => {
                    self.tarf_reply(player, net, &bytes, Origin::File)
                }
                Some(bytes) => self.replay_reply(player, net, &bytes),
                None => {
                    let error = failure.as_ref().map_or_else(String::new, js_error);
                    self.fail(&replay_failure(&error));
                }
            },
            Want::Tarf(map) => match body {
                Some(bytes) => self.tarf_reply(player, net, &bytes, Origin::Link(map)),
                None => {
                    let why = failure.as_ref().map_or_else(String::new, |f| f.to_string());
                    self.fail(&format!("TARF replay: {why}"));
                }
            },
            Want::FolderInfo => match body {
                Some(bytes) => self.folder_info_reply(player, net, &bytes),
                None => {
                    let why = failure.as_ref().map_or_else(String::new, |f| f.to_string());
                    self.folder_failed(player, net, &why);
                }
            },
            Want::FolderFile(name) => match body {
                Some(bytes) => {
                    player.map_file(&name, &bytes);
                    self.folder_files -= 1;
                    if self.folder_files == 0 {
                        player.map_files_done();
                        self.mark("mapFiles");
                        self.folder_files_done(player);
                    }
                }
                None => self.folder_failed(player, net, &name),
            },
            Want::FolderSong => {
                self.song = Some(body.map_or(Song::None, Song::Bytes));
                self.map_complete = true;
            }
            Want::Zip(fallbacks) => match body {
                Some(bytes) => {
                    self.zip_url = reply_url;
                    self.zip_reply(player, bytes);
                }
                None if !fallbacks.is_empty() => self.fetch_zip(net, fallbacks),
                None => {
                    let error = match (&failure, self.zip_for) {
                        (Some(f), ZipFor::Link) => match f.status {
                            Some(status) => ZipError::Status(status),
                            None => ZipError::Text(f.to_string()),
                        },
                        _ => ZipError::NotFound,
                    };
                    self.zip_failed(error);
                }
            },
        }
        true
    }

    /// `status`: the answer's (None from a cache: a 200).
    fn score_reply(
        &mut self,
        player: &mut Player,
        net: &mut Net,
        body: Option<&[u8]>,
        failure: &Option<Failure>,
        status: Option<u16>,
    ) {
        self.mark("score");
        // The page shows its fetch's own error then; the app its transport's.
        if let Some(f) = failure.as_ref().filter(|f| f.status.is_none()) {
            self.fail(&format!("score: {f}"));
            return;
        }
        // Not a 200: no score.
        let body = body.filter(|_| status.is_none_or(|s| s == 200));
        let score = match Score::read(&answer(body), CDN_HOST) {
            Ok(score) => score,
            Err(failure) => {
                self.fail(&failure.to_string());
                return;
            }
        };
        let Score {
            id,
            mode,
            difficulty,
            hash,
            map_folder,
            replay,
            layout,
            ..
        } = score;
        // A map-view switch on the same map and difficulty only swaps the replay in.
        let normalized = sources::normalize_hash(&hash).to_lowercase();
        let kept = self.keep.take();
        let same = kept
            .as_ref()
            .is_some_and(|k| k.hash.as_deref().is_some_and(|h| normalized.starts_with(h)));
        let swapped = same && keep_map(self.staged, player, &mode, &difficulty);
        if kept.is_some() && !swapped {
            self.unswapped = true;
        }
        if !swapped {
            player.reset(&mode, &difficulty);
        }
        let stream =
            self.stream_replays && !net.is_cached(&replay) && !loading::is_other_replay(&replay);
        self.score = body.and_then(|b| serde_json::from_slice::<Value>(b).ok());
        match kept.filter(|_| swapped) {
            Some(k) => {
                self.mode = mode.clone();
                self.difficulty = difficulty.clone();
                self.adopt(player, k);
            }
            None => self.load_map(net, &hash, map_folder, &mode, &difficulty),
        }
        match layout.filter(|_| stream) {
            Some(layout) => {
                self.status = "replay".into();
                self.stream = Some(ReplayStream::start(net, &replay, layout));
                self.mark("replayStream");
            }
            None => {
                let r = net.get(&replay, Cache::Immutable, false);
                self.pending.insert(r, Want::Replay);
            }
        }
        if let Some(id) = id.filter(|_| self.count_watch) {
            let url = sources::watched_url(self.api, &id);
            net.call(HttpRequest::new(Method::Get, url, None));
        }
    }

    /// A player's score by the map: its id, then the score.
    fn player_score_reply(&mut self, net: &mut Net, body: Option<&[u8]>, thrown: Option<&Failure>) {
        if let Some(f) = thrown {
            self.fail(&player_score_error(&f.to_string()));
            return;
        }
        if let Some(id) = loading::player_score_id(&answer(body)) {
            self.request_score(net, &id);
            return;
        }
        if let Source::PlayerScore {
            player_id,
            difficulty,
            mode,
            ..
        } = &self.source
        {
            let failure = LoadFailure::NoPlayerScore {
                player: player_id.clone(),
                difficulty: difficulty.clone(),
                mode: mode.clone(),
            };
            self.fail(&failure.to_string());
        }
    }

    fn beatsaver_key_reply(
        &mut self,
        player: &mut Player,
        net: &mut Net,
        key: &str,
        status: u16,
        body: Option<&[u8]>,
        thrown: Option<&Failure>,
    ) {
        let player_score = matches!(self.source, Source::PlayerScore { .. });
        if let Some(f) = thrown {
            let message = f.to_string();
            self.fail(&if player_score {
                player_score_error(&message)
            } else {
                preview_failure(&message)
            });
            return;
        }
        let answer = answer(body);
        if player_score {
            match loading::beatsaver_newest_hash(&answer) {
                Some(hash) => self.request_player_score(net, &hash),
                None => self.fail(&LoadFailure::NoBeatSaverKey(key.to_owned()).to_string()),
            }
            return;
        }
        let map = match BeatSaverMap::read_key(key, status, &answer) {
            Ok(map) => map,
            Err(failure) => {
                self.fail(&failure.to_string());
                return;
            }
        };
        if let Err(e) = self.choose(player, &map.sets) {
            self.fail(&preview_failure(&e));
            return;
        }
        let (m, d) = (self.mode.clone(), self.difficulty.clone());
        self.load_map(net, &map.hash, MapFolder::Unknown, &m, &d);
    }

    fn beatsaver_hash_reply(
        &mut self,
        player: &mut Player,
        net: &mut Net,
        hash: &str,
        folder: MapFolder,
        body: Option<&[u8]>,
    ) {
        if let Some(map) = BeatSaverMap::read_hash(hash, &answer(body)) {
            if let Err(e) = self.choose(player, &map.sets) {
                self.fail(&preview_failure(&e));
                return;
            }
        }
        let (m, d) = (self.mode.clone(), self.difficulty.clone());
        self.load_map(net, hash, folder, &m, &d);
    }

    fn leaderboard_reply(
        &mut self,
        player: &mut Player,
        net: &mut Net,
        id: &str,
        status: u16,
        body: Option<&[u8]>,
        thrown: Option<&Failure>,
    ) {
        if let Some(f) = thrown {
            self.fail(&preview_failure(&f.to_string()));
            return;
        }
        let leaderboard = match Leaderboard::read(id, status, &answer(body)) {
            Ok(leaderboard) => leaderboard,
            Err(failure) => {
                self.fail(&failure.to_string());
                return;
            }
        };
        if let (Some(p), Some(d)) = (&mut self.preview, leaderboard.difficulty) {
            if p.difficulty.as_deref().is_none_or(str::is_empty) {
                p.difficulty = d.difficulty;
                p.mode = d.mode;
            }
        }
        let Leaderboard {
            hash,
            map_folder,
            sets,
            ..
        } = leaderboard;
        match sets {
            Some(sets) => {
                if let Err(e) = self.choose(player, &sets) {
                    self.fail(&preview_failure(&e));
                    return;
                }
            }
            None if !hash.is_empty() => {
                self.request_beatsaver_hash(net, hash, map_folder);
                return;
            }
            None => {}
        }
        let (m, d) = (self.mode.clone(), self.difficulty.clone());
        self.load_map(net, &hash, map_folder, &m, &d);
    }

    /// The whole replay to the player: its info kept, the replay done. Its map's hash, mode and difficulty.
    pub(super) fn replay_whole(
        &mut self,
        player: &mut Player,
        bytes: &[u8],
    ) -> Result<ReplayMap, String> {
        let info = player.replay_whole(bytes).map_err(|e| e.0)?;
        let info: Value = serde_json::from_str(&info).unwrap_or(Value::Null);
        let map: ReplayMap = json::from_value(info.clone());
        self.replay_info = Some(info);
        self.replay_done(player);
        Ok(map)
    }

    fn replay_reply(&mut self, player: &mut Player, net: &mut Net, bytes: &[u8]) {
        self.mark("replay");
        match self.replay_whole(player, bytes) {
            Ok(map) => {
                // A replay alone: the map by its hash.
                if !self.map_requested {
                    self.load_map(
                        net,
                        &map.hash,
                        MapFolder::Unknown,
                        &map.mode,
                        &map.difficulty,
                    );
                } else {
                    self.environment_from_zip(player);
                }
            }
            Err(e) => self.fail(&replay_failure(&e)),
        }
    }

    fn folder_info_reply(&mut self, player: &mut Player, net: &mut Net, bytes: &[u8]) {
        if self.preview_unchosen() {
            player.map_file("Info.dat", bytes);
            if let Err(e) = self.choose_from_info(player) {
                self.fail(&preview_failure(&e));
                return;
            }
        }
        let info = player
            .map_info(bytes)
            .ok()
            .and_then(|t| json::parse::<MapInfo>(t.as_bytes()));
        let Some(info) = info else {
            self.folder_failed(player, net, "info.dat");
            return;
        };
        self.mark("mapInfo");
        self.set_environment(info.environment);
        let folder = self.folder_url.clone().unwrap();
        self.folder_files = info.files.len();
        for entry in &info.files {
            let (name, path) = file_entry(entry);
            let r = net.get(&format!("{folder}{path}"), Cache::Immutable, false);
            self.pending.insert(r, Want::FolderFile(name.to_owned()));
        }
        let song_url = format!("{folder}{}", sources::MIRROR_SONG);
        if self.stream_songs {
            self.song_download = Some(SongDownload {
                rx: net.stream(&song_url),
                url: song_url,
                bytes: 0,
            });
            self.new_song_stream();
        } else {
            let r = net.get(&song_url, Cache::Immutable, false);
            self.pending.insert(r, Want::FolderSong);
        }
        if self.folder_files == 0 {
            player.map_files_done();
            self.folder_files_done(player);
        }
    }

    fn zip_reply(&mut self, player: &mut Player, bytes: Vec<u8>) {
        self.mark("zip");
        let pushed = player
            .map_zip_push(&bytes)
            .and_then(|_| player.map_zip_end());
        if let Err(e) = pushed {
            self.zip_failed(ZipError::Text(e.0));
            return;
        }
        if let Err(e) = self.choose_from_info(player) {
            self.zip_failed(ZipError::Text(e));
            return;
        }
        if self.preview_unchosen() {
            self.zip_failed(ZipError::Text(LoadFailure::NoZipMap.to_string()));
            return;
        }
        self.environment_from_zip(player);
        if let Err(e) = player.map_ready() {
            self.zip_failed(ZipError::Text(e.0));
            return;
        }
        self.zip = Some(bytes);
        self.map_complete = true;
        self.mark("mapFiles");
        self.map_done(player);
    }
}
