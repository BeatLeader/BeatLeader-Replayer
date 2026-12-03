//! One load (web/loader.js): the score, the replay, the map (CustomLevels, the map folder mirror,
//! the zips in fallback order), the song and the environment, then the session in setup slices. Replies arrive on the
//! main thread and feed bsr-player in the page's order.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use bsr_player::Player;
use bsr_shell::query::{self, DifficultySet, MapSource};
use bsr_shell::sources;
use serde_json::Value;

use crate::net::{Cache, Net, Reply, Stream};

#[derive(Clone, Debug)]
pub enum Source {
    Score(String),
    /// A .bsor URL or path: the map by the replay's hash.
    Link(String),
    /// URLs or paths.
    Files {
        map: String,
        bsor: String,
    },
    PlayerScore {
        id: Option<String>,
        hash: Option<String>,
        player_id: String,
        difficulty: String,
        mode: String,
        context: String,
    },
    Preview {
        map: PreviewMap,
        mode: Option<String>,
        difficulty: Option<String>,
        pass_through: bool,
    },
    /// A replay inside the map view opened cold (?hash= / ?id= + scoreId).
    MapScore {
        score_id: String,
        map: PreviewMap,
    },
    /// A BeatLeader playlist id or guid.
    Playlist(String),
}

#[derive(Clone, Debug)]
pub enum PreviewMap {
    Key(String),
    Hash(String),
    /// URL or path.
    Zip(String),
    Folder(PathBuf),
    Leaderboard(String),
}

impl From<MapSource> for PreviewMap {
    fn from(source: MapSource) -> PreviewMap {
        match source {
            MapSource::Key(k) => PreviewMap::Key(k),
            MapSource::Hash(h) => PreviewMap::Hash(h),
            MapSource::Zip(z) => PreviewMap::Zip(z),
        }
    }
}

impl Source {
    pub fn from_query(load: query::Load) -> Option<Source> {
        Some(match load {
            query::Load::Score { score_id, .. } => Source::Score(score_id),
            query::Load::Link { link, .. } => Source::Link(link),
            query::Load::Files { map, bsor } => Source::Files { map, bsor },
            query::Load::PlayerScore {
                id,
                hash,
                player_id,
                difficulty,
                mode,
                context,
            } => Source::PlayerScore {
                id,
                hash,
                player_id,
                difficulty,
                mode,
                context,
            },
            query::Load::Preview {
                source,
                difficulty,
                mode,
            } => Source::Preview {
                map: source.into(),
                mode,
                difficulty,
                pass_through: false,
            },
            query::Load::Playlist { playlist } => {
                Source::Playlist(query::parse_playlist_id(&playlist).unwrap_or(playlist))
            }
            query::Load::MapScore {
                score_id, source, ..
            } => Source::MapScore {
                score_id,
                map: source.into(),
            },
        })
    }

    pub fn preview(map: PreviewMap) -> Source {
        Source::Preview {
            map,
            mode: None,
            difficulty: None,
            pass_through: false,
        }
    }

    pub fn is_preview(&self) -> bool {
        matches!(self, Source::Preview { .. })
    }
}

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
    Stream(Receiver<crate::audio::SongPiece>),
    /// No song in the map, or a failed fetch.
    None,
}

/// The map folder's song downloading into the song's decode.
struct SongDownload {
    rx: Receiver<Stream>,
    url: String,
    bytes: usize,
}

/// A map zip pushed into the player as it downloads; `fallbacks` are tried when it fails
/// before its first bytes. Vivify's bundles read the whole zip.
struct ZipDownload {
    rx: Receiver<Stream>,
    url: String,
    fallbacks: Vec<String>,
    bytes: Vec<u8>,
}

#[derive(Debug)]
enum Want {
    Score,
    PlayerScore,
    BeatSaverKey,
    BeatSaverHash,
    Leaderboard,
    MapFolderLookup(String),
    BeatSaverVersions(String),
    Replay,
    FolderInfo,
    FolderFile(String),
    FolderSong,
    Zip(Vec<String>),
}

/// (name, ms since the load's start), as the page's bsr.timing.
pub type Marks = Vec<(String, f64)>;

/// A replay frame record's size in bytes.
const FRAME_SIZE: u64 = 92;
/// A streamed replay is ready once its frames reach this many seconds past the start time.
const READY_AHEAD: f64 = 5.0;

/// One range request: its stream (None once done), the bytes so far, whether it ended.
type Range = (Option<Receiver<Stream>>, Vec<u8>, bool);

/// The replay streamed by the score's offsets: range requests for the head, the tail (from one frame early: the
/// last frame), the frames, then the custom data. A failure before ready downloads the replay whole.
struct ReplayStream {
    url: String,
    opener: crate::net::Opener,
    /// framesAt, framesEnd, customDataAt
    layout: (u64, u64, Option<u64>),
    head: Range,
    tail: Range,
    frames: Range,
    custom: Range,
    /// 1: head pushed, 2: tail pushed, 3: all frames pushed.
    stage: u8,
    pushed: usize,
    ready: bool,
    custom_pushed: bool,
}

impl ReplayStream {
    /// The tail request starts with the last frame when there is one.
    fn lead(&self) -> usize {
        if self.layout.1 >= self.layout.0 + 4 + FRAME_SIZE {
            FRAME_SIZE as usize
        } else {
            0
        }
    }
}

