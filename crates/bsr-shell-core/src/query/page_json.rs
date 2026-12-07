//! The query's answers as the page's script holds them (its objects' fields and their order).

use super::{Load, MapQuery, MapSource, ObjectKind, ReplayQuery, View, ZenWalls};
use crate::json::{optional_text, Json};

fn text(value: &Option<String>) -> Json {
    optional_text(value.as_deref())
}

impl MapSource {
    pub fn page_json(&self) -> Json {
        match self {
            MapSource::Key(key) => Json::object([("key", Json::str(key))]),
            MapSource::Hash(hash) => Json::object([("hash", Json::str(hash))]),
            MapSource::Zip(zip) => Json::object([("zip", Json::str(zip))]),
        }
    }
}

impl Load {
    pub fn page_json(&self) -> Json {
        let kind = |kind: &str, rest: Vec<(&str, Json)>| {
            let mut entries = vec![("kind".to_owned(), Json::str(kind))];
            entries.extend(rest.into_iter().map(|(key, value)| (key.to_owned(), value)));
            Json::Obj(entries)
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
    Json::object([("error", Json::str(message))])
}

impl ReplayQuery {
    pub fn page_json(&self) -> Json {
        match self {
            ReplayQuery::Score { score_id } => Json::object([
                ("kind", Json::str("score")),
                ("scoreId", Json::str(score_id)),
            ]),
            ReplayQuery::Link { link } => {
                Json::object([("kind", Json::str("link")), ("link", Json::str(link))])
            }
            ReplayQuery::Playlist { id } => {
                Json::object([("kind", Json::str("playlist")), ("id", Json::str(id))])
            }
            ReplayQuery::Page { query, load } => Json::object([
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
                Json::object([("kind", Json::str("key")), ("key", Json::str(key))])
            }
            MapQuery::Hash { hash } => {
                Json::object([("kind", Json::str("hash")), ("hash", Json::str(hash))])
            }
            MapQuery::Zip { url } => {
                Json::object([("kind", Json::str("zip")), ("url", Json::str(url))])
            }
            MapQuery::Leaderboard { id } => {
                Json::object([("kind", Json::str("leaderboard")), ("id", Json::str(id))])
            }
            MapQuery::Page { query, load } => Json::object([
                ("kind", Json::str("page")),
                ("query", Json::str(query)),
                ("load", load.page_json()),
            ]),
        }
    }
}

impl View {
    pub fn page_json(&self) -> Json {
        Json::object([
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
