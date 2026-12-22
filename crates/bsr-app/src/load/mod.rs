//! One load: the score, the replay, the map (CustomLevels, the map folder mirror, the zips in fallback order), the
//! song and the environment, then the session in setup slices. Replies arrive on the main thread and feed bsr-player.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

use bsr_player::Player;
use bsr_shell_core::loading::{preview_failure, LoadFailure, MapFolder, MapSources, MAP_NOT_FOUND};
use bsr_shell_core::query::{self, DifficultySet};
use bsr_shell_core::sources;
use serde_json::Value;

use crate::audio::SongPiece;
use crate::net::{Cache, Net};

mod downloads;
mod live;
mod map;
mod replay_stream;
mod replies;
mod source;
mod tarf;

pub use live::LiveMap;
pub use map::find_file;
pub use source::{local_source, source_of_text, PreviewMap, Source};
pub use tarf::Recorded;

use downloads::{LocalFind, LocalRetry, SongDownload, ZipDownload};
use map::sets_of;
use replay_stream::ReplayStream;

const CDN_HOST: &str = "replayer.beatleader.com";

#[derive(Clone, Debug)]
pub struct LocalMap {
    pub dir: PathBuf,
    /// Info.dat and the played difficulty's files, as the folder names them: the hot reload watches them.
    pub watched: Vec<PathBuf>,
}

pub enum Song {
    Bytes(Vec<u8>),
    /// Bytes as they arrive (downloading or inflating). A later stream replaces an earlier one (the zip's entry
    /// guess was wrong, or the folder failed).
    Stream(Receiver<SongPiece>),
    /// No song in the map, or a failed fetch.
    None,
}

/// What a request was for.
#[derive(Debug)]
enum Want {
    Score,
    PlayerScore,
    /// A map preview's or a player's score's map by its BeatSaver key.
    BeatSaverKey(String),
    /// A map preview's difficulties by its hash; then the map from `folder`.
    BeatSaverHash {
        hash: String,
        folder: MapFolder,
    },
    /// A map preview's leaderboard by its id.
    Leaderboard(String),
    /// The mirror's folder of the map's key.
    MapFolderLookup,
    BeatSaverVersions(String),
    Replay,
    /// A TARF recording and its map's zip when given.
    Tarf(Option<String>),
    FolderInfo,
    FolderFile(String),
    FolderSong,
    Zip(Vec<String>),
}

/// The load a map zip is for: its failure reads as the page's for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ZipFor {
    /// A replay's map or a map preview's by its hash: the CustomLevels folder is searched once more.
    Map,
    /// A map preview's zip link or file.
    Link,
    /// ?map=&bsor=: the error as it is.
    Files,
}

/// A map zip's error.
#[derive(Debug)]
enum ZipError {
    /// Every zip of the map failed.
    NotFound,
    /// A zip link's answer.
    Status(u16),
    /// The player's or the transport's words.
    Text(String),
}

impl ZipError {
    fn message(&self) -> String {
        match self {
            ZipError::NotFound => MAP_NOT_FOUND.to_owned(),
            ZipError::Status(status) => LoadFailure::ZipLinkStatus(*status).to_string(),
            ZipError::Text(text) => text.clone(),
        }
    }

    /// As the page's String(error) writes it: the page throws the misses as Errors.
    fn js_string(&self) -> String {
        match self {
            ZipError::Text(text) => text.clone(),
            other => format!("Error: {}", other.message()),
        }
    }
}

/// A preview's wanted mode and difficulty, and whether the played one was chosen.
struct Preview {
    pass_through: bool,
    mode: Option<String>,
    difficulty: Option<String>,
    chosen: bool,
}

/// (name, ms since the load's start)
pub type Marks = Vec<(String, f64)>;

