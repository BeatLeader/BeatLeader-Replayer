use std::str::FromStr;

use bsr_shell_core::json::{self, obj_set, Json};
use bsr_shell_core::number::{js_number, js_parse_float, js_trim};
use bsr_shell_core::query::parse_playlist_id;

use crate::js::{text_or_empty, truthy_text};

const DESCRIPTION_MAX_UNITS: usize = 500;
const DEFAULT_CHARACTERISTIC: &str = "Standard";
const UNKNOWN_MAP: &str = "Unknown map";

#[derive(Clone, Debug, PartialEq)]
pub struct MapItem {
    pub id: usize,
    pub hash: String,
    pub key: Option<String>,
    pub song_name: String,
    pub level_author_name: String,
    pub difficulties: Vec<(String, String)>,
    pub score_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayType {
    Score,
    Attempt,
}

impl ReplayType {
    const ALL: [ReplayType; 2] = [ReplayType::Score, ReplayType::Attempt];

    pub fn as_str(self) -> &'static str {
        match self {
            ReplayType::Score => "score",
            ReplayType::Attempt => "attempt",
        }
    }

    fn from_name(name: &str) -> Option<ReplayType> {
        name.to_lowercase().parse().ok()
    }
}

#[derive(Debug)]
pub struct UnknownReplayType;

impl FromStr for ReplayType {
    type Err = UnknownReplayType;

    fn from_str(name: &str) -> Result<ReplayType, UnknownReplayType> {
        ReplayType::ALL
            .into_iter()
            .find(|replay_type| replay_type.as_str() == name)
            .ok_or(UnknownReplayType)
    }
}

/// playlistPick: which score of a map's board plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScorePick {
    #[default]
    NoMods,
    Top,
    /// The logged-in viewer's own.
    Player,
}

impl ScorePick {
    pub const ALL: [ScorePick; 3] = [ScorePick::NoMods, ScorePick::Top, ScorePick::Player];
    pub const TITLE: &'static str = "Which score to watch on each map";

    pub fn as_str(self) -> &'static str {
        match self {
            ScorePick::NoMods => "nomods",
            ScorePick::Top => "top",
            ScorePick::Player => "player",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ScorePick::NoMods => "Top score without modifiers",
            ScorePick::Top => "Top score",
            ScorePick::Player => "My score",
        }
    }
}

#[derive(Debug)]
pub struct UnknownScorePick;

impl FromStr for ScorePick {
    type Err = UnknownScorePick;

    fn from_str(name: &str) -> Result<ScorePick, UnknownScorePick> {
        ScorePick::ALL
            .into_iter()
            .find(|pick| pick.as_str() == name)
            .ok_or(UnknownScorePick)
    }
}

