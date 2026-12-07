//! The query's answers as the page's script holds them (its objects' fields and their order).

use super::{Load, MapQuery, MapSource, ObjectKind, ReplayQuery, View, ZenWalls};
use crate::json::Json;

fn object(entries: Vec<(&str, Json)>) -> Json {
    Json::Obj(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

fn text(value: &Option<String>) -> Json {
    value.as_deref().map_or(Json::Null, Json::str)
}

impl MapSource {
    pub fn page_json(&self) -> Json {
        match self {
            MapSource::Key(key) => object(vec![("key", Json::str(key))]),
            MapSource::Hash(hash) => object(vec![("hash", Json::str(hash))]),
            MapSource::Zip(zip) => object(vec![("zip", Json::str(zip))]),
        }
    }
}

impl Load {
    pub fn page_json(&self) -> Json {
        let kind = |kind: &str, rest: Vec<(&str, Json)>| {
            let mut entries = vec![("kind", Json::str(kind))];
            entries.extend(rest);
            object(entries)
        };
        match self {
            Load::Tarf { path, map } => {
                kind("tarf", vec![("path", Json::str(path)), ("map", text(map))])
            }
            Load::TaLive { player_id, socket } => kind(
                "taLive",
                vec![("playerId", Json::str(player_id)), ("socket", text(socket))],
            ),
            Load::Live { player_id } => kind("live", vec![("playerId", Json::str(player_id))]),
            Load::MapScore {
                score_id,
                source,
                difficulty,
                mode,
            } => kind(
                "mapScore",
                vec![
                    ("scoreId", Json::str(score_id)),
                    ("source", source.page_json()),
                    ("difficulty", text(difficulty)),
                    ("mode", text(mode)),
                ],
            ),
            Load::Score { score_id, playlist } => kind(
                "score",
                vec![
                    ("scoreId", Json::str(score_id)),
                    ("playlist", text(playlist)),
                ],
            ),
            Load::Link { link, playlist } => kind(
                "link",
                vec![("link", Json::str(link)), ("playlist", text(playlist))],
            ),
            Load::Files { map, bsor } => kind(
                "files",
                vec![("map", Json::str(map)), ("bsor", Json::str(bsor))],
            ),
            Load::PlayerScore {
                id,
                hash,
                player_id,
                difficulty,
                mode,
                context,
            } => kind(
                "playerScore",
                vec![
                    ("id", text(id)),
                    ("hash", text(hash)),
                    ("playerID", Json::str(player_id)),
                    ("difficulty", Json::str(difficulty)),
                    ("mode", Json::str(mode)),
                    ("context", Json::str(context)),
                ],
            ),
            Load::Preview {
                source,
                difficulty,
                mode,
            } => kind(
                "preview",
                vec![
                    ("source", source.page_json()),
                    ("difficulty", text(difficulty)),
                    ("mode", text(mode)),
                ],
            ),
            Load::Playlist { playlist } => {
                kind("playlist", vec![("playlist", Json::str(playlist))])
            }
        }
    }
}

/// A field's refusal: {error}.
pub fn error_json(message: &str) -> Json {
    object(vec![("error", Json::str(message))])
}

impl ReplayQuery {
    pub fn page_json(&self) -> Json {
        match self {
            ReplayQuery::Score { score_id } => object(vec![
                ("kind", Json::str("score")),
                ("scoreId", Json::str(score_id)),
            ]),
            ReplayQuery::Link { link } => {
                object(vec![("kind", Json::str("link")), ("link", Json::str(link))])
            }
            ReplayQuery::Playlist { id } => {
                object(vec![("kind", Json::str("playlist")), ("id", Json::str(id))])
            }
            ReplayQuery::Page { query, load } => object(vec![
                ("kind", Json::str("page")),
                ("query", Json::str(query)),
                ("load", load.page_json()),
            ]),
        }
    }
}

impl MapQuery {
    pub fn page_json(&self) -> Json {
        match self {
            MapQuery::Key { key } => {
                object(vec![("kind", Json::str("key")), ("key", Json::str(key))])
            }
            MapQuery::Hash { hash } => {
                object(vec![("kind", Json::str("hash")), ("hash", Json::str(hash))])
            }
            MapQuery::Zip { url } => {
                object(vec![("kind", Json::str("zip")), ("url", Json::str(url))])
            }
            MapQuery::Leaderboard { id } => object(vec![
                ("kind", Json::str("leaderboard")),
                ("id", Json::str(id)),
            ]),
            MapQuery::Page { query, load } => object(vec![
                ("kind", Json::str("page")),
                ("query", Json::str(query)),
                ("load", load.page_json()),
            ]),
        }
    }
}

impl View {
    pub fn page_json(&self) -> Json {
        object(vec![
            ("zen", Json::Bool(self.zen)),
            (
                "zenWalls",
                self.zen_walls
                    .map_or(Json::Null, |walls| Json::str(walls.as_str())),
            ),
            (
                "hide",
                Json::Arr(
                    self.hide
                        .iter()
                        .map(|kind| Json::str(kind.name()))
                        .collect(),
                ),
            ),
            ("hud", self.hud.map_or(Json::Null, Json::Bool)),
            ("stream", Json::Bool(self.stream)),
        ])
    }

    /// page_json's object back.
    pub fn from_page_json(json: &Json) -> View {
        let names: Vec<&str> = json
            .get("hide")
            .and_then(Json::as_array)
            .unwrap_or(&[])
            .iter()
            .filter_map(Json::as_str)
            .collect();
        View {
            zen: json.get("zen").is_some_and(Json::truthy),
            zen_walls: json
                .get("zenWalls")
                .and_then(Json::as_str)
                .and_then(ZenWalls::from_name),
            hide: ObjectKind::ALL
                .into_iter()
                .filter(|kind| names.contains(&kind.name()))
                .collect(),
            hud: json.get("hud").and_then(Json::as_bool),
            stream: json.get("stream").is_some_and(Json::truthy),
        }
    }
}