pub struct Loader {
    /// Range-stream the replay (downloadFilesFirst off); set before the score answers.
    pub stream_replays: bool,
    pub start_time: f64,
    stream: Option<ReplayStream>,
    /// How far the streamed replay's frames reach (s); None once all are in or when the replay came whole.
    pub frames_to: Option<f64>,
    /// Stream the song while it downloads (downloadFilesFirst off); set before the map is asked for.
    pub stream_songs: bool,
    /// ?mirror=0 clears it: maps from BeatLeader's map folder mirror when it has them.
    pub mirror: bool,
    /// The viewer's CustomLevels folder, searched first for a map by its hash; set before the map is asked for.
    pub custom_levels: Option<PathBuf>,
    /// None: the hash cache stays in memory.
    pub hash_cache: Option<PathBuf>,
    local_find: Option<LocalFind>,
    /// The hash the map downloads were for.
    map_lookup: Option<String>,
    /// Where the map's files come from (a failed mirror falls back to its zips).
    map_sources: Option<MapSources>,
    zip_for: ZipFor,
    local_retry: Option<LocalRetry>,
    local_retried: bool,
    song_download: Option<SongDownload>,
    zip_download: Option<ZipDownload>,
    song_pieces: Option<Sender<SongPiece>>,
    /// Else a zip's song comes whole after the session.
    pub song_streamed: bool,
    whole_song_taken: bool,
    /// The folder failed while its song streamed: the app takes the next song though it handled one.
    pub song_renew: bool,
    pub source: Source,
    pub mode: String,
    pub difficulty: String,
    preview: Option<Preview>,
    pub replay_ready: bool,
    pub map_ready: bool,
    pub started: bool,
    pub session: Option<Value>,
    pub environment: Option<String>,
    map_requested: bool,
    pub folder_url: Option<String>,
    pub cover_zips: Vec<String>,
    pending: HashMap<u64, Want>,
    folder_files: usize,
    pub song: Option<Song>,
    pub replay_info: Option<Value>,
    /// A TARF recording's own colors and HitScoreVisualizer config, until the app takes them.
    pub recorded: Option<Recorded>,
    pub score: Option<Value>,
    pub local: Option<LocalMap>,
    /// Vivify's bundles and a song entry read it.
    pub zip: Option<Vec<u8>>,
    pub zip_url: Option<String>,
    pub failed: Option<String>,
    pub status: String,
    pub map_complete: bool,
    pub marks: Marks,
    started_at: Instant,
    api: &'static str,
    /// ?env= or the setting: the pack to play in instead of the map's.
    pub env_override: Option<String>,
    /// The preview's difficulty sets and the pick.
    pub sets: Vec<DifficultySet>,
    pub pick: Option<query::Pick>,
    /// 40 hex characters, lower case.
    pub map_hash: Option<String>,
    /// A map-view switch's map, kept until the score says whether it is the same map and difficulty.
    keep: Option<KeptMap>,
    /// The replay was swapped in on the kept map.
    pub swapped: bool,
    /// The kept map did not fit: the load went on as a fresh one (the song loads anew).
    pub unswapped: bool,
    /// A Zen Mode preview's walls code; None: Auto-cut / Pass-through.
    pub zen_walls: Option<u32>,
    /// A fresh Zen preview waits until the app has read the map's _forceZenModeWalls: [`Loader::start_zen`].
    pub zen_hold: bool,
    /// A map-view switch staged beside the playing session: the app brackets this loader's player calls with
    /// Player::stage_focus. `now`: the song's time (the replay is ready a few seconds past it).
    pub staged: bool,
    pub now: Option<f64>,
    /// The score's watch counts for the logged-in viewer (GET /watched/<id>).
    pub count_watch: bool,
}

/// The previous loader's map state a map-view switch takes over: nothing is fetched again.
#[derive(Clone, Debug, Default)]
pub struct KeptMap {
    pub hash: Option<String>,
    pub mode: String,
    pub difficulty: String,
    folder_url: Option<String>,
    cover_zips: Vec<String>,
    zip: Option<Vec<u8>>,
    local: Option<LocalMap>,
    environment: Option<String>,
    env_override: Option<String>,
    sets: Vec<DifficultySet>,
}

/// Whether the player keeps the map for a map-view switch: swapped in place, or staged beside the playing session
/// (and focused on it for the rest of the call).
fn keep_map(staged: bool, player: &mut Player, mode: &str, difficulty: &str) -> bool {
    if staged {
        player.stage_replay(mode, difficulty) && player.stage_focus(true)
    } else {
        player.swap_replay(mode, difficulty)
    }
}

fn is_url(s: &str) -> bool {
    s.starts_with("http://") || s.starts_with("https://")
}

fn get_or_file(net: &mut Net, s: &str, cache: Cache) -> u64 {
    if is_url(s) {
        net.get(s, cache, false)
    } else {
        net.file(Path::new(s), false)
    }
}

