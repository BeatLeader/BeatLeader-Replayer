//! A map's files and the difficulty a replay plays.
//!
//! Entries may arrive one by one: [`MapFiles::load`] answers `Ok(None)` until every file the played difficulty needs
//! is in, so playback can start before the song arrives. Names match ignoring case, relative to the info's folder.

use crate::beatmap::{Beatmap, MapError, MapVersion};
use crate::info::{DifficultyInfo, Info, InfoFormat};
use crate::zip::ZipEntry;

#[derive(Default)]
pub struct MapFiles {
    entries: Vec<ZipEntry>,
    /// Read to the end: a missing file is missing, not late.
    complete: bool,
}

#[derive(Debug)]
pub enum LoadError {
    NoInfo,
    Info(MapError),
    NoDifficulty { characteristic: String, difficulty: String },
    MissingFile(String),
    Beatmap(String, MapError),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::NoInfo => write!(f, "no Info.dat in the map"),
            LoadError::Info(e) => write!(f, "Info.dat: {e}"),
            LoadError::NoDifficulty { characteristic, difficulty } => write!(f, "the map has no {characteristic} {difficulty}"),
            LoadError::MissingFile(name) => write!(f, "{name} is not in the map"),
            LoadError::Beatmap(name, e) => write!(f, "{name}: {e}"),
        }
    }
}

impl std::error::Error for LoadError {}

#[derive(Clone, Debug)]
pub struct LoadedMap {
    pub info: Info,
    /// The set the difficulty came from (chirality modes play the Standard set).
    pub characteristic: String,
    pub difficulty: DifficultyInfo,
    pub beatmap: Beatmap,
}

/// The files [`MapFiles::load`] reads besides the info, named as the info writes them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NeededFiles {
    pub characteristic: String,
    pub difficulty: String,
    pub beatmap: String,
    pub lightshow: Option<String>,
    pub audio_data: Option<String>,
}

impl MapFiles {
    pub fn new() -> MapFiles {
        MapFiles::default()
    }

    /// A whole archive.
    pub fn from_entries(entries: Vec<ZipEntry>) -> MapFiles {
        MapFiles { entries, complete: true }
    }

    pub fn insert(&mut self, entry: ZipEntry) {
        self.entries.push(entry);
    }

    pub fn set_complete(&mut self) {
        self.complete = true;
    }

    pub fn entries(&self) -> &[ZipEntry] {
        &self.entries
    }

    /// Ignores case; '\' and '/' alike.
    pub fn get(&self, path: &str) -> Option<&ZipEntry> {
        let want = normalize(path);
        self.entries.iter().find(|e| normalize(&e.name) == want)
    }

    /// The shallowest `info.dat`, ignoring case.
    pub fn info_entry(&self) -> Option<&ZipEntry> {
        self.entries
            .iter()
            .filter(|e| file_name(&e.name).eq_ignore_ascii_case("info.dat"))
            .min_by_key(|e| e.name.matches('/').count())
    }

    /// A file named by the info: next to the info first, then anywhere by that relative path.
    pub fn resolve(&self, name: &str) -> Option<&ZipEntry> {
        let dir = self.info_entry().map(|e| dir_of(&e.name)).unwrap_or_default();
        if !dir.is_empty() {
            if let Some(e) = self.get(&format!("{dir}/{name}")) {
                return Some(e);
            }
        }
        self.get(name)
    }

    /// The info's song file, else the first audio-looking entry.
    pub fn song_entry(&self, info: &Info) -> Option<&ZipEntry> {
        if !info.song_filename.is_empty() {
            if let Some(e) = self.resolve(&info.song_filename) {
                return Some(e);
            }
        }
        self.entries.iter().find(|e| {
            let n = e.name.to_ascii_lowercase();
            ["egg", "ogg", "wav", "mp3"].iter().any(|ext| n.ends_with(ext))
        })
    }

    /// The info's cover file, else the first jpg/png.
    pub fn cover_entry(&self, info: &Info) -> Option<&ZipEntry> {
        if !info.cover_image_filename.is_empty() {
            if let Some(e) = self.resolve(&info.cover_image_filename) {
                return Some(e);
            }
        }
        self.entries.iter().find(|e| {
            let n = e.name.to_ascii_lowercase();
            n.ends_with("jpg") || n.ends_with("jpeg") || n.ends_with("png")
        })
    }

    pub fn info(&self) -> Option<Result<Info, LoadError>> {
        let entry = self.info_entry()?;
        Some(Info::parse(&entry.data).map_err(LoadError::Info))
    }