/// Ok(true) once the request ended.
fn drain(r: &mut Range) -> Result<bool, String> {
    let Some(rx) = &r.0 else { return Ok(r.2) };
    while let Ok(m) = rx.try_recv() {
        match m {
            Stream::Data(d) => r.1.extend_from_slice(&d),
            Stream::Done { .. } => {
                r.2 = true;
                r.0 = None;
                return Ok(true);
            }
            Stream::Failed { message, .. } => return Err(message),
        }
    }
    Ok(r.2)
}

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
    /// The running search: its answer, the hash, the folder URL to download from otherwise.
    local_find: Option<(
        Receiver<crate::customlevels::Found>,
        String,
        Option<Option<String>>,
    )>,
    /// The 40-character hash the map downloads were for.
    map_lookup: Option<String>,
    /// The second CustomLevels search once the downloads failed (the download's message), and whether it ran.
    local_retry: Option<(Receiver<crate::customlevels::Found>, String)>,
    local_retried: bool,
    song_dl: Option<SongDownload>,
    zip_dl: Option<ZipDownload>,
    song_tx: Option<std::sync::mpsc::Sender<crate::audio::SongPiece>>,
    /// Else a zip's song comes whole after the session.
    pub song_streamed: bool,
    whole_song_taken: bool,
    /// The folder failed while its song streamed: the app takes the next song though it handled one.
    pub song_renew: bool,
    pub source: Source,
    pub mode: String,
    pub difficulty: String,
    /// (pass_through, mode, difficulty, chosen)
    preview: Option<(bool, Option<String>, Option<String>, bool)>,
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
    pub score: Option<Value>,
    pub local: Option<LocalMap>,
    /// Vivify's bundles and a song entry read it.
    pub zip: Option<Vec<u8>>,
    pub zip_url: Option<String>,
    pub failed: Option<String>,
    pub status: String,
    pub map_complete: bool,
    pub marks: Marks,
    t0: std::time::Instant,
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
    /// Player::stage_focus. `now`: the song's time (the replay is ready READY_AHEAD past it).
    pub staged: bool,
    pub now: Option<f64>,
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

fn json(bytes: &[u8]) -> Option<Value> {
    serde_json::from_slice(bytes).ok()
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

/// Case-insensitive, one subfolder level deep.
pub fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.is_file() {
        return Some(exact);
    }
    let lower = name.to_lowercase().replace('\\', "/");
    let (sub, file) = match lower.rsplit_once('/') {
        Some((s, f)) => (Some(s.to_owned()), f.to_owned()),
        None => (None, lower.clone()),
    };
    let base = match sub {
        Some(s) => std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .find(|e| e.file_name().to_string_lossy().to_lowercase() == s)?
            .path(),
        None => dir.to_owned(),
    };
    std::fs::read_dir(&base)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().to_lowercase() == file)
        .map(|e| e.path())
}

fn sets_of(player: &Player) -> Option<Vec<DifficultySet>> {
    let v: Value = serde_json::from_str(&player.map_difficulties()).ok()?;
    Some(
        v.as_array()?
            .iter()
            .map(|s| DifficultySet {
                characteristic: s["characteristic"].as_str().unwrap_or("").to_owned(),
                difficulties: s["difficulties"].as_array().map_or_else(Vec::new, |d| {
                    d.iter()
                        .map(|d| query::Difficulty {
                            difficulty: d["difficulty"].as_str().unwrap_or("").to_owned(),
                            rank: d["rank"].as_i64().unwrap_or(0) as i32,
                            label: d["label"].as_str().map(str::to_owned),
                        })
                        .collect()
                }),
            })
            .collect(),
    )
}

