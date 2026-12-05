//! What a load opens: a score, a replay link, files, a player's score, a map preview or a playlist; read from page
//! queries, the open box's text and paths on disk.

use std::path::{Path, PathBuf};

use bsr_shell_core::query::{self, MapQuery, MapSource, Params, ReplayQuery};

use super::is_url;

#[derive(Clone, Debug)]
pub enum Source {
    /// A player's live stream (its channel id); the live view makes its loads.
    Live(String),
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
    pub fn from_query(load: query::Load) -> Source {
        match load {
            query::Load::Live { player_id } => Source::Live(player_id),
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
        }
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

/// A command-line argument or the open box's text: a local path, a page query, else the replay forms then the map
/// forms (`tab`: the open box's tab picks one set). The page parameters it carries go to `params`.
pub fn source_of_text(
    text: &str,
    tab: Option<bool>,
    params: &mut Params,
) -> Result<Option<Source>, String> {
    if let Some(s) = local_source(text) {
        return Ok(Some(s));
    }
    if tab.is_none() && (text.starts_with('?') || (text.contains('=') && !text.contains("://"))) {
        *params = Params::parse(text);
        return Ok(query::load_of(params).map(Source::from_query));
    }
    if tab != Some(true) {
        match query::parse_replay_query(text) {
            Ok(ReplayQuery::Score { score_id }) => return Ok(Some(Source::Score(score_id))),
            Ok(ReplayQuery::Link { link }) => return Ok(Some(Source::Link(link))),
            Ok(ReplayQuery::Page { query, load }) => {
                *params = Params::parse(&query);
                return Ok(Some(Source::from_query(load)));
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
            Ok(Some(Source::from_query(load)))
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
