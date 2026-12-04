//! web/maps-folder.js's pure parts ("My maps"): what a picked folder is, an Info.dat's card fields (v2 / v4), the
//! difficulty badges, the filter and the "3 min ago".

use bsr_shell_core::json::{self, Json};

/// By the folder's name and its entries' names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderKind {
    /// An Info.dat in it: one map.
    Map,
    /// Beat Saber_Data in it: the game's folder.
    Game,
    /// CustomLevels / CustomWIPLevels in it: Beat Saber_Data.
    Data,
    /// CustomWIPLevels itself.
    Wip,
    /// A folder of maps.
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
    let has = |n: &str| children.iter().any(|c| c.to_lowercase() == n);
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
    /// None: JS undefined.
    pub difficulty: Option<String>,
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InfoSet {
    pub characteristic: String,
    pub difficulties: Vec<InfoDifficulty>,
}

/// An Info.dat's card fields.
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

/// Trimmed, NULs out, from the first `{` on.
fn json_clean(text: &str) -> Option<Json> {
    let t: String = text.trim().chars().filter(|&c| c != '\0').collect();
    let t = if t.starts_with('{') { t.as_str() } else { &t[t.find('{')?..] };
    json::parse(t).ok()
}

fn truthy(v: Option<&Json>) -> bool {
    v.is_some_and(Json::truthy)
}

/// `v || ''`.
fn text(v: Option<&Json>) -> String {
    if truthy(v) { v.map(Json::to_js_string).unwrap_or_default() } else { String::new() }
}

fn num(v: Option<&Json>) -> f64 {
    if truthy(v) { v.and_then(Json::as_f64).unwrap_or(0.0) } else { 0.0 }
}

fn label(custom: Option<&Json>, key: &str) -> Option<String> {
    let l = custom.filter(|c| truthy(Some(c))).and_then(|c| c.get(key));
    truthy(l).then(|| text(l))
}

/// v2 / v4; None when it is no map info.
pub fn parse_info(text_in: &str) -> Option<MapInfo> {
    let j = json_clean(text_in)?;
    if !matches!(j, Json::Obj(_) | Json::Arr(_)) {
        return None;
    }
    if let Some(list) = j.get("difficultyBeatmaps").and_then(Json::as_array) {
        let song = j.get("song");
        let field = |k: &str| text(song.and_then(|s| s.get(k)));
        let mut sets: Vec<InfoSet> = Vec::new();
        let mut mappers: Vec<String> = Vec::new();
        for d in list {
            let c = if truthy(d.get("characteristic")) { text(d.get("characteristic")) } else { "Standard".to_owned() };
            let entry = InfoDifficulty { difficulty: d.get("difficulty").map(Json::to_js_string), label: label(d.get("customData"), "difficultyLabel") };
            match sets.iter_mut().find(|s| s.characteristic == c) {
                Some(s) => s.difficulties.push(entry),
                None => sets.push(InfoSet { characteristic: c, difficulties: vec![entry] }),
            }
            for m in d.get("beatmapAuthors").and_then(|a| a.get("mappers")).and_then(Json::as_array).unwrap_or(&[]) {
                let m = m.to_js_string();
                if !mappers.contains(&m) {
                    mappers.push(m);
                }
            }
        }
        let audio = j.get("audio");
        return Some(MapInfo {
            song: field("title"),
            sub: field("subTitle"),
            artist: field("author"),
            mapper: mappers.join(", "),
            bpm: num(audio.and_then(|a| a.get("bpm"))),
            cover: text(j.get("coverImageFilename")),
            song_file: text(audio.and_then(|a| a.get("songFilename"))),
            environment: text(j.get("environmentNames").and_then(Json::as_array).and_then(|e| e.first())),
            sets,
        });
    }
    if let Some(list) = j.get("_difficultyBeatmapSets").and_then(Json::as_array) {
        let sets = list
            .iter()
            .map(|s| InfoSet {
                characteristic: if truthy(s.get("_beatmapCharacteristicName")) { text(s.get("_beatmapCharacteristicName")) } else { "Standard".to_owned() },
                difficulties: s.get("_difficultyBeatmaps").and_then(Json::as_array).unwrap_or(&[]).iter().map(|d| InfoDifficulty { difficulty: d.get("_difficulty").map(Json::to_js_string), label: label(d.get("_customData"), "_difficultyLabel") }).collect(),
            })
            .collect();
        return Some(MapInfo {
            song: text(j.get("_songName")),
            sub: text(j.get("_songSubName")),
            artist: text(j.get("_songAuthorName")),
            mapper: text(j.get("_levelAuthorName")),
            bpm: num(j.get("_beatsPerMinute")),
            cover: text(j.get("_coverImageFilename")),
            song_file: text(j.get("_songFilename")),
            environment: text(j.get("_environmentName")),
            sets,
        });
    }
    None
}

const DIFF_ORDER: [&str; 5] = ["Easy", "Normal", "Hard", "Expert", "ExpertPlus"];

/// The Standard set's (else the first set's) difficulties in the game's order, and how many other sets.
#[derive(Clone, Debug, PartialEq)]
pub struct Badges {
    pub characteristic: String,
    pub list: Vec<String>,
    pub others: usize,
}

pub fn badges(info: &MapInfo) -> Badges {
    let set = info.sets.iter().find(|s| s.characteristic == "Standard").or(info.sets.first());
    let mut list: Vec<String> = set.map(|s| s.difficulties.iter().filter_map(|d| d.difficulty.clone()).collect()).unwrap_or_default();
    // Stable; an unknown name first, as indexOf's -1.
    list.sort_by_key(|d| DIFF_ORDER.iter().position(|o| o == d).map_or(-1, |p| p as i64));
    Badges { characteristic: set.map(|s| s.characteristic.clone()).unwrap_or_default(), list, others: info.sets.len().saturating_sub(1) }
}

/// Every word of the query in the folder name, song, sub name, artist or mapper (case-insensitive).
pub fn matches_filter(folder: &str, info: Option<&MapInfo>, query: &str) -> bool {
    let q = query.to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() {
        return true;
    }
    let hay = match info {
        Some(i) => [folder, &i.song, &i.sub, &i.artist, &i.mapper].join(" "),
        None => [folder, "", "", "", ""].join(" "),
    }
    .to_lowercase();
    words.iter().all(|w| hay.contains(w))
}

/// "3 min ago" (`ms`, `now`: ms since 1970); a UTC date past 60 days.
pub fn ago(ms: f64, now: f64) -> String {
    let s = ((now - ms) / 1000.0).max(0.0);
    if s < 60.0 {
        "just now".into()
    } else if s < 3600.0 {
        format!("{} min ago", (s / 60.0).floor())
    } else if s < 86400.0 {
        format!("{} h ago", (s / 3600.0).floor())
    } else if s < 86400.0 * 60.0 {
        format!("{} d ago", (s / 86400.0).floor())
    } else {
        iso_date(ms)
    }
}

/// new Date(ms).toISOString().slice(0, 10), years 0..9999.
pub fn iso_date(ms: f64) -> String {
    let days = (ms / 86_400_000.0).floor() as i64;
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
