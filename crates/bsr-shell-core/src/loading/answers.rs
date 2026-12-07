use crate::json::Json;
use crate::query::{sets_from_beatsaver, DifficultySet};
use crate::sources::{self, ReplayLayout};

use super::{LoadFailure, ScoreFailure};

static NULL: Json = Json::Null;

/// `value[key]`, Null when absent (JavaScript's undefined reads the same here).
fn field<'a>(value: &'a Json, key: &str) -> &'a Json {
    value.get(key).unwrap_or(&NULL)
}

fn text(value: &Json, key: &str) -> Option<String> {
    field(value, key).as_str().map(str::to_owned)
}

/// The map's folder on BeatLeader's mirror as an answer names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapFolder {
    /// No field: looked up by the map's hash.
    Unknown,
    /// null or empty: the zips only.
    None,
    Url(String),
}

impl MapFolder {
    fn of(field: Option<&Json>) -> MapFolder {
        match field {
            None => MapFolder::Unknown,
            Some(Json::Str(url)) if !url.is_empty() => MapFolder::Url(url.clone()),
            Some(_) => MapFolder::None,
        }
    }

    pub fn url(&self) -> Option<&str> {
        match self {
            MapFolder::Url(url) => Some(url),
            _ => None,
        }
    }
}

/// BeatLeader's /score answer as a load reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    /// As JavaScript's String(id) writes it.
    pub id: Option<String>,
    pub mode: String,
    pub difficulty: String,
    /// As the answer writes it.
    pub hash: String,
    pub map_folder: MapFolder,
    /// On the site's CDN host.
    pub replay: String,
    pub layout: Option<ReplayLayout>,
    /// The difficulty's length in seconds; 0 when unknown.
    pub duration: f64,
}

impl Score {
    /// `answer`: Null unless BeatLeader answered 200. `site_host`: the replay's CDN link goes to its domain.
    pub fn read(answer: &Json, site_host: &str) -> Result<Score, ScoreFailure> {
        if *answer == Json::Null {
            return Err(ScoreFailure::Improved);
        }
        if !field(answer, "playerId").truthy() {
            let message = field(answer, "errorMessage");
            return Err(if message.truthy() {
                ScoreFailure::Answer(message.to_js_string())
            } else {
                ScoreFailure::NotFound
            });
        }
        let difficulty = field(answer, "difficulty");
        let song = field(answer, "song");
        let name = field(difficulty, "difficultyName");
        let by_value = || {
            field(difficulty, "value")
                .as_f64()
                .filter(|v| v.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(v))
                .and_then(|v| sources::difficulty_from_id(v as u32))
                .unwrap_or("")
                .to_owned()
        };
        let duration = field(difficulty, "duration");
        Ok(Score {
            id: answer
                .get("id")
                .filter(|id| **id != Json::Null)
                .map(Json::to_js_string),
            mode: text(difficulty, "modeName").unwrap_or_else(|| "Standard".to_owned()),
            difficulty: if name.truthy() {
                name.to_js_string()
            } else {
                by_value()
            },
            hash: text(song, "hash").unwrap_or_default(),
            map_folder: MapFolder::of(song.get("mapFolderUrl")),
            replay: sources::replace_cdn_url(
                &text(answer, "replay").unwrap_or_default(),
                site_host,
            ),
            layout: ReplayLayout::from_offsets(field(answer, "offsets")),
            duration: if duration.truthy() {
                duration.as_f64().unwrap_or(0.0)
            } else {
                0.0
            },
        })
    }

    /// The hash the player's kept map is compared by.
    pub fn map_hash(&self) -> String {
        sources::normalize_hash(&self.hash)
    }
}

/// A leaderboard's difficulty: a preview without a requested one plays it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaderboardDifficulty {
    pub difficulty: Option<String>,
    pub mode: Option<String>,
}

/// BeatLeader's /leaderboard/<id> answer as a map preview reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Leaderboard {
    pub hash: String,
    pub map_folder: MapFolder,
    pub song: Option<String>,
    pub mapper: Option<String>,
    pub difficulty: Option<LeaderboardDifficulty>,
    /// The map's difficulties, for the picker before the files arrive.
    pub sets: Option<Vec<DifficultySet>>,
}