fn sets_from_beatsaver_version(v: &Value) -> Vec<DifficultySet> {
    let diffs: Vec<(String, String, Option<String>)> =
        v["diffs"].as_array().map_or_else(Vec::new, |d| {
            d.iter()
                .map(|d| {
                    (
                        d["characteristic"].as_str().unwrap_or("").to_owned(),
                        d["difficulty"].as_str().unwrap_or("").to_owned(),
                        d["label"].as_str().map(str::to_owned),
                    )
                })
                .collect()
        });
    query::sets_from_beatsaver(&diffs)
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
            local_retry: None,
            local_retried: false,
            song_dl: None,
            zip_dl: None,
            song_tx: None,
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
            t0: std::time::Instant::now(),
            api: sources::api_url("replayx.beatleader.com"),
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
            environment: self.environment.clone().or_else(|| {
                self.session
                    .as_ref()
                    .and_then(|s| s["environment"].as_str().map(str::to_owned))
            }),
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
                l.status = format!("score {id}");
                l.keep = Some(kept);
                let r = net.get(&sources::score_url(l.api, id), Cache::Mutable, false);
                l.pending.insert(r, Want::Score);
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
                l.preview = Some((*pass_through, Some(m.clone()), Some(d.clone()), false));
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
            // App::open opens a playlist's panel instead.
            Source::Playlist(_) => l.fail("a playlist is not a load"),
            Source::Score(id) | Source::MapScore { score_id: id, .. } => {
                l.status = format!("score {id}");
                let r = net.get(&sources::score_url(l.api, &id), Cache::Mutable, false);
                l.pending.insert(r, Want::Score);
            }
            Source::Link(link) => {
                let url = if is_url(&link) {
                    sources::normalize_link(
                        &sources::replace_cdn_url(&link, "replayx.beatleader.com"),
                        l.api,
                    )
                } else {
                    link
                };
                let r = get_or_file(net, &url, Cache::Immutable);
                l.pending.insert(r, Want::Replay);
            }
            Source::Files { map, bsor } => {
                let r = get_or_file(net, &bsor, Cache::Immutable);
                l.pending.insert(r, Want::Replay);
                l.map_requested = true;
                let z = get_or_file(net, &map, Cache::Immutable);
                l.pending.insert(z, Want::Zip(Vec::new()));
            }
            Source::PlayerScore {
                ref id,
                ref hash,
                ref player_id,
                ref difficulty,
                ref mode,
                ref context,
            } => match hash {
                Some(h) => {
                    let r = net.get(
                        &sources::player_score_url(l.api, context, player_id, h, difficulty, mode),
                        Cache::Mutable,
                        false,
                    );
                    l.pending.insert(r, Want::PlayerScore);
                }
                None => {
                    let r = net.get(
                        &sources::beatsaver_by_id(id.as_deref().unwrap_or("")),
                        Cache::Mutable,
                        false,
                    );
                    l.pending.insert(r, Want::BeatSaverKey);
                }
            },
            Source::Preview {
                map,
                mode,
                difficulty,
                pass_through,
            } => {
                l.preview = Some((pass_through, mode, difficulty, false));
                l.replay_ready = true;
                match map {
                    PreviewMap::Zip(z) => {
                        l.map_requested = true;
                        let url = if is_url(&z) {
                            sources::normalize_link(&z, l.api)
                        } else {
                            z
                        };
                        let r = get_or_file(net, &url, Cache::Immutable);
                        l.pending.insert(r, Want::Zip(Vec::new()));
                    }
                    PreviewMap::Folder(dir) => {
                        l.map_requested = true;
                        if let Err(e) = l.load_local(player, &dir, true) {
                            l.fail(&e);
                        }
                    }
                    PreviewMap::Key(k) => {
                        l.status = "BeatSaver".into();
                        let r = net.get(&sources::beatsaver_by_id(&k), Cache::Mutable, false);
                        l.pending.insert(r, Want::BeatSaverKey);
                    }
                    PreviewMap::Hash(h) => {
                        let r = net.get(&sources::beatsaver_by_hash(&h), Cache::Mutable, false);
                        l.pending.insert(r, Want::BeatSaverHash);
                        // The hash for load_map once BeatSaver answers.
                        l.score = Some(serde_json::json!({ "hash": h }));
                    }
                    PreviewMap::Leaderboard(id) => {
                        let r = net.get(
                            &sources::leaderboard_url(l.api, &id, 1, 1),
                            Cache::Mutable,
                            false,
                        );
                        l.pending.insert(r, Want::Leaderboard);
                    }
                }
            }
        }
        l
    }

    pub fn mark(&mut self, name: &str) {
        let ms = self.t0.elapsed().as_secs_f64() * 1000.0;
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

    /// The preview's played difficulty.
    fn choose(&mut self, player: &mut Player, sets: &[DifficultySet]) -> Result<(), String> {
        let Some(p) = &mut self.preview else {
            return Ok(());
        };
        let pick = query::pick_difficulty(sets, p.1.as_deref(), p.2.as_deref())
            .ok_or("This map has no playable difficulty.")?;
        p.3 = true;
        self.sets = sets.to_vec();
        self.pick = Some(pick.clone());
        self.mode = pick.characteristic;
        self.difficulty = pick.difficulty;
        player.set_played(&self.mode, &self.difficulty);
        Ok(())
    }

    fn choose_from_info(&mut self, player: &mut Player) -> Result<(), String> {
        if !self.preview.as_ref().is_some_and(|p| !p.3) {
            return Ok(());
        }
        match sets_of(player) {
            Some(sets) => self.choose(player, &sets),
            None => Ok(()),
        }
    }

    fn set_environment(&mut self, scene: Option<String>) {
        if self.environment.is_none() {
            self.environment = Some(scene.unwrap_or_default());
            self.mark("environment");
        }
    }

    fn environment_from_zip(&mut self, player: &Player) {
        if self.environment.is_some() {
            return;
        }
        if let Some(env) = player.environment() {
            self.set_environment(Some(env));
        }
    }

    /// `folder`: the mirror's folder URL when known (Some(None): none, the zips only).
    fn load_map(
        &mut self,
        net: &mut Net,
        hash: &str,
        folder: Option<Option<String>>,
        mode: &str,
        difficulty: &str,
    ) {
        if self.map_requested {
            return;
        }
        self.map_requested = true;
        if !mode.is_empty() {
            self.mode = mode.to_owned();
            self.difficulty = difficulty.to_owned();
        }
        let folder = if self.mirror { folder } else { Some(None) };
        // The CustomLevels folder first; the network when the map is not there.
        let id = sources::normalize_hash(hash);
        if id.len() >= 40 {
            if let Some(root) = self.custom_levels.clone() {
                self.status = "local map".into();
                self.mark("customLevelsSearch");
                self.local_find = Some((
                    crate::customlevels::spawn_find(root, id.clone(), self.hash_cache.clone()),
                    hash.to_owned(),
                    folder,
                ));
                return;
            }
        }
        self.load_map_net(net, hash, folder);
    }

    /// A 40-character hash from the map folder mirror (else /map/hash), falling back to BeatSaver's zips; other hashes
    /// from BeatLeader's song CDN.
    fn load_map_net(&mut self, net: &mut Net, hash: &str, folder: Option<Option<String>>) {
        let id = sources::normalize_hash(hash);
        if id.len() >= 40 {
            self.map_lookup = Some(hash.to_owned());
            let key = id[..40].to_owned();
            self.map_hash = Some(key.to_lowercase());
            self.cover_zips = sources::beatsaver_zips(&key).to_vec();
            match folder {
                Some(Some(f)) => self.fetch_folder(net, &f),
                Some(None) => self.zip_fallbacks(net, &key),
                None => {
                    let r = net.get(
                        &sources::map_by_hash_url(self.api, &key),
                        Cache::Mutable,
                        false,
                    );
                    self.pending.insert(r, Want::MapFolderLookup(key));
                }
            }
        } else {
            let zip = sources::songs_cdn_zip(hash);
            self.cover_zips = vec![zip.clone()];
            match folder {
                Some(Some(f)) => self.fetch_folder(net, &f),
                _ => {
                    let r = net.get(&zip, Cache::Immutable, false);
                    self.pending.insert(r, Want::Zip(Vec::new()));
                }
            }
        }
    }

    /// The map's downloads failed: the CustomLevels folder is searched once more (a map saved meanwhile is found).
    fn map_net_failed(&mut self, message: String) {
        let hash = self.map_lookup.clone().filter(|_| !self.local_retried);
        let id = hash
            .as_deref()
            .map(sources::normalize_hash)
            .unwrap_or_default();
        match (self.custom_levels.clone(), id.len() >= 40) {
            (Some(root), true) => {
                self.local_retried = true;
                self.mark("customLevelsRetry");
                self.local_retry = Some((
                    crate::customlevels::spawn_find(root, id, self.hash_cache.clone()),
                    message,
                ));
            }
            _ => self.fail(&message),
        }
    }

    fn zip_fallbacks(&mut self, net: &mut Net, key: &str) {
        let r = net.get(&sources::beatsaver_by_hash(key), Cache::Mutable, false);
        self.pending
            .insert(r, Want::BeatSaverVersions(key.to_owned()));
    }

    fn fetch_zip(&mut self, net: &mut Net, mut fallbacks: Vec<String>) {
        self.status = "map zip".into();
        if fallbacks.is_empty() {
            self.map_net_failed("Map was not found".into());
            return;
        }
        let url = fallbacks.remove(0);
        // Inflated entry by entry as it downloads, with downloadFilesFirst too (only the song waits then).
        self.zip_dl = Some(ZipDownload {
            rx: net.stream(&url),
            url,
            fallbacks,
            bytes: Vec::new(),
        });
    }

    /// Once per frame: the CustomLevels searches, the folder's song download and the zip download.
    pub fn poll_downloads(&mut self, player: &mut Player, net: &mut Net) {
        use crate::audio::SongPiece;
        // A map found in CustomLevels loads as a local map; else (or when it doesn't load) the downloads.
        let answer = self.local_find.as_ref().and_then(|f| f.0.try_recv().ok());
        if let Some(found) = answer {
            let (_, hash, folder) = self.local_find.take().unwrap();
            println!(
                "{}",
                serde_json::json!({"event": "customLevels", "hash": hash, "found": found.dir.as_ref().map(|d| d.display().to_string()), "attempted": found.attempted, "folders": found.folders, "hashed": found.hashed, "fromCache": found.from_cache, "ms": (found.ms * 10.0).round() / 10.0})
            );
            let loaded = match &found.dir {
                Some(dir) => match self.load_local(player, dir, true) {
                    Ok(()) => true,
                    Err(e) => {
                        eprintln!("Could not load the map from the CustomLevels folder: {e}");
                        player.map_reset();
                        self.environment = None;
                        self.local = None;
                        self.map_complete = false;
                        self.map_ready = false;
                        false
                    }
                },
                None => false,
            };
            if loaded {
                self.mark("customLevels");
                let id = sources::normalize_hash(&hash);
                self.map_hash = id.get(..40).map(str::to_lowercase);
            } else {
                self.load_map_net(net, &hash, folder);
            }
        }
        let retry = self.local_retry.as_ref().and_then(|f| f.0.try_recv().ok());
        if let Some(found) = retry {
            let (_, message) = self.local_retry.take().unwrap();
            let hash = self.map_lookup.clone().unwrap_or_default();
            println!(
                "{}",
                serde_json::json!({"event": "customLevels", "retry": true, "hash": hash, "found": found.dir.as_ref().map(|d| d.display().to_string()), "attempted": found.attempted, "folders": found.folders, "hashed": found.hashed, "fromCache": found.from_cache, "ms": (found.ms * 10.0).round() / 10.0})
            );
            match &found.dir {
                Some(dir) => match self.load_local(player, dir, true) {
                    Ok(()) => {
                        self.mark("customLevels");
                        let id = sources::normalize_hash(&hash);
                        self.map_hash = id.get(..40).map(str::to_lowercase);
                    }
                    Err(e) => self.fail(&format!("{message} (the CustomLevels folder's copy does not load: {e})")),
                },
                None if found.attempted => self.fail("Map was not found in saved CustomLevels folder. Drop the replay with its map zip"),
                None => self.fail(&message),
            }
        }
        if let Some(d) = &mut self.song_dl {
            let mut end = None;
            while let Ok(m) = d.rx.try_recv() {
                match m {
                    Stream::Data(b) => {
                        d.bytes += b.len();
                        if let Some(tx) = &self.song_tx {
                            let _ = tx.send(SongPiece::Data(b));
                        }
                    }
                    Stream::Done {
                        from,
                        status,
                        ms,
                        bytes,
                    } => {
                        end = Some(Ok((from, status, ms, bytes)));
                        break;
                    }
                    Stream::Failed {
                        status, message, ..
                    } => {
                        end = Some(Err((status, message)));
                        break;
                    }
                }
            }
            if let Some(e) = end {
                let url = d.url.clone();
                let piece = match e {
                    Ok((from, status, ms, bytes)) => {
                        println!(
                            "{}",
                            serde_json::json!({"event": "request", "url": url, "from": from, "status": status, "ms": (ms * 10.0).round() / 10.0, "bytes": bytes, "error": null, "streamed": true})
                        );
                        SongPiece::End
                    }
                    Err((status, message)) => {
                        println!(
                            "{}",
                            serde_json::json!({"event": "request", "url": url, "from": "net", "status": status, "ms": null, "bytes": d.bytes, "error": message, "streamed": true})
                        );
                        SongPiece::Failed(message)
                    }
                };
                if let Some(tx) = self.song_tx.take() {
                    let _ = tx.send(piece);
                }
                self.song_dl = None;
                self.mark("songDownloaded");
            }
        }
        if self.zip_dl.is_some() {
            self.poll_zip(player, net);
        }
    }

    /// One frame's zip pieces, and its end.
    fn poll_zip(&mut self, player: &mut Player, net: &mut Net) {
        let Some(mut z) = self.zip_dl.take() else {
            return;
        };
        let mut end = None;
        let mut pieces = Vec::new();
        while let Ok(m) = z.rx.try_recv() {
            match m {
                Stream::Data(b) => pieces.push(b),
                Stream::Done {
                    from,
                    status,
                    ms,
                    bytes,
                } => {
                    end = Some(Ok((from, status, ms, bytes)));
                    break;
                }
                Stream::Failed {
                    status, message, ..
                } => {
                    end = Some(Err((status, message)));
                    break;
                }
            }
        }
        for p in pieces {
            if z.bytes.is_empty() {
                self.zip_url = Some(z.url.clone());
                self.mark("zipResponse");
            }
            z.bytes.extend_from_slice(&p);
            if let Err(e) = player.map_zip_push(&p) {
                self.fail(&format!("map zip: {}", e.0));
                return;
            }
            if let Err(e) = self.choose_from_info(player) {
                self.fail(&e);
                return;
            }
            self.feed_song(player);
            self.environment_from_zip(player);
            if !self.map_ready {
                match player.map_ready() {
                    Ok(true) => {
                        self.mark("mapFiles");
                        self.map_done(player);
                    }
                    Ok(false) => {}
                    Err(e) => {
                        self.fail(&format!("This map does not play: {}", e.0));
                        return;
                    }
                }
            }
        }
        match end {
            None => self.zip_dl = Some(z),
            Some(Err((status, message))) => {
                println!(
                    "{}",
                    serde_json::json!({"event": "request", "url": z.url, "from": "net", "status": status, "ms": null, "bytes": z.bytes.len(), "error": message, "streamed": true})
                );
                if z.bytes.is_empty() {
                    if z.fallbacks.is_empty() {
                        self.map_net_failed(format!("Map was not found ({message})"));
                    } else {
                        self.fetch_zip(net, z.fallbacks);
                    }
                } else {
                    self.map_net_failed(format!("map zip: the download stopped ({message})"));
                }
            }
            Some(Ok((from, status, ms, bytes))) => {
                println!(
                    "{}",
                    serde_json::json!({"event": "request", "url": z.url, "from": from, "status": status, "ms": (ms * 10.0).round() / 10.0, "bytes": bytes, "error": null, "streamed": true})
                );
                self.mark("zip");
                if let Err(e) = player.map_zip_end() {
                    self.fail(&format!("map zip: {}", e.0));
                    return;
                }
                if let Err(e) = self.choose_from_info(player) {
                    self.fail(&e);
                    return;
                }
                if self.preview.as_ref().is_some_and(|p| !p.3) {
                    self.fail("This zip holds no map (no Info.dat).");
                    return;
                }
                self.feed_song(player);
                self.environment_from_zip(player);
                if !self.map_ready {
                    // Fails when the archive lacks the played difficulty.
                    if let Err(e) = player.map_ready() {
                        self.fail(&format!("This map does not play: {}", e.0));
                        return;
                    }
                    self.mark("mapFiles");
                    self.map_done(player);
                }
                self.zip = Some(z.bytes);
                self.map_complete = true;
                self.whole_zip_song(player);
            }
        }
    }

    /// The zip's song entry into the decode as it inflates. When the entry guessed before Info.dat was another file,
    /// a new stream starts from the right one's start.
    fn feed_song(&mut self, player: &mut Player) {
        use crate::audio::SongPiece;
        if !self.stream_songs {
            return;
        }
        if player.song_restart() && self.song_streamed {
            self.song_tx = None;
            self.new_song_stream();
            self.mark("songRestart");
        }
        if let Some(bytes) = player.song_bytes() {
            if !self.song_streamed {
                self.new_song_stream();
            }
            if let Some(tx) = &self.song_tx {
                let _ = tx.send(SongPiece::Data(bytes));
            }
        }
        if self.song_streamed && player.song_done() {
            if let Some(tx) = self.song_tx.take() {
                let _ = tx.send(SongPiece::End);
                self.mark("songInflated");
            }
        }
    }

    fn new_song_stream(&mut self) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.song_tx = Some(tx);
        self.song = Some(Song::Stream(rx));
        if !self.song_streamed {
            self.mark("songStream");
        }
        self.song_streamed = true;
    }

    /// An unstreamed zip song entry, taken whole once the session and the whole zip are both in.
    fn whole_zip_song(&mut self, player: &mut Player) {
        if self.song.is_none()
            && self.map_complete
            && self.session.is_some()
            && !self.song_streamed
            && !self.whole_song_taken
        {
            self.whole_song_taken = true;
            self.song = Some(player.take_song().map_or(Song::None, Song::Bytes));
        }
    }

    /// fetchFolder: info.dat, then the played difficulty's files at their mirrored paths, then the song.
    fn fetch_folder(&mut self, net: &mut Net, folder: &str) {
        self.status = "map folder".into();
        let folder = if folder.ends_with('/') {
            folder.to_owned()
        } else {
            format!("{folder}/")
        };
        self.folder_url = Some(folder.clone());
        let r = net.get(&format!("{folder}info.dat"), Cache::Immutable, false);
        self.pending.insert(r, Want::FolderInfo);
    }

    fn folder_failed(&mut self, player: &mut Player, net: &mut Net, why: &str) {
        eprintln!("the mirrored map did not load ({why}): the zip follows");
        player.map_reset();
        self.environment = None;
        self.folder_url = None;
        self.pending
            .retain(|_, w| !matches!(w, Want::FolderFile(_) | Want::FolderSong));
        // The zip's song replaces the folder's streamed one.
        self.song_dl = None;
        self.song_tx = None;
        self.song_renew |= std::mem::take(&mut self.song_streamed);
        let key = self
            .cover_zips
            .first()
            .and_then(|z| z.rsplit('/').next())
            .map(|f| f.trim_end_matches(".zip").to_owned())
            .unwrap_or_default();
        self.zip_fallbacks(net, &key);
    }

    /// A local map folder; `song` false: a reload in place keeps the song.
    pub fn load_local(
        &mut self,
        player: &mut Player,
        dir: &Path,
        song: bool,
    ) -> Result<(), String> {
        self.status = "local map".into();
        let info_path = find_file(dir, "Info.dat")
            .ok_or_else(|| format!("The folder {} holds no map (no Info.dat).", dir.display()))?;
        let info_bytes = std::fs::read(&info_path).map_err(|e| e.to_string())?;
        player.map_file("Info.dat", &info_bytes);
        self.choose_from_info(player)?;
        let info: Value = serde_json::from_str(&player.map_info(&info_bytes).map_err(|e| e.0)?)
            .map_err(|e| e.to_string())?;
        self.mark("mapInfo");
        self.set_environment(info["environment"].as_str().map(str::to_owned));
        let mut watched = vec![info_path];
        for f in info["files"].as_array().into_iter().flatten() {
            let name = f[0].as_str().unwrap_or("");
            if let Some(p) = find_file(dir, name) {
                if let Ok(bytes) = std::fs::read(&p) {
                    player.map_file(name, &bytes);
                }
                watched.push(p);
            }
        }
        if let Some(cover) = info["coverImageFilename"]
            .as_str()
            .filter(|c| !c.is_empty())
        {
            if let Some(Ok(bytes)) = find_file(dir, cover).map(std::fs::read) {
                player.map_file(cover, &bytes);
            }
        }
        player.map_files_done();
        self.mark("mapFiles");
        self.local = Some(LocalMap {
            dir: dir.to_owned(),
            watched,
        });
        if song {
            let bytes = info["songFilename"]
                .as_str()
                .and_then(|n| find_file(dir, n))
                .and_then(|p| std::fs::read(p).ok());
            self.song = Some(bytes.map_or(Song::None, Song::Bytes));
        }
        self.map_complete = true;
        self.map_done(player);
        Ok(())
    }

    fn map_done(&mut self, player: &mut Player) {
        self.map_ready = true;
        self.try_start(player);
    }

    /// A streamed song's map is complete once the song's URL is handed; else once the whole song is in (FolderSong).
    fn folder_files_done(&mut self, player: &mut Player) {
        if self.song_streamed {
            self.map_complete = true;
        }
        self.map_done(player);
    }

    /// Once per frame.
    pub fn poll_replay(&mut self, player: &mut Player, net: &mut Net) {
        let Some(mut s) = self.stream.take() else {
            return;
        };
        match self.stream_step(player, &mut s) {
            Ok(true) => {
                // The whole file for the disk cache.
                let whole = [
                    &s.head.1[..],
                    &s.frames.1[..],
                    s.tail.1.get(s.lead()..).unwrap_or(&[]),
                    &s.custom.1[..],
                ]
                .concat();
                net.store(&s.url, &whole);
            }
            Ok(false) => self.stream = Some(s),
            Err(e) if !s.ready => {
                self.frames_to = None;
                eprintln!("Could not stream the replay ({e}), downloading it whole");
                self.mark("replayStreamFailed");
                let r = net.get(&s.url, Cache::Immutable, false);
                self.pending.insert(r, Want::Replay);
            }
            Err(e) => {
                self.frames_to = None;
                eprintln!("Replay frames stopped loading ({e})");
                player.replay_frames_done();
            }
        }
    }

    /// Ok(true): the stream is done.
    fn stream_step(&mut self, player: &mut Player, s: &mut ReplayStream) -> Result<bool, String> {
        let head = drain(&mut s.head)?;
        let tail = drain(&mut s.tail)?;
        let frames_end = drain(&mut s.frames)?;
        let custom = drain(&mut s.custom)?;
        if s.stage == 0 {
            if !head {
                return Ok(false);
            }
            let info = player
                .replay_head(&s.head.1)
                .map_err(|e| e.0)?
                .ok_or("the replay info does not fit the head request")?;
            let info: Value = serde_json::from_str(&info).unwrap_or(Value::Null);
            if info["framesAt"].as_u64() != Some(s.layout.0)
                || info["framesEnd"].as_u64() != Some(s.layout.1)
            {
                return Err("the replay's offsets do not match the file".into());
            }
            self.mark("replayHead");
            self.replay_info = Some(info);
            // A zip that arrived before the replay now knows the played difficulty.
            if self.map_requested {
                self.environment_from_zip(player);
            }
            s.stage = 1;
        }
        if s.stage == 1 {
            if !tail {
                return Ok(false);
            }
            let lead = s.lead();
            if lead > 0 && s.tail.1.len() >= lead {
                player.replay_last_frame(&s.tail.1[..lead]);
            }
            player
                .replay_tail(s.tail.1.get(lead..).unwrap_or(&[]))
                .map_err(|e| e.0)?;
            self.mark("replayTail");
            s.stage = 2;
        }
        if s.pushed < s.frames.1.len() {
            let last = player.replay_frames(&s.frames.1[s.pushed..]);
            s.pushed = s.frames.1.len();
            self.frames_to = Some(last);
            if !s.ready && last >= self.ready_at() {
                self.stream_ready(s);
            }
        }
        if frames_end && s.stage == 2 {
            player.replay_frames_done();
            self.frames_to = None;
            self.mark("framesDone");
            s.stage = 3;
            if !s.ready {
                self.stream_ready(s);
            }
        }
        if s.ready && !self.replay_ready {
            self.replay_done(player);
        }
        // The custom data is requested once ready.
        if custom && s.ready && s.layout.2.is_some() && !s.custom_pushed {
            s.custom_pushed = true;
            if let Err(e) = player.replay_custom_data(&s.custom.1) {
                eprintln!("Could not load the replay custom data ({})", e.0);
            }
        }
        Ok(s.stage == 3 && custom && (s.custom_pushed || s.layout.2.is_none()))
    }

    fn stream_ready(&mut self, s: &mut ReplayStream) {
        s.ready = true;
        self.mark("replay");
        if let Some(cd) = s.layout.2 {
            s.custom.0 = Some(s.opener.open_range(cd, None));
        }
    }

    /// READY_AHEAD past the start time, or past the song's time for a staged switch.
    fn ready_at(&self) -> f64 {
        self.now.map_or(self.start_time, |n| n.max(self.start_time)) + READY_AHEAD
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
        let r = match (self.preview.as_ref().map(|p| p.0), self.zen_walls) {
            (Some(_), Some(walls)) => player.start_preview_zen(walls),
            (Some(pass), None) => player.start_preview(pass),
            (None, _) => player.start(),
        };
        match r {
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
                let s: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
                self.set_environment(s["environment"].as_str().map(str::to_owned));
                self.session = Some(s);
                self.whole_zip_song(player);
            }
            Ok(None) => {}
            Err(e) => self.fail(&format!("This map does not play: {}", e.0)),
        }
    }

    /// `false`: not this load's reply.
    pub fn on_reply(&mut self, player: &mut Player, net: &mut Net, reply: Reply) -> bool {
        let Some(want) = self.pending.remove(&reply.id) else {
            return false;
        };
        let reply_url = match &reply.target {
            crate::net::Target::Url(u) => Some(u.clone()),
            crate::net::Target::File(_) => None,
        };
        // Moved, not copied: a map zip is up to ~100 MB.
        let (ok, err) = match reply.result {
            Ok(b) => (Some(b), None),
            Err(e) => (None, Some(e)),
        };
        let why = || err.as_ref().map_or_else(String::new, |e| e.to_string());
        match want {
            Want::Score => {
                self.mark("score");
                let data = ok.as_deref().and_then(json);
                let Some(data) = data.filter(|d| !d["playerId"].is_null()) else {
                    self.fail(&if err.is_some() {
                        format!("score: {}", why())
                    } else {
                        "Score not found".into()
                    });
                    return true;
                };
                let mode = data["difficulty"]["modeName"]
                    .as_str()
                    .unwrap_or("Standard")
                    .to_owned();
                let difficulty = data["difficulty"]["difficultyName"]
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| {
                        sources::difficulty_from_id(
                            data["difficulty"]["value"].as_u64().unwrap_or(0) as u32,
                        )
                        .map(str::to_owned)
                    })
                    .unwrap_or_default();
                let hash = data["song"]["hash"].as_str().unwrap_or("").to_owned();
                // A map-view switch on the same map and difficulty only swaps the replay in.
                let norm = sources::normalize_hash(&hash).to_lowercase();
                let kept = self.keep.take();
                let same = kept
                    .as_ref()
                    .is_some_and(|k| k.hash.as_deref().is_some_and(|h| norm.starts_with(h)));
                let swapped = same && keep_map(self.staged, player, &mode, &difficulty);
                if kept.is_some() && !swapped {
                    self.unswapped = true;
                }
                if !swapped {
                    player.reset(&mode, &difficulty);
                }
                let folder = data["song"]
                    .get("mapFolderUrl")
                    .map(|f| f.as_str().map(str::to_owned));
                let replay = sources::replace_cdn_url(
                    data["replay"].as_str().unwrap_or(""),
                    "replayx.beatleader.com",
                );
                let o = &data["offsets"];
                let (frames, notes, custom) = (
                    o["frames"].as_f64().unwrap_or(0.0),
                    o["notes"].as_f64().unwrap_or(0.0),
                    o["customData"].as_f64().unwrap_or(0.0),
                );
                let layout = (frames > 0.0 && notes > frames).then(|| {
                    (
                        frames as u64,
                        notes as u64 - 1,
                        (custom > notes).then(|| custom as u64 - 1),
                    )
                });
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
                        // The offsets are known: head, tail and frames at once.
                        let op = net.opener(&replay);
                        let (fa, fe, cd) = layout;
                        let tail_from = if fe >= fa + 4 + FRAME_SIZE {
                            fe - FRAME_SIZE
                        } else {
                            fe
                        };
                        self.stream = Some(ReplayStream {
                            url: replay.clone(),
                            head: (Some(op.open_range(0, Some(fa + 4))), Vec::new(), false),
                            tail: (Some(op.open_range(tail_from, cd)), Vec::new(), false),
                            frames: (Some(op.open_range(fa + 4, Some(fe))), Vec::new(), false),
                            custom: (None, Vec::new(), cd.is_none()),
                            opener: op,
                            layout,
                            stage: 0,
                            pushed: 0,
                            ready: false,
                            custom_pushed: false,
                        });
                        self.mark("replayStream");
                    }
                    None => {
                        let r = net.get(&replay, Cache::Immutable, false);
                        self.pending.insert(r, Want::Replay);
                    }
                }
            }
            Want::PlayerScore => {
                let id = ok.as_deref().and_then(json).and_then(|d| {
                    d["id"]
                        .as_u64()
                        .map(|i| i.to_string())
                        .or_else(|| d["id"].as_str().map(str::to_owned))
                });
                match id {
                    Some(id) => {
                        let r = net.get(&sources::score_url(self.api, &id), Cache::Mutable, false);
                        self.pending.insert(r, Want::Score);
                    }
                    None => self.fail("No score of this player on this map."),
                }
            }
            Want::BeatSaverKey => {
                let d = ok.as_deref().and_then(json);
                let v = d.as_ref().and_then(|d| d["versions"].get(0).cloned());
                let Some(v) = v else {
                    self.fail("No BeatSaver map with this key.");
                    return true;
                };
                let hash = v["hash"].as_str().unwrap_or("").to_lowercase();
                if let Source::PlayerScore {
                    player_id,
                    difficulty,
                    mode,
                    context,
                    ..
                } = &self.source
                {
                    let r = net.get(
                        &sources::player_score_url(
                            self.api, context, player_id, &hash, difficulty, mode,
                        ),
                        Cache::Mutable,
                        false,
                    );
                    self.pending.insert(r, Want::PlayerScore);
                    return true;
                }
                if let Err(e) = self.choose(player, &sets_from_beatsaver_version(&v)) {
                    self.fail(&e);
                    return true;
                }
                let (m, d) = (self.mode.clone(), self.difficulty.clone());
                self.load_map(net, &hash, None, &m, &d);
            }
            Want::BeatSaverHash => {
                let hash = self
                    .score
                    .as_ref()
                    .and_then(|s| s["hash"].as_str())
                    .unwrap_or("")
                    .to_owned();
                let d = ok.as_deref().and_then(json);
                let v = d.as_ref().and_then(|d| {
                    d["versions"].as_array().and_then(|vs| {
                        vs.iter()
                            .find(|x| {
                                x["hash"]
                                    .as_str()
                                    .is_some_and(|h| h.eq_ignore_ascii_case(&hash))
                            })
                            .cloned()
                    })
                });
                if let Some(v) = v {
                    if let Err(e) = self.choose(player, &sets_from_beatsaver_version(&v)) {
                        self.fail(&e);
                        return true;
                    }
                }
                let (m, d) = (self.mode.clone(), self.difficulty.clone());
                self.load_map(net, &hash, None, &m, &d);
            }
            Want::Leaderboard => {
                let lb = ok.as_deref().and_then(json);
                let Some(lb) = lb.filter(|l| !l["song"].is_null()) else {
                    self.fail("No BeatLeader leaderboard with this id.");
                    return true;
                };
                if let Some(p) = &mut self.preview {
                    if p.2.is_none() {
                        p.2 = lb["difficulty"]["difficultyName"]
                            .as_str()
                            .map(str::to_owned);
                        p.1 = lb["difficulty"]["modeName"].as_str().map(str::to_owned);
                    }
                }
                let diffs: Vec<(String, String, Option<String>)> = lb["song"]["difficulties"]
                    .as_array()
                    .map_or_else(Vec::new, |d| {
                        d.iter()
                            .map(|d| {
                                (
                                    d["modeName"].as_str().unwrap_or("").to_owned(),
                                    d["difficultyName"].as_str().unwrap_or("").to_owned(),
                                    None,
                                )
                            })
                            .collect()
                    });
                if !diffs.is_empty() {
                    if let Err(e) = self.choose(player, &query::sets_from_beatsaver(&diffs)) {
                        self.fail(&e);
                        return true;
                    }
                }
                let hash = lb["song"]["hash"].as_str().unwrap_or("").to_owned();
                let folder = lb["song"]["mapFolderUrl"].as_str().map(str::to_owned);
                let (m, d) = (self.mode.clone(), self.difficulty.clone());
                self.load_map(net, &hash, Some(folder), &m, &d);
            }
            Want::MapFolderLookup(key) => {
                let folder = ok
                    .as_deref()
                    .and_then(json)
                    .and_then(|d| d["mapFolderUrl"].as_str().map(str::to_owned));
                match folder {
                    Some(f) => self.fetch_folder(net, &f),
                    None => self.zip_fallbacks(net, &key),
                }
            }
            Want::BeatSaverVersions(key) => {
                // The current version's download URL: first when it is this hash, else last.
                let current = ok.as_deref().and_then(json).and_then(|d| {
                    d["versions"].get(0).map(|v| {
                        (
                            v["hash"].as_str().unwrap_or("").to_owned(),
                            v["downloadURL"].as_str().unwrap_or("").to_owned(),
                        )
                    })
                });
                let list = sources::zip_fallbacks(
                    &key,
                    current
                        .as_ref()
                        .filter(|(_, u)| !u.is_empty())
                        .map(|(h, u)| (h.as_str(), u.as_str())),
                );
                self.fetch_zip(net, list);
            }
            Want::Replay => match ok {
                Some(bytes) => {
                    self.mark("replay");
                    match player.replay_whole(&bytes) {
                        Ok(info) => {
                            let info: Value = serde_json::from_str(&info).unwrap_or(Value::Null);
                            let (hash, mode, difficulty) = (
                                info["hash"].as_str().unwrap_or("").to_owned(),
                                info["mode"].as_str().unwrap_or("").to_owned(),
                                info["difficulty"].as_str().unwrap_or("").to_owned(),
                            );
                            self.replay_info = Some(info);
                            self.replay_done(player);
                            // A replay alone: the map by its hash.
                            if !self.map_requested {
                                self.load_map(net, &hash, None, &mode, &difficulty);
                            } else {
                                self.environment_from_zip(player);
                            }
                        }
                        Err(e) => self.fail(&format!("replay: {}", e.0)),
                    }
                }
                None => self.fail(&format!("replay: {}", why())),
            },
            Want::FolderInfo => match ok {
                Some(bytes) => {
                    if self.preview.as_ref().is_some_and(|p| !p.3) {
                        player.map_file("Info.dat", &bytes);
                        if let Err(e) = self.choose_from_info(player) {
                            self.fail(&e);
                            return true;
                        }
                    }
                    match player
                        .map_info(&bytes)
                        .ok()
                        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                    {
                        Some(info) => {
                            self.mark("mapInfo");
                            self.set_environment(info["environment"].as_str().map(str::to_owned));
                            let folder = self.folder_url.clone().unwrap();
                            let files = info["files"].as_array().cloned().unwrap_or_default();
                            self.folder_files = files.len();
                            for f in files {
                                let (name, path) = (
                                    f[0].as_str().unwrap_or("").to_owned(),
                                    f[1].as_str().unwrap_or("").to_owned(),
                                );
                                let r =
                                    net.get(&format!("{folder}{path}"), Cache::Immutable, false);
                                self.pending.insert(r, Want::FolderFile(name));
                            }
                            let song_url = format!("{folder}{}", sources::MIRROR_SONG);
                            if self.stream_songs {
                                self.song_dl = Some(SongDownload {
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
                        None => self.folder_failed(player, net, "info.dat"),
                    }
                }
                None => self.folder_failed(player, net, &why()),
            },
            Want::FolderFile(name) => match ok {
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
                self.song = Some(ok.map_or(Song::None, Song::Bytes));
                self.map_complete = true;
            }
            Want::Zip(fallbacks) => match ok {
                Some(bytes) => {
                    self.mark("zip");
                    self.zip_url = reply_url;
                    let r = player
                        .map_zip_push(&bytes)
                        .and_then(|_| player.map_zip_end());
                    if let Err(e) = r {
                        self.fail(&format!("map zip: {}", e.0));
                        return true;
                    }
                    if let Err(e) = self.choose_from_info(player) {
                        self.fail(&e);
                        return true;
                    }
                    if self.preview.as_ref().is_some_and(|p| !p.3) {
                        self.fail("This zip holds no map (no Info.dat).");
                        return true;
                    }
                    self.environment_from_zip(player);
                    if let Err(e) = player.map_ready() {
                        self.fail(&format!("This map does not play: {}", e.0));
                        return true;
                    }
                    self.zip = Some(bytes);
                    self.map_complete = true;
                    self.mark("mapFiles");
                    self.map_done(player);
                }
                None if !fallbacks.is_empty() => self.fetch_zip(net, fallbacks),
                None => self.map_net_failed(format!("Map was not found ({})", why())),
            },
        }
        true
    }
}

/// A command-line argument or the open box's text: a local path, a page query, else the replay forms then the map
/// forms (`tab`: the open box's tab picks one set). The page parameters it carries go to `params`.
pub fn source_of_text(
    text: &str,
    tab: Option<bool>,
    params: &mut query::Params,
) -> Result<Option<Source>, String> {
    use bsr_shell::query::{MapQuery, Params, ReplayQuery};
    if let Some(s) = local_source(text) {
        return Ok(Some(s));
    }
    if tab.is_none() && (text.starts_with('?') || (text.contains('=') && !text.contains("://"))) {
        *params = Params::parse(text);
        return Ok(query::load_of(params).and_then(Source::from_query));
    }
    if tab != Some(true) {
        match query::parse_replay_query(text) {
            Ok(ReplayQuery::Score { score_id }) => return Ok(Some(Source::Score(score_id))),
            Ok(ReplayQuery::Link { link }) => return Ok(Some(Source::Link(link))),
            Ok(ReplayQuery::Page { query, load }) => {
                *params = Params::parse(&query);
                return Ok(Source::from_query(load));
            }
            Ok(ReplayQuery::Playlist { id }) => return Ok(Some(Source::Playlist(id))),
            Err(e) if tab == Some(false) => return Err(format!("{text}: {e}")),
            Err(_) => {}
        }
    }
    let preview = |map| Some(Source::preview(map));
    match query::parse_map_query(text) {
        Ok(MapQuery::Key { key }) => Ok(preview(PreviewMap::Key(key))),
        Ok(MapQuery::Hash { hash }) => Ok(preview(PreviewMap::Hash(hash))),
        Ok(MapQuery::Zip { url }) => Ok(preview(PreviewMap::Zip(url))),
        Ok(MapQuery::Leaderboard { id }) => Ok(preview(PreviewMap::Leaderboard(id))),
        Ok(MapQuery::Page { query, load }) => {
            *params = Params::parse(&query);
            Ok(Source::from_query(load))
        }
        Err(e) => Err(format!("{text}: {e}")),
    }
}

/// A .bsor, a .zip or a map folder on disk.
pub fn local_source(arg: &str) -> Option<Source> {
    let p = Path::new(arg);
    if is_url(arg) || !p.exists() {
        return None;
    }
    if p.is_dir() {
        return Some(Source::preview(PreviewMap::Folder(p.to_owned())));
    }
    match p
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .as_deref()
    {
        Some("zip") => Some(Source::preview(PreviewMap::Zip(arg.to_owned()))),
        Some("bsor") => Some(Source::Link(arg.to_owned())),
        _ => None,
    }
}
