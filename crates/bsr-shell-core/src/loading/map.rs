use crate::json::Json;
use crate::sources;

/// Where a map's files come from, by its hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapSources {
    /// A hash of 40 characters or more (the first 40 of the normalized one): BeatLeader's map folder mirror (looked up
    /// by `key` when unknown), the viewer's CustomLevels folder, then BeatSaver's zips.
    Mirror { key: String },
    /// Another hash: the mirror when its folder is known, else BeatLeader's song CDN zip (the hash as written).
    SongsCdn { zip: String },
}

const KEY_LENGTH: usize = 40;

impl MapSources {
    pub fn of(hash: &str) -> MapSources {
        // JavaScript's length and substring: UTF-16 units.
        let id: Vec<u16> = sources::normalize_hash(hash).encode_utf16().collect();
        if id.len() >= KEY_LENGTH {
            MapSources::Mirror {
                key: String::from_utf16_lossy(&id[..KEY_LENGTH]),
            }
        } else {
            MapSources::SongsCdn {
                zip: sources::songs_cdn_zip(hash),
            }
        }
    }

    pub fn key(&self) -> Option<&str> {
        match self {
            MapSources::Mirror { key } => Some(key),
            MapSources::SongsCdn { .. } => None,
        }
    }

    /// The zips a cover image is read from when the mirror has none.
    pub fn cover_zips(&self) -> Vec<String> {
        match self {
            MapSources::Mirror { key } => sources::beatsaver_zips(key).into(),
            MapSources::SongsCdn { zip } => vec![zip.clone()],
        }
    }
}

// The songs CDN's official level ids are case-sensitive.
pub fn level_hash(hash: &str) -> String {
    match MapSources::of(hash) {
        MapSources::Mirror { .. } => hash.to_lowercase(),
        MapSources::SongsCdn { .. } => hash.to_owned(),
    }
}

/// The zips of a 40-character `key` in the order they are tried, from BeatSaver's /maps/hash/<key> answer (Null when
/// it failed): the newest version's download first when it is this hash, else last.
pub fn zip_fallbacks(key: &str, versions: &Json) -> Vec<String> {
    let newest = versions
        .get("versions")
        .and_then(Json::as_array)
        .and_then(|versions| versions.first());
    let current = newest.and_then(|v| {
        let text = |name| v.get(name).and_then(Json::as_str);
        Some((text("hash")?, text("downloadURL")?))
    });
    sources::zip_fallbacks(key, current)
}
