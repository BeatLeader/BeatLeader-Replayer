//! The load's requests answered: BeatLeader's score, player score and leaderboard, BeatSaver's map, the mirror's
//! folder, the replay and the map zip.

use bsr_player::Player;
use bsr_shell_core::query::{self, DifficultySet};
use bsr_shell_core::sources;
use serde::Deserialize;
use serde_json::Value;

use super::downloads::SongDownload;
use super::map::{file_entry, MapInfo};
use super::replay_stream::{Layout, ReplayStream};
use super::{keep_map, Loader, Song, Source, Want, CDN_HOST};
use crate::account::{HttpRequest, Method};
use crate::net::{json, uri, Cache, Failure, Net, Reply, Target};

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ScoreReply {
    #[serde(deserialize_with = "json::object")]
    difficulty: Difficulty,
    #[serde(deserialize_with = "json::object")]
    song: ScoreSong,
    #[serde(deserialize_with = "json::string")]
    replay: String,
    #[serde(deserialize_with = "json::object")]
    offsets: Offsets,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Difficulty {
    #[serde(deserialize_with = "json::opt_string")]
    mode_name: Option<String>,
    #[serde(deserialize_with = "json::opt_string")]
    difficulty_name: Option<String>,
    #[serde(deserialize_with = "json::opt_u64")]
    value: Option<u64>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ScoreSong {
    #[serde(deserialize_with = "json::string")]
    hash: String,
    /// Present (a string or not): the mirror's folder is known.
    #[serde(deserialize_with = "json::present")]
    map_folder_url: Option<Value>,
}

/// Byte offsets into the replay file.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Offsets {
    #[serde(deserialize_with = "json::number")]
    frames: f64,
    #[serde(deserialize_with = "json::number")]
    notes: f64,
    #[serde(deserialize_with = "json::number")]
    custom_data: f64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct IdReply {
    #[serde(deserialize_with = "json::id")]
    id: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BeatSaverMap {
    #[serde(deserialize_with = "json::list")]
    versions: Vec<BeatSaverVersion>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BeatSaverVersion {
    #[serde(deserialize_with = "json::opt_string")]
    hash: Option<String>,
    #[serde(rename = "downloadURL", deserialize_with = "json::string")]
    download_url: String,
    #[serde(deserialize_with = "json::list")]
    diffs: Vec<BeatSaverDiff>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BeatSaverDiff {
    #[serde(deserialize_with = "json::string")]
    characteristic: String,
    #[serde(deserialize_with = "json::string")]
    difficulty: String,
    #[serde(deserialize_with = "json::opt_string")]
    label: Option<String>,
}

impl BeatSaverVersion {
    fn sets(&self) -> Vec<DifficultySet> {
        let diffs: Vec<(String, String, Option<String>)> = self
            .diffs
            .iter()
            .map(|d| {
                (
                    d.characteristic.clone(),
                    d.difficulty.clone(),
                    d.label.clone(),
                )
            })
            .collect();
        query::sets_from_beatsaver(&diffs)
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct LeaderboardReply {
    #[serde(deserialize_with = "json::object")]
    difficulty: Difficulty,
    #[serde(deserialize_with = "json::opt_object")]
    song: Option<LeaderboardSong>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct LeaderboardSong {
    #[serde(deserialize_with = "json::list")]
    difficulties: Vec<Difficulty>,
    #[serde(deserialize_with = "json::string")]
    hash: String,
    #[serde(deserialize_with = "json::opt_string")]
    map_folder_url: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct MapByHash {
    #[serde(deserialize_with = "json::opt_string")]
    map_folder_url: Option<String>,
}

/// The fields of the replay's info a load reads.
#[derive(Default, Deserialize)]
#[serde(default)]
struct ReplayMap {
    #[serde(deserialize_with = "json::string")]
    hash: String,
    #[serde(deserialize_with = "json::string")]
    mode: String,
    #[serde(deserialize_with = "json::string")]
    difficulty: String,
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
        let why = || failure.as_ref().map_or_else(String::new, |f| f.to_string());
        match want {
            Want::Score => self.score_reply(player, net, body.as_deref(), failure.as_ref()),
            Want::PlayerScore => {
                match body
                    .as_deref()
                    .and_then(json::parse::<IdReply>)
                    .and_then(|r| r.id)
                {
                    Some(id) => {
                        let r = net.get(&sources::score_url(self.api, &id), Cache::Mutable, false);
                        self.pending.insert(r, Want::Score);
                    }
                    None => self.fail("No score of this player on this map."),
                }
            }
            Want::BeatSaverKey => self.beatsaver_key_reply(player, net, body.as_deref()),
            Want::BeatSaverHash => self.beatsaver_hash_reply(player, net, body.as_deref()),
            Want::Leaderboard => self.leaderboard_reply(player, net, body.as_deref()),
            Want::MapFolderLookup(key) => {
                let folder = body
                    .as_deref()
                    .and_then(json::parse::<MapByHash>)
                    .and_then(|m| m.map_folder_url);
                match folder {
                    Some(f) => self.fetch_folder(net, &f),
                    None => self.zip_fallbacks(net, &key),
                }
            }
            Want::BeatSaverVersions(key) => {
                // The current version's download URL: first when it is this hash, else last.
                let current = body
                    .as_deref()
                    .and_then(json::parse::<BeatSaverMap>)
                    .and_then(|m| m.versions.into_iter().next())
                    .map(|v| (v.hash.unwrap_or_default(), v.download_url));
                let list = sources::zip_fallbacks(
                    &key,
                    current
                        .as_ref()
                        .filter(|(_, u)| !u.is_empty())
                        .map(|(h, u)| (h.as_str(), u.as_str())),
                );
                self.fetch_zip(net, list);
            }
            Want::Replay => match body {
                Some(bytes) => self.replay_reply(player, net, &bytes),
                None => self.fail(&format!("replay: {}", why())),
            },
            Want::FolderInfo => match body {
                Some(bytes) => self.folder_info_reply(player, net, &bytes),
                None => self.folder_failed(player, net, &why()),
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
                None => self.map_net_failed(format!("Map was not found ({})", why())),
            },
        }
        true
    }

    fn score_reply(
        &mut self,
        player: &mut Player,
        net: &mut Net,
        body: Option<&[u8]>,
        failure: Option<&Failure>,
    ) {
        self.mark("score");
        let data = body
            .and_then(|b| serde_json::from_slice::<Value>(b).ok())
            .filter(|d| !d["playerId"].is_null());
        let Some(data) = data else {
            self.fail(&match failure {
                Some(f) => format!("score: {f}"),
                None => "Score not found".into(),
            });
            return;
        };
        let score: ScoreReply = json::from_value(data.clone());
        let mode = score
            .difficulty
            .mode_name
            .unwrap_or_else(|| "Standard".to_owned());
        let difficulty = score
            .difficulty
            .difficulty_name
            .or_else(|| {
                sources::difficulty_from_id(score.difficulty.value.unwrap_or(0) as u32)
                    .map(str::to_owned)
            })
            .unwrap_or_default();
        let hash = score.song.hash;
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
        let folder = score
            .song
            .map_folder_url
            .map(|f| f.as_str().map(str::to_owned));
        let replay = sources::replace_cdn_url(&score.replay, CDN_HOST);
        let offsets = &score.offsets;
        let layout = Layout::of(offsets.frames, offsets.notes, offsets.custom_data);
        let stream = self.stream_replays && !net.is_cached(&replay);
        self.score = Some(data);
        match kept.filter(|_| swapped) {
            Some(k) => {
                self.mode = mode.clone();
                self.difficulty = difficulty.clone();
                self.adopt(player, k);
            }
            None => self.load_map(net, &hash, folder, &mode, &difficulty),
        }
        match layout.filter(|_| stream) {
            Some(layout) => {
                self.stream = Some(ReplayStream::start(net, &replay, layout));
                self.mark("replayStream");
            }
            None => {
                let r = net.get(&replay, Cache::Immutable, false);
                self.pending.insert(r, Want::Replay);
            }
        }
        let id = self.score.as_ref().and_then(|s| json::id_of(&s["id"]));
        if let Some(id) = id.filter(|_| self.count_watch) {
            let url = format!("{}/watched/{}", self.api, uri::encode_component(&id));
            net.call(HttpRequest::new(Method::Get, url, None));
        }
    }

    fn beatsaver_key_reply(&mut self, player: &mut Player, net: &mut Net, body: Option<&[u8]>) {
        let version = body
            .and_then(json::parse::<BeatSaverMap>)
            .and_then(|m| m.versions.into_iter().next());
        let Some(version) = version else {
            self.fail("No BeatSaver map with this key.");
            return;
        };
        let hash = version.hash.as_deref().unwrap_or("").to_lowercase();
        if let Source::PlayerScore {
            player_id,
            difficulty,
            mode,
            context,
            ..
        } = &self.source
        {
            let r = net.get(
                &sources::player_score_url(self.api, context, player_id, &hash, difficulty, mode),
                Cache::Mutable,
                false,
            );
            self.pending.insert(r, Want::PlayerScore);
            return;
        }
        if let Err(e) = self.choose(player, &version.sets()) {
            self.fail(&e);
            return;
        }
        let (m, d) = (self.mode.clone(), self.difficulty.clone());
        self.load_map(net, &hash, None, &m, &d);
    }

    fn beatsaver_hash_reply(&mut self, player: &mut Player, net: &mut Net, body: Option<&[u8]>) {
        let hash = self
            .score
            .as_ref()
            .and_then(|s| s["hash"].as_str())
            .unwrap_or("")
            .to_owned();
        let version = body.and_then(json::parse::<BeatSaverMap>).and_then(|m| {
            m.versions.into_iter().find(|v| {
                v.hash
                    .as_deref()
                    .is_some_and(|h| h.eq_ignore_ascii_case(&hash))
            })
        });
        if let Some(version) = version {
            if let Err(e) = self.choose(player, &version.sets()) {
                self.fail(&e);
                return;
            }
        }
        let (m, d) = (self.mode.clone(), self.difficulty.clone());
        self.load_map(net, &hash, None, &m, &d);
    }

    fn leaderboard_reply(&mut self, player: &mut Player, net: &mut Net, body: Option<&[u8]>) {
        let leaderboard = body.and_then(json::parse::<LeaderboardReply>);
        let Some((difficulty, song)) = leaderboard.and_then(|l| Some((l.difficulty, l.song?)))
        else {
            self.fail("No BeatLeader leaderboard with this id.");
            return;
        };
        if let Some(p) = &mut self.preview {
            if p.difficulty.is_none() {
                p.difficulty = difficulty.difficulty_name;
                p.mode = difficulty.mode_name;
            }
        }
        let diffs: Vec<(String, String, Option<String>)> = song
            .difficulties
            .into_iter()
            .map(|d| {
                (
                    d.mode_name.unwrap_or_default(),
                    d.difficulty_name.unwrap_or_default(),
                    None,
                )
            })
            .collect();
        if !diffs.is_empty() {
            if let Err(e) = self.choose(player, &query::sets_from_beatsaver(&diffs)) {
                self.fail(&e);
                return;
            }
        }
        let (m, d) = (self.mode.clone(), self.difficulty.clone());
        self.load_map(net, &song.hash, Some(song.map_folder_url), &m, &d);
    }

    fn replay_reply(&mut self, player: &mut Player, net: &mut Net, bytes: &[u8]) {
        self.mark("replay");
        match player.replay_whole(bytes) {
            Ok(info) => {
                let info: Value = serde_json::from_str(&info).unwrap_or(Value::Null);
                let map: ReplayMap = json::from_value(info.clone());
                self.replay_info = Some(info);
                self.replay_done(player);
                // A replay alone: the map by its hash.
                if !self.map_requested {
                    self.load_map(net, &map.hash, None, &map.mode, &map.difficulty);
                } else {
                    self.environment_from_zip(player);
                }
            }
            Err(e) => self.fail(&format!("replay: {}", e.0)),
        }
    }

    fn folder_info_reply(&mut self, player: &mut Player, net: &mut Net, bytes: &[u8]) {
        if self.preview_unchosen() {
            player.map_file("Info.dat", bytes);
            if let Err(e) = self.choose_from_info(player) {
                self.fail(&e);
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
            self.fail(&format!("map zip: {}", e.0));
            return;
        }
        if let Err(e) = self.choose_from_info(player) {
            self.fail(&e);
            return;
        }
        if self.preview_unchosen() {
            self.fail("This zip holds no map (no Info.dat).");
            return;
        }
        self.environment_from_zip(player);
        if let Err(e) = player.map_ready() {
            self.fail(&format!("This map does not play: {}", e.0));
            return;
        }
        self.zip = Some(bytes);
        self.map_complete = true;
        self.mark("mapFiles");
        self.map_done(player);
    }
}