impl Leaderboard {
    /// `answer`: Null unless the answer was ok and JSON.
    pub fn read(id: &str, status: u16, answer: &Json) -> Result<Leaderboard, LoadFailure> {
        let song = field(answer, "song");
        if !answer.truthy() || !song.truthy() {
            return Err(if status == 404 || !answer.truthy() {
                LoadFailure::NoLeaderboard(id.to_owned())
            } else {
                LoadFailure::LeaderboardFailed
            });
        }
        let difficulty = field(answer, "difficulty");
        let sets = field(song, "difficulties").truthy().then(|| {
            let diffs: Vec<(String, String, Option<String>)> = field(song, "difficulties")
                .as_array()
                .unwrap_or(&[])
                .iter()
                .map(|d| {
                    let name = |key| text(d, key).unwrap_or_default();
                    (name("modeName"), name("difficultyName"), None)
                })
                .collect();
            sets_from_beatsaver(&diffs)
        });
        Ok(Leaderboard {
            hash: text(song, "hash").unwrap_or_default(),
            map_folder: MapFolder::of(song.get("mapFolderUrl")),
            song: text(song, "name"),
            mapper: text(song, "mapper"),
            difficulty: difficulty.truthy().then(|| LeaderboardDifficulty {
                difficulty: text(difficulty, "difficultyName"),
                mode: text(difficulty, "modeName"),
            }),
            sets,
        })
    }
}

/// A BeatSaver map version as a map preview reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct BeatSaverMap {
    pub hash: String,
    pub sets: Vec<DifficultySet>,
    pub song: Option<String>,
    pub mapper: Option<String>,
}

impl BeatSaverMap {
    fn of(answer: &Json, version: &Json) -> BeatSaverMap {
        let metadata = field(answer, "metadata");
        BeatSaverMap {
            hash: text(version, "hash").unwrap_or_default(),
            sets: beatsaver_sets(field(version, "diffs")),
            song: text(metadata, "songName"),
            mapper: text(metadata, "levelAuthorName"),
        }
    }

    /// /maps/id/<key>: its newest version. `answer`: Null unless ok and JSON.
    pub fn read_key(key: &str, status: u16, answer: &Json) -> Result<BeatSaverMap, LoadFailure> {
        let version = newest_version(answer);
        if !version.truthy() {
            return Err(if status == 404 {
                LoadFailure::NoBeatSaverKey(key.to_owned())
            } else {
                LoadFailure::BeatSaverStatus {
                    key: key.to_owned(),
                    status,
                }
            });
        }
        Ok(BeatSaverMap::of(answer, version))
    }

    /// /maps/hash/<hash>: the version with that hash (an older hash's answer is the map's newest version).
    pub fn read_hash(hash: &str, answer: &Json) -> Option<BeatSaverMap> {
        let wanted = hash.to_lowercase();
        let version = field(answer, "versions")
            .as_array()
            .unwrap_or(&[])
            .iter()
            .find(|v| text(v, "hash").is_some_and(|h| h.to_lowercase() == wanted))?;
        Some(BeatSaverMap::of(answer, version))
    }
}

fn newest_version(answer: &Json) -> &Json {
    field(answer, "versions")
        .as_array()
        .and_then(|versions| versions.first())
        .unwrap_or(&NULL)
}

/// BeatSaver's version diffs ([{characteristic, difficulty, label}]) as the picker's sets.
fn beatsaver_sets(diffs: &Json) -> Vec<DifficultySet> {
    let diffs: Vec<(String, String, Option<String>)> = diffs
        .as_array()
        .unwrap_or(&[])
        .iter()
        .map(|d| {
            let label = text(d, "label").filter(|label| !label.is_empty());
            (
                text(d, "characteristic").unwrap_or_default(),
                text(d, "difficulty").unwrap_or_default(),
                label,
            )
        })
        .collect();
    sets_from_beatsaver(&diffs)
}

/// /maps/id/<key>'s newest version's hash (a player's score by the map's key).
pub fn beatsaver_newest_hash(answer: &Json) -> Option<String> {
    text(newest_version(answer), "hash").filter(|hash| !hash.is_empty())
}

/// /score/<context>/<player>/<hash>/<difficulty>/<mode>: the score's id. `answer`: Null unless ok and JSON.
pub fn player_score_id(answer: &Json) -> Option<String> {
    let id = field(answer, "id");
    id.truthy().then(|| id.to_js_string())
}

/// /map/hash/<hash>: the map's folder on the mirror. `answer`: Null unless ok and JSON.
pub fn lookup_folder(answer: &Json) -> Option<String> {
    text(answer, "mapFolderUrl").filter(|url| !url.is_empty())
}