    /// The files [`MapFiles::load`] will look for, once the info is in (to fetch a map folder file by file).
    pub fn needed_files(&self, characteristic: &str, difficulty: &str) -> Option<Result<NeededFiles, LoadError>> {
        let info = match self.info()? {
            Ok(info) => info,
            Err(e) => return Some(Err(e)),
        };
        let Some((set, diff)) = info.find_difficulty(characteristic, difficulty) else {
            return Some(Err(LoadError::NoDifficulty { characteristic: characteristic.to_owned(), difficulty: difficulty.to_owned() }));
        };
        Some(Ok(NeededFiles {
            characteristic: set.characteristic.clone(),
            difficulty: diff.difficulty.clone(),
            beatmap: diff.beatmap_filename.clone(),
            lightshow: v4_extra(&info, diff.lightshow_filename.as_deref()).map(str::to_owned),
            audio_data: v4_extra(&info, info.audio_data_filename.as_deref()).map(str::to_owned),
        }))
    }

    /// `Ok(None)` while a needed file has not arrived yet.
    pub fn load(&self, characteristic: &str, difficulty: &str) -> Result<Option<LoadedMap>, LoadError> {
        let Some(Inputs { info, characteristic, difficulty: diff, beatmap, lightshow, audio }) = self.inputs(characteristic, difficulty)? else { return Ok(None) };
        let beatmap = Beatmap::parse(beatmap, lightshow, audio).map_err(|e| LoadError::Beatmap(diff.beatmap_filename.clone(), e))?;
        debug_assert!(beatmap.version == MapVersion::V4 || beatmap.audio_data.is_none());
        Ok(Some(LoadedMap { characteristic, difficulty: diff, beatmap, info }))
    }

    /// Whether [`MapFiles::load`] has every file, without parsing the difficulty; the errors `load` gives before its
    /// parse.
    pub fn ready(&self, characteristic: &str, difficulty: &str) -> Result<bool, LoadError> {
        Ok(self.inputs(characteristic, difficulty)?.is_some())
    }

    fn inputs(&self, characteristic: &str, difficulty: &str) -> Result<Option<Inputs<'_>>, LoadError> {
        let info = match self.info() {
            Some(info) => info?,
            None if self.complete => return Err(LoadError::NoInfo),
            None => return Ok(None),
        };
        let Some((set, diff)) = info.find_difficulty(characteristic, difficulty) else {
            return Err(LoadError::NoDifficulty { characteristic: characteristic.to_owned(), difficulty: difficulty.to_owned() });
        };
        let Some(beatmap) = self.needed(&diff.beatmap_filename)? else { return Ok(None) };
        // Ok(Some(None)): not needed
        let extra = |name: Option<&str>| match v4_extra(&info, name) {
            Some(name) => self.needed(name).map(|bytes| bytes.map(Some)),
            None => Ok(Some(None)),
        };
        let Some(lightshow) = extra(diff.lightshow_filename.as_deref())? else { return Ok(None) };
        let Some(audio) = extra(info.audio_data_filename.as_deref())? else { return Ok(None) };
        let (characteristic, difficulty) = (set.characteristic.clone(), diff.clone());
        Ok(Some(Inputs { info, characteristic, difficulty, beatmap, lightshow, audio }))
    }

    fn needed(&self, name: &str) -> Result<Option<&[u8]>, LoadError> {
        match self.resolve(name) {
            Some(e) => Ok(Some(&e.data)),
            None if self.complete => Err(LoadError::MissingFile(name.to_owned())),
            None => Ok(None),
        }
    }
}

/// The v4 lightshow / audio data file, fetched for any v4 info (the beatmap's version is only known after its parse;
/// the game's v2/v3 loaders read neither).
fn v4_extra<'a>(info: &Info, name: Option<&'a str>) -> Option<&'a str> {
    name.filter(|n| info.format == InfoFormat::V4 && !n.is_empty())
}

struct Inputs<'a> {
    info: Info,
    characteristic: String,
    difficulty: DifficultyInfo,
    beatmap: &'a [u8],
    lightshow: Option<&'a [u8]>,
    audio: Option<&'a [u8]>,
}

fn normalize(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches('/').to_ascii_lowercase()
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn dir_of(path: &str) -> String {
    match path.rfind(['/', '\\']) {
        Some(i) => path[..i].to_owned(),
        None => String::new(),
    }
}