/// The environment a session or a map info names.
fn environment_of(value: &Value) -> Option<String> {
    value["environment"].as_str().map(str::to_owned)
}

impl Loader {
    fn blank(source: &Source) -> Loader {
        Loader {
            source: source.clone(),
            mode: String::new(),
            difficulty: String::new(),
            preview: None,
            replay_ready: false,
            map_ready: false,
            started: false,
            session: None,
            environment: None,
            map_requested: false,
            folder_url: None,
            cover_zips: Vec::new(),
            pending: HashMap::new(),
            folder_files: 0,
            song: None,
            replay_info: None,
            recorded: None,
            stream_replays: false,
            start_time: 0.0,
            stream: None,
            frames_to: None,
            stream_songs: false,
            mirror: true,
            custom_levels: None,
            hash_cache: None,
            local_find: None,
            map_lookup: None,
            map_sources: None,
            zip_for: ZipFor::Map,
            local_retry: None,
            local_retried: false,
            song_download: None,
            zip_download: None,
            song_pieces: None,
            song_streamed: false,
            whole_song_taken: false,
            song_renew: false,
            score: None,
            local: None,
            zip: None,
            zip_url: None,
            failed: None,
            status: String::new(),
            map_complete: false,
            marks: Vec::new(),
            started_at: Instant::now(),
            api: sources::api_url(CDN_HOST),
            env_override: None,
            sets: Vec::new(),
            pick: None,
            map_hash: None,
            keep: None,
            swapped: false,
            unswapped: false,
            zen_walls: None,
            zen_hold: false,
            staged: false,
            now: None,
            count_watch: false,
        }
    }

    /// Starts a held Zen preview ([`Loader::zen_hold`]) with the walls the settings hold now.
    pub fn start_zen(&mut self, player: &mut Player, walls: u32) {
        self.zen_hold = false;
        self.zen_walls = Some(walls);
        self.try_start(player);
    }

    pub fn wants(&self, id: u64) -> bool {
        self.pending.contains_key(&id)
    }

    /// A staged switch given up hands the map zip back to the load that plays on.
    pub fn take_zip(&mut self) -> Option<Vec<u8>> {
        self.zip
            .take()
            .or_else(|| self.keep.as_mut().and_then(|k| k.zip.take()))
    }

    pub fn give_zip(&mut self, zip: Vec<u8>) {
        if self.zip.is_none() {
            self.zip = Some(zip);
        }
    }

    /// This loader's map, for the next load of a map-view switch.
    pub fn take_map(&mut self) -> KeptMap {
        KeptMap {
            hash: self.map_hash.clone(),
            mode: self.mode.clone(),
            difficulty: self.difficulty.clone(),
            folder_url: self.folder_url.clone(),
            cover_zips: self.cover_zips.clone(),
            zip: self.zip.take(),
            local: self.local.clone(),
            environment: self
                .environment
                .clone()
                .or_else(|| self.session.as_ref().and_then(environment_of)),
            env_override: self.env_override.clone(),
            sets: self.sets.clone(),
        }
    }

    /// A switch inside the map view on the map the player still has: a preview swaps at once,
    /// a score once its data names the same map and difficulty. When the map can't be kept, the load goes on as a fresh
    /// one (`unswapped`: the caller loads the song again). A staged preview's constructor ends focused on the switch.
    pub fn swap(
        source: Source,
        kept: KeptMap,
        player: &mut Player,
        net: &mut Net,
        staged: bool,
        zen_walls: Option<u32>,
    ) -> Loader {
        match &source {
            Source::Score(id) => {
                let mut l = Loader::blank(&source);
                l.staged = staged;
                l.keep = Some(kept);
                l.request_score(net, id);
                l
            }
            Source::Preview {
                mode,
                difficulty,
                pass_through,
                ..
            } => {
                let m = mode.clone().unwrap_or_else(|| kept.mode.clone());
                let d = difficulty
                    .clone()
                    .unwrap_or_else(|| kept.difficulty.clone());
                if !keep_map(staged, player, &m, &d) {
                    let mut l = Loader::new(source.clone(), player, net);
                    l.unswapped = true;
                    l.zen_walls = zen_walls;
                    l.zen_hold = zen_walls.is_some();
                    return l;
                }
                let mut l = Loader::blank(&source);
                l.staged = staged;
                l.zen_walls = zen_walls;
                l.preview = Some(Preview {
                    pass_through: *pass_through,
                    mode: Some(m),
                    difficulty: Some(d),
                    chosen: false,
                });
                l.replay_ready = true;
                let sets = if kept.sets.is_empty() {
                    sets_of(player).unwrap_or_default()
                } else {
                    kept.sets.clone()
                };
                if let Err(e) = l.choose(player, &sets) {
                    l.fail(&e);
                    return l;
                }
                l.adopt(player, kept);
                l
            }
            _ => {
                let mut l = Loader::new(source.clone(), player, net);
                l.unswapped = true;
                l.zen_walls = zen_walls;
                l
            }
        }
    }

