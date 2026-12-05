use bsr_shell_core::json::{self, Json};
use bsr_shell_core::number::{is_js_whitespace, js_trim};

use crate::js::{is_truthy, text_or_empty, truthy_text};

const DEFAULT_CHARACTERISTIC: &str = "Standard";
const DIFFICULTY_ORDER: [&str; 5] = ["Easy", "Normal", "Hard", "Expert", "ExpertPlus"];
const MINUTE: f64 = 60.0;
const HOUR: f64 = 3600.0;
const DAY: f64 = 86400.0;
const MS_PER_DAY: f64 = 86_400_000.0;
const AGO_DAYS: f64 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderKind {
    Map,
    Game,
    Data,
    Wip,
    Levels,
}

impl FolderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FolderKind::Map => "map",
            FolderKind::Game => "game",
            FolderKind::Data => "data",
            FolderKind::Wip => "wip",
            FolderKind::Levels => "levels",
        }
    }
}

pub fn classify_folder(name: &str, children: &[&str]) -> FolderKind {
    let has = |entry: &str| children.iter().any(|child| child.to_lowercase() == entry);
    if has("info.dat") {
        FolderKind::Map
    } else if has("beat saber_data") {
        FolderKind::Game
    } else if has("customlevels") || has("customwiplevels") {
        FolderKind::Data
    } else if name.to_lowercase() == "customwiplevels" {
        FolderKind::Wip
    } else {
        FolderKind::Levels
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct InfoDifficulty {
    pub difficulty: Option<String>,
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InfoSet {
    pub characteristic: String,
    pub difficulties: Vec<InfoDifficulty>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapInfo {
    pub song: String,
    pub sub: String,
    pub artist: String,
    pub mapper: String,
    pub bpm: f64,
    pub cover: String,
    pub song_file: String,
    pub environment: String,
    pub sets: Vec<InfoSet>,
}

fn parse_lenient(text: &str) -> Option<Json> {
    let cleaned: String = js_trim(text).chars().filter(|&c| c != '\0').collect();
    let start = if cleaned.starts_with('{') {
        0
    } else {
        cleaned.find('{')?
    };
    json::parse(&cleaned[start..]).ok()
}

/// JS `value || 0` on a number.
fn number_or_zero(value: Option<&Json>) -> f64 {
    if is_truthy(value) {
        value.and_then(Json::as_f64).unwrap_or(0.0)
    } else {
        0.0
    }
}

fn characteristic_or_standard(value: Option<&Json>) -> String {
    truthy_text(value).unwrap_or_else(|| DEFAULT_CHARACTERISTIC.to_owned())
}

fn difficulty_label(custom_data: Option<&Json>, key: &str) -> Option<String> {
    truthy_text(
        custom_data
            .filter(|data| data.truthy())
            .and_then(|data| data.get(key)),
    )
}

fn parse_info_v4(info: &Json, beatmaps: &[Json]) -> MapInfo {
    let song = info.get("song");
    let song_field = |key: &str| text_or_empty(song.and_then(|song| song.get(key)));
    let mut sets: Vec<InfoSet> = Vec::new();
    let mut mappers: Vec<String> = Vec::new();
    for beatmap in beatmaps {
        let characteristic = characteristic_or_standard(beatmap.get("characteristic"));
        let difficulty = InfoDifficulty {
            difficulty: beatmap.get("difficulty").map(Json::to_js_string),
            label: difficulty_label(beatmap.get("customData"), "difficultyLabel"),
        };
        match sets
            .iter_mut()
            .find(|set| set.characteristic == characteristic)
        {
            Some(set) => set.difficulties.push(difficulty),
            None => sets.push(InfoSet {
                characteristic,
                difficulties: vec![difficulty],
            }),
        }
        let beatmap_mappers = beatmap
            .get("beatmapAuthors")
            .and_then(|authors| authors.get("mappers"))
            .and_then(Json::as_array)
            .unwrap_or(&[]);
        for mapper in beatmap_mappers.iter().map(Json::to_js_string) {
            if !mappers.contains(&mapper) {
                mappers.push(mapper);
            }
        }
    }
    let audio = info.get("audio");
    MapInfo {
        song: song_field("title"),
        sub: song_field("subTitle"),
        artist: song_field("author"),
        mapper: mappers.join(", "),
        bpm: number_or_zero(audio.and_then(|audio| audio.get("bpm"))),
        cover: text_or_empty(info.get("coverImageFilename")),
        song_file: text_or_empty(audio.and_then(|audio| audio.get("songFilename"))),
        environment: text_or_empty(
            info.get("environmentNames")
                .and_then(Json::as_array)
                .and_then(|names| names.first()),
        ),
        sets,
    }
}

fn parse_info_v2(info: &Json, beatmap_sets: &[Json]) -> MapInfo {
    let sets = beatmap_sets
        .iter()
        .map(|set| InfoSet {
            characteristic: characteristic_or_standard(set.get("_beatmapCharacteristicName")),
            difficulties: set
                .get("_difficultyBeatmaps")
                .and_then(Json::as_array)
                .unwrap_or(&[])
                .iter()
                .map(|beatmap| InfoDifficulty {
                    difficulty: beatmap.get("_difficulty").map(Json::to_js_string),
                    label: difficulty_label(beatmap.get("_customData"), "_difficultyLabel"),
                })
                .collect(),
        })
        .collect();
    MapInfo {
        song: text_or_empty(info.get("_songName")),
        sub: text_or_empty(info.get("_songSubName")),
        artist: text_or_empty(info.get("_songAuthorName")),
        mapper: text_or_empty(info.get("_levelAuthorName")),
        bpm: number_or_zero(info.get("_beatsPerMinute")),
        cover: text_or_empty(info.get("_coverImageFilename")),
        song_file: text_or_empty(info.get("_songFilename")),
        environment: text_or_empty(info.get("_environmentName")),
        sets,
    }
}

pub fn parse_info(text: &str) -> Option<MapInfo> {
    let info = parse_lenient(text)?;
    if !matches!(info, Json::Obj(_) | Json::Arr(_)) {
        return None;
    }
    if let Some(beatmaps) = info.get("difficultyBeatmaps").and_then(Json::as_array) {
        return Some(parse_info_v4(&info, beatmaps));
    }
    let beatmap_sets = info
        .get("_difficultyBeatmapSets")
        .and_then(Json::as_array)?;
    Some(parse_info_v2(&info, beatmap_sets))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Badges {
    pub characteristic: String,
    pub list: Vec<String>,
    pub others: usize,
}

pub fn badges(info: &MapInfo) -> Badges {
    let set = info
        .sets
        .iter()
        .find(|set| set.characteristic == DEFAULT_CHARACTERISTIC)
        .or(info.sets.first());
    let mut list: Vec<String> = set
        .map(|set| {
            set.difficulties
                .iter()
                .filter_map(|difficulty| difficulty.difficulty.clone())
                .collect()
        })
        .unwrap_or_default();
    // Stable; an unknown name first, as indexOf's -1.
    list.sort_by_key(|name| {
        DIFFICULTY_ORDER
            .iter()
            .position(|ordered| ordered == name)
            .map_or(-1, |position| position as i64)
    });
    Badges {
        characteristic: set
            .map(|set| set.characteristic.clone())
            .unwrap_or_default(),
        list,
        others: info.sets.len().saturating_sub(1),
    }
}

pub fn matches_filter(folder: &str, info: Option<&MapInfo>, query: &str) -> bool {
    let query = query.to_lowercase();
    let words: Vec<&str> = query
        .split(is_js_whitespace)
        .filter(|word| !word.is_empty())
        .collect();
    if words.is_empty() {
        return true;
    }
    let haystack = match info {
        Some(info) => [folder, &info.song, &info.sub, &info.artist, &info.mapper].join(" "),
        None => [folder, "", "", "", ""].join(" "),
    }
    .to_lowercase();
    words.iter().all(|word| haystack.contains(word))
}

pub fn ago(ms: f64, now: f64) -> String {
    let seconds = ((now - ms) / 1000.0).max(0.0);
    if seconds < MINUTE {
        "just now".into()
    } else if seconds < HOUR {
        format!("{} min ago", (seconds / MINUTE).floor())
    } else if seconds < DAY {
        format!("{} h ago", (seconds / HOUR).floor())
    } else if seconds < DAY * AGO_DAYS {
        format!("{} d ago", (seconds / DAY).floor())
    } else {
        iso_date(ms)
    }
}

/// new Date(ms).toISOString().slice(0, 10), years 0..9999.
fn iso_date(ms: f64) -> String {
    let days = (ms / MS_PER_DAY).floor() as i64;
    // H. Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02}", if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_as_to_iso_string() {
        assert_eq!(iso_date(0.0), "1970-01-01");
        assert_eq!(iso_date(1_763_726_400_000.0), "2025-11-21");
        assert_eq!(iso_date(951_782_400_000.0), "2000-02-29");
    }
}
