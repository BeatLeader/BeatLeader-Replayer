use super::{normalize_difficulty, Params};
use crate::loading::level_hash;
use crate::number::js_trim;
use crate::sources::encode_component;
use std::ops::RangeInclusive;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Load {
    /// A TARF recording by URL, with its map's URL when given.
    Tarf {
        path: String,
        map: Option<String>,
    },
    /// A TA live stream (`socket`: a server other than TA's own).
    TaLive {
        player_id: String,
        socket: Option<String>,
    },
    /// A player's live stream.
    Live {
        player_id: String,
    },
    Score {
        score_id: String,
        playlist: Option<String>,
    },
    Link {
        link: String,
        playlist: Option<String>,
    },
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
        source: MapSource,
        difficulty: Option<String>,
        mode: Option<String>,
    },
    Playlist {
        playlist: String,
    },
    MapScore {
        score_id: String,
        source: MapSource,
        difficulty: Option<String>,
        mode: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapSource {
    Key(String),
    Hash(String),
    Zip(String),
}

/// CompCube's TA server (`?liveSource=cocu`).
const COMPCUBE_SOCKET: &str = "wss://ws.compcube.net";

/// /^[A-Za-z0-9_-]{1,32}$/
fn is_live_channel(text: &str) -> bool {
    (1..=32).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn is_hex(text: &str, lengths: RangeInclusive<usize>) -> bool {
    lengths.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn map_source(hash: Option<&str>, id: Option<&str>) -> Option<MapSource> {
    match (hash, id) {
        (Some(hash), _) => Some(MapSource::Hash(level_hash(hash))),
        (None, Some(key)) if is_hex(key, 1..=8) => Some(MapSource::Key(key.to_lowercase())),
        (None, Some(level)) => Some(MapSource::Hash(level_hash(level))),
        (None, None) => None,
    }
}

/// Other players' names for a key.
fn alias(key: &str) -> Option<&'static str> {
    match key {
        "mode" => Some("characteristic"),
        "scoreId" => Some("scoreIdBL"),
        "link" => Some("replayUrl"),
        _ => None,
    }
}

pub fn load_of(params: &Params) -> Option<Load> {
    // `params.get(key) || params.get(alias)`: only an empty value (not a blank one) falls back
    let get = |key: &str| {
        params
            .get(key)
            .filter(|value| !value.is_empty())
            .or_else(|| alias(key).and_then(|alias| params.get(alias)))
            .map(js_trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    if let Some(path) = get("tarfPath").or_else(|| get("tarfpath")) {
        return Some(Load::Tarf {
            path,
            map: get("map"),
        });
    }
    let live_source = get("liveSource").or_else(|| get("livesource"));
    let ta_source = matches!(live_source.as_deref(), Some("ta" | "cocu"));
    let ta_player = get("taLive").or_else(|| {
        ta_source
            .then(|| {
                get("playerId")
                    .or_else(|| get("playerid"))
                    .or_else(|| get("live"))
            })
            .flatten()
    });
    if let Some(player_id) = ta_player {
        let compcube = (live_source.as_deref() == Some("cocu")).then(|| COMPCUBE_SOCKET.to_owned());
        return Some(Load::TaLive {
            player_id,
            socket: get("taSocket").or(compcube),
        });
    }
    if let Some(player_id) = get("live").filter(|live| is_live_channel(live)) {
        return Some(Load::Live { player_id });
    }
    let (id, hash) = (get("id"), get("hash"));
    let map_view = map_source(hash.as_deref(), id.as_deref())
        .filter(|_| get("playerID").is_none() && get("playlist").is_none());
    if let (Some(score_id), Some(source)) = (get("scoreId"), map_view) {
        return Some(Load::MapScore {
            score_id,
            source,
            difficulty: get("difficulty"),
            mode: get("mode"),
        });
    }
    if let Some(score_id) = get("scoreId") {
        return Some(Load::Score {
            score_id,
            playlist: get("playlist"),
        });
    }
    if let Some(link) = get("link") {
        return Some(Load::Link {
            link,
            playlist: get("playlist"),
        });
    }
    if let (Some(map), Some(bsor)) = (get("map"), get("bsor")) {
        return Some(Load::Files { map, bsor });
    }
    if let Some(player_id) = get("playerID").filter(|_| id.is_some() || hash.is_some()) {
        let difficulty = get("difficulty")
            .and_then(|d| normalize_difficulty(&d))
            .unwrap_or("ExpertPlus")
            .to_owned();
        return Some(Load::PlayerScore {
            id,
            hash,
            player_id,
            difficulty,
            mode: get("mode").unwrap_or_else(|| "Standard".into()),
            context: get("context").unwrap_or_else(|| "general".into()),
        });
    }
    if id.is_some() || hash.is_some() || get("mapLink").is_some() {
        let source = map_source(hash.as_deref(), id.as_deref())
            .unwrap_or_else(|| MapSource::Zip(get("mapLink").unwrap()));
        return Some(Load::Preview {
            source,
            difficulty: get("difficulty"),
            mode: get("mode"),
        });
    }
    if let Some(map) = get("map") {
        let source = if is_hex(&map, 40..=40) {
            MapSource::Hash(map.to_lowercase())
        } else if is_hex(&map, 1..=8) {
            MapSource::Key(map.to_lowercase())
        } else {
            MapSource::Zip(map)
        };
        return Some(Load::Preview {
            source,
            difficulty: get("difficulty"),
            mode: get("mode"),
        });
    }
    get("playlist").map(|playlist| Load::Playlist { playlist })
}

fn preview_params(
    source: &MapSource,
    difficulty: Option<&str>,
    mode: Option<&str>,
    with_zip: bool,
) -> Params {
    let mut params = Params::default();
    match source {
        MapSource::Key(key) if !key.is_empty() => params.set("id", key),
        MapSource::Hash(hash) if !hash.is_empty() => params.set("hash", hash),
        MapSource::Zip(zip) if with_zip && !zip.is_empty() => params.set("mapLink", zip),
        _ => {}
    }
    if let Some(difficulty) = difficulty.filter(|d| !d.is_empty()) {
        params.set("difficulty", difficulty);
    }
    if let Some(mode) = mode.filter(|m| !m.is_empty()) {
        params.set("mode", mode);
    }
    params
}

pub fn preview_query(source: &MapSource, difficulty: Option<&str>, mode: Option<&str>) -> String {
    preview_params(source, difficulty, mode, true).to_query()
}

/// A zip map has no leaderboard: the score query leaves the map out.
pub fn map_score_query(
    source: &MapSource,
    difficulty: Option<&str>,
    mode: Option<&str>,
    score_id: &str,
) -> String {
    let preview = preview_params(source, difficulty, mode, false);
    format!(
        "{}&scoreId={}",
        preview.to_query(),
        encode_component(score_id)
    )
}