    /// The kept map is done; the setup starts with the replay.
    fn adopt(&mut self, player: &mut Player, kept: KeptMap) {
        self.swapped = true;
        self.map_requested = true;
        if self.mode.is_empty() {
            self.mode = kept.mode;
            self.difficulty = kept.difficulty;
        }
        self.map_hash = self.map_hash.take().or(kept.hash);
        self.folder_url = kept.folder_url;
        self.cover_zips = kept.cover_zips;
        self.zip = kept.zip;
        self.local = kept.local;
        self.env_override = kept.env_override;
        if let Some(e) = kept.environment {
            self.set_environment(Some(e));
        }
        self.map_complete = true;
        self.mark("mapFiles");
        self.map_done(player);
    }

    pub fn new(source: Source, player: &mut Player, net: &mut Net) -> Loader {
        let mut l = Loader::blank(&source);
        player.reset("", "");
        match source {
            // App::open opens a playlist's panel or the live view instead.
            Source::Playlist(_) => l.fail("a playlist is not a load"),
            Source::Live(_) => l.fail("a live stream is not a load"),
            Source::Score(id) | Source::MapScore { score_id: id, .. } => l.request_score(net, &id),
            Source::Link(link) => {
                let url = if is_url(&link) {
                    sources::normalize_link(&sources::replace_cdn_url(&link, CDN_HOST), l.api)
                } else {
                    link
                };
                let r = get_or_file(net, &url, Cache::Immutable);
                l.pending.insert(r, Want::Replay);
            }
            Source::Tarf { path, map } => {
                l.status = "TARF replay".into();
                let r = get_or_file(net, &path, Cache::Immutable);
                l.pending.insert(r, Want::Tarf(map));
            }
            Source::Files { map, bsor } => {
                let r = get_or_file(net, &bsor, Cache::Immutable);
                l.pending.insert(r, Want::Replay);
                l.map_requested = true;
                l.zip_for = ZipFor::Files;
                let z = get_or_file(net, &map, Cache::Immutable);
                l.pending.insert(z, Want::Zip(Vec::new()));
            }
            Source::PlayerScore {
                ref id, ref hash, ..
            } => {
                l.status = "score".into();
                match hash {
                    Some(h) => l.request_player_score(net, h),
                    None => {
                        // the page's template string writes a missing key as "null"
                        let key = id.clone().unwrap_or_else(|| "null".into());
                        let r = net.get(&sources::beatsaver_by_id(&key), Cache::Mutable, false);
                        l.pending.insert(r, Want::BeatSaverKey(key));
                    }
                }
            }
            Source::Preview {
                map,
                mode,
                difficulty,
                pass_through,
            } => {
                l.preview = Some(Preview {
                    pass_through,
                    mode,
                    difficulty,
                    chosen: false,
                });
                l.replay_ready = true;
                l.request_preview_map(player, net, map);
            }
        }
        l
    }

    fn request_score(&mut self, net: &mut Net, id: &str) {
        self.status = format!("score {id}");
        let r = net.get(&sources::score_url(self.api, id), Cache::Mutable, false);
        self.pending.insert(r, Want::Score);
    }

    /// A player's score on the map `hash` (Source::PlayerScore's).
    fn request_player_score(&mut self, net: &mut Net, hash: &str) {
        let Source::PlayerScore {
            player_id,
            difficulty,
            mode,
            context,
            ..
        } = &self.source
        else {
            return;
        };
        let url = sources::player_score_url(self.api, context, player_id, hash, difficulty, mode);
        let r = net.get(&url, Cache::Mutable, false);
        self.pending.insert(r, Want::PlayerScore);
    }