/// A step that could not load a map's scores; "My score" asked for while logged out is a 400.
pub fn scores_failed_message(status: Option<u16>, pick: &str) -> &'static str {
    if status == Some(400) && pick == ScorePick::Player.as_str() {
        "Log in on BeatLeader to watch your own scores."
    } else {
        "Couldn't load the scores for this map."
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplayItem {
    pub id: usize,
    pub replay_type: ReplayType,
    /// JS Number(): a float for ids past 2^53.
    pub replay_id: f64,
    pub score_id: Option<String>,
    pub replay: Option<String>,
    /// Deleted or private to the exporter (only type and id written), or an attempt without its URL.
    pub hidden: bool,
    pub description: Option<String>,
    pub player: Option<(Option<String>, String)>,
    pub leaderboard_id: Option<String>,
    pub song_name: String,
    pub mapper: String,
    pub hash: Option<String>,
    pub cover_image: Option<String>,
    /// The server lower-cases its first letter.
    pub difficulty: String,
    pub mode: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Bplist {
    Remote(String),
    Local {
        title: String,
        author: String,
        description: String,
        cover: String,
        items: Vec<MapItem>,
    },
    Replays {
        title: String,
        author: String,
        description: String,
        cover: String,
        items: Vec<ReplayItem>,
    },
}

/// JS `slice(0, units)` in UTF-16 units; a surrogate pair cut in two is dropped whole.
fn js_slice(text: &str, units: usize) -> String {
    let mut taken = 0;
    text.chars()
        .take_while(|c| {
            taken += c.len_utf16();
            taken <= units
        })
        .collect()
}

fn is_integer_text(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Skips what the server's ParsePlaylist skips.
fn replay_item(item: &Json, id: usize) -> Option<ReplayItem> {
    if !matches!(item, Json::Obj(_)) {
        return None;
    }
    let id_text = match item.get("id") {
        None | Some(Json::Null) => String::new(),
        Some(value) => js_trim(&value.to_js_string()).to_owned(),
    };
    if !is_integer_text(&id_text) {
        return None;
    }
    let replay_type = ReplayType::from_name(&text_or_empty(item.get("replayType")))?;
    let replay_id = js_parse_float(&id_text);
    let replay = item
        .get("replayUrl")
        .and_then(Json::as_str)
        .map(js_trim)
        .filter(|url| {
            url.get(..8)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
        })
        .map(str::to_owned);
    let truthy = |key: &str| item.get(key).is_some_and(Json::truthy);
    let detailed =
        truthy("replayUrl") || truthy("playerId") || truthy("leaderboardId") || truthy("hash");
    let description = item
        .get("description")
        .and_then(Json::as_str)
        .filter(|description| !js_trim(description).is_empty())
        .map(|description| js_slice(description, DESCRIPTION_MAX_UNITS));
    let difficulty = item
        .get("difficulty")
        .and_then(Json::as_str)
        .map_or_else(String::new, capitalized);
    let hash = item
        .get("hash")
        .and_then(Json::as_str)
        .filter(|hash| hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_lowercase);
    let player = truthy("playerName").then(|| {
        let name = item
            .get("playerName")
            .map(Json::to_js_string)
            .unwrap_or_default();
        (truthy_text(item.get("playerId")), name)
    });
    let song_name = if truthy("songName") {
        text_or_empty(item.get("songName"))
    } else {
        hash.clone().unwrap_or_else(|| UNKNOWN_MAP.into())
    };
    let hidden = !detailed || (replay_type == ReplayType::Attempt && replay.is_none());
    let score_id = (replay_type == ReplayType::Score).then(|| js_number(replay_id));
    Some(ReplayItem {
        id,
        replay_type,
        replay_id,
        score_id,
        replay,
        hidden,
        description,
        player,
        leaderboard_id: truthy_text(item.get("leaderboardId")),
        song_name,
        mapper: text_or_empty(item.get("levelAuthorName")),
        cover_image: hash
            .as_ref()
            .map(|hash| format!("https://cdn.beatsaver.com/{hash}.jpg")),
        hash,
        difficulty,
        mode: truthy_text(item.get("characteristic"))
            .unwrap_or_else(|| DEFAULT_CHARACTERISTIC.into()),
    })
}

fn title_of(file_name: &str, extensions: &[&str]) -> String {
    let name = if file_name.is_empty() {
        "Playlist"
    } else {
        file_name
    };
    let lower = name.to_lowercase();
    extensions
        .iter()
        .find(|extension| lower.ends_with(*extension))
        .map_or_else(
            || name.to_owned(),
            |extension| name[..name.len() - extension.len()].to_owned(),
        )
}

fn cover_of(playlist: &Json) -> String {
    let image = playlist.get("image").and_then(Json::as_str).unwrap_or("");
    if image.is_empty() {
        String::new()
    } else if image.starts_with("data:") {
        image.to_owned()
    } else {
        format!(
            "data:image/png;base64,{}",
            image.strip_prefix("base64,").unwrap_or(image)
        )
    }
}

fn map_item(song: &Json, id: usize) -> Option<MapItem> {
    let hash = song.get("hash").filter(|hash| hash.truthy())?;
    let difficulties = song
        .get("difficulties")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .map(|difficulty| {
            let name = difficulty
                .get("name")
                .map_or_else(|| "undefined".into(), Json::to_js_string);
            let characteristic = truthy_text(difficulty.get("characteristic"))
                .unwrap_or_else(|| DEFAULT_CHARACTERISTIC.into());
            (name, characteristic)
        })
        .collect();
    Some(MapItem {
        id,
        hash: hash.to_js_string().to_lowercase(),
        key: truthy_text(song.get("key")),
        song_name: text_or_empty(song.get("songName")),
        level_author_name: text_or_empty(song.get("levelAuthorName")),
        difficulties,
        score_id: truthy_text(song.get("customData").and_then(|data| data.get("scoreId"))),
    })
}

pub fn read_bplist(text: &str, file_name: &str) -> Result<Bplist, String> {
    let playlist = json::parse(text.trim_start_matches('\u{feff}'))?;
    let sync_url = playlist.get("customData").and_then(|data| {
        data.get("syncURL")
            .filter(|url| url.truthy())
            .or_else(|| data.get("syncUrl"))
    });
    let beatleader_id = truthy_text(sync_url)
        .filter(|url| url.to_lowercase().contains("beatleader"))
        .and_then(|url| parse_playlist_id(&url));
    if let Some(id) = beatleader_id {
        return Ok(Bplist::Remote(id));
    }
    let cover = cover_of(&playlist);
    let author = text_or_empty(playlist.get("playlistAuthor"));
    let description = text_or_empty(playlist.get("playlistDescription"));
    let title = |extensions: &[&str]| {
        truthy_text(playlist.get("playlistTitle"))
            .unwrap_or_else(|| title_of(file_name, extensions))
    };
    if let Some(replays) = playlist.get("replays").and_then(Json::as_array) {
        let mut items = Vec::new();
        for replay in replays {
            items.extend(replay_item(replay, items.len() + 1));
        }
        return Ok(Bplist::Replays {
            title: title(&[".bsorlist", ".json"]),
            author,
            description,
            cover,
            items,
        });
    }
    let mut items = Vec::new();
    for song in playlist
        .get("songs")
        .and_then(Json::as_array)
        .unwrap_or(&[])
    {
        items.extend(map_item(song, items.len() + 1));
    }
    Ok(Bplist::Local {
        title: title(&[".bplist", ".json"]),
        author,
        description,
        cover,
        items,
    })
}

pub fn pick_score<'a>(scores: &'a [Json], pick: &str) -> Option<&'a Json> {
    if pick == "top" {
        return scores.first();
    }
    scores
        .iter()
        .find(|score| !score.get("modifiers").is_some_and(Json::truthy))
        .or_else(|| scores.first())
}

pub fn write_bplist(title: &str, author: &str, description: &str, items: &[MapItem]) -> String {
    let songs = items
        .iter()
        .map(|item| {
            let mut song = vec![("hash".to_owned(), Json::str(&item.hash))];
            if let Some(key) = &item.key {
                song.push(("key".into(), Json::str(key)));
            }
            song.push(("songName".into(), Json::str(&item.song_name)));
            song.push(("levelAuthorName".into(), Json::str(&item.level_author_name)));
            if !item.difficulties.is_empty() {
                let difficulties = item
                    .difficulties
                    .iter()
                    .map(|(name, characteristic)| {
                        Json::Obj(vec![
                            ("characteristic".into(), Json::str(characteristic)),
                            ("name".into(), Json::str(name)),
                        ])
                    })
                    .collect();
                song.push(("difficulties".into(), Json::Arr(difficulties)));
            }
            if let Some(score_id) = &item.score_id {
                let mut custom_data = Vec::new();
                obj_set(&mut custom_data, "scoreId", Json::str(score_id));
                song.push(("customData".into(), Json::Obj(custom_data)));
            }
            Json::Obj(song)
        })
        .collect();
    Json::Obj(vec![
        ("playlistTitle".into(), Json::str(title)),
        ("playlistAuthor".into(), Json::str(author)),
        ("playlistDescription".into(), Json::str(description)),
        ("songs".into(), Json::Arr(songs)),
    ])
    .stringify_pretty()
}