    fn request_preview_map(&mut self, player: &mut Player, net: &mut Net, map: PreviewMap) {
        match map {
            PreviewMap::Zip(z) => {
                self.map_requested = true;
                self.zip_for = ZipFor::Link;
                let url = if is_url(&z) {
                    sources::normalize_link(&z, self.api)
                } else {
                    z
                };
                let r = get_or_file(net, &url, Cache::Immutable);
                self.pending.insert(r, Want::Zip(Vec::new()));
            }
            PreviewMap::Folder(dir) => {
                self.map_requested = true;
                if let Err(e) = self.load_local(player, &dir, true) {
                    self.fail(&preview_failure(&e));
                }
            }
            PreviewMap::Key(k) => {
                self.status = "BeatSaver".into();
                let r = net.get(&sources::beatsaver_by_id(&k), Cache::Mutable, false);
                self.pending.insert(r, Want::BeatSaverKey(k));
            }
            PreviewMap::Hash(h) => self.request_beatsaver_hash(net, h, MapFolder::Unknown),
            PreviewMap::Leaderboard(id) => {
                self.status = "leaderboard".into();
                let r = net.get(
                    &sources::leaderboard_url(self.api, &id, 1, 1),
                    Cache::Mutable,
                    false,
                );
                self.pending.insert(r, Want::Leaderboard(id));
            }
        }
    }

    /// The picker's list before the files (an unpublished hash: the info's, once it is in), then the map.
    fn request_beatsaver_hash(&mut self, net: &mut Net, hash: String, folder: MapFolder) {
        let r = net.get(&sources::beatsaver_by_hash(&hash), Cache::Mutable, false);
        self.pending.insert(r, Want::BeatSaverHash { hash, folder });
    }

    pub fn mark(&mut self, name: &str) {
        let ms = self.started_at.elapsed().as_secs_f64() * 1000.0;
        self.marks.push((name.to_owned(), ms));
    }

    fn fail(&mut self, message: &str) {
        if self.failed.is_none() {
            self.failed = Some(message.to_owned());
        }
    }

    pub fn is_preview(&self) -> bool {
        self.preview.is_some()
    }

    fn map_done(&mut self, player: &mut Player) {
        self.map_ready = true;
        self.try_start(player);
    }

    fn replay_done(&mut self, player: &mut Player) {
        self.replay_ready = true;
        self.try_start(player);
    }

    fn try_start(&mut self, player: &mut Player) {
        if self.started
            || !self.replay_ready
            || !self.map_ready
            || self.failed.is_some()
            || (self.zen_hold && self.zen_walls.is_some())
        {
            return;
        }
        let started = match (
            self.preview.as_ref().map(|p| p.pass_through),
            self.zen_walls,
        ) {
            (Some(_), Some(walls)) => player.start_preview_zen(walls),
            (Some(pass), None) => player.start_preview(pass),
            (None, _) => player.start(),
        };
        match started {
            Ok(true) => {
                self.started = true;
                self.mark("setupStart");
            }
            Ok(false) => {}
            Err(e) => self.fail(&e.0),
        }
    }

    /// One setup slice per frame until the session.
    pub fn step_setup(&mut self, player: &mut Player, ms: f64) {
        if !self.started || self.session.is_some() || self.failed.is_some() {
            return;
        }
        match player.setup_step(ms) {
            Ok(Some(json)) => {
                self.mark("session");
                let session: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
                self.set_environment(environment_of(&session));
                self.session = Some(session);
                self.whole_zip_song(player);
            }
            Ok(None) => {}
            Err(e) => self.fail(&e.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ZipError;
    use bsr_shell_core::loading::{preview_failure, replay_map_failure};

    #[test]
    fn zip_failures_read_as_the_page_writes_them() {
        assert_eq!(
            replay_map_failure(&ZipError::NotFound.js_string()),
            "map: Error: Map was not found"
        );
        assert_eq!(ZipError::NotFound.js_string(), "Error: Map was not found");
        assert_eq!(
            preview_failure(&ZipError::Status(404).message()),
            "The zip link answered 404 (not found)."
        );
        assert_eq!(
            preview_failure(&ZipError::Text("no notes".into()).message()),
            "This map does not play: no notes."
        );
        assert_eq!(ZipError::Text("bad zip".into()).js_string(), "bad zip");
    }
}
