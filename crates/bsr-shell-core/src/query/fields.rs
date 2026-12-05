use url::Url;

use super::{load_of, Load, Params};
use crate::number::{is_js_whitespace, js_trim};

const DROPPED_PARAMS: [&str; 13] = [
    "overlay",
    "overlayMode",
    "overlayHost",
    "bench",
    "benchEnd",
    "diag",
    "wasm",
    "setupSlice",
    "gameSettings",
    "t",
    "gpuLimits",
    "bundles",
    "stream",
];

const BEATLEADER: [&str; 4] = [
    "beatleader.com",
    "beatleader.xyz",
    "beatleader.net",
    "beatleader.pro",
];
const BEATSAVER: [&str; 1] = ["beatsaver.com"];

fn is_hex(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_digits(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_digit())
}

/// 8-4-4-4-12 hex groups, each dash optional.
fn guid(text: &str) -> Option<String> {
    let joined: String = text.chars().filter(|c| *c != '-').collect();
    (joined.len() == 32 && is_hex(&joined) && dashes_at_group_ends(text))
        .then(|| joined.to_lowercase())
}

fn dashes_at_group_ends(text: &str) -> bool {
    let mut digits = 0;
    for c in text.chars() {
        if c == '-' {
            if ![8, 12, 16, 20].contains(&digits) {
                return false;
            }
        } else {
            digits += 1;
        }
    }
    !text.contains("--")
}

fn parse_url(text: &str) -> Option<Url> {
    let text = js_trim(text);
    if text.is_empty() {
        return None;
    }
    let has_scheme = text.starts_with(|c: char| c.is_ascii_alphabetic())
        && text.find("://").is_some_and(|end| {
            text[..end]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
        });
    let with_scheme;
    let text = if has_scheme {
        text
    } else if host_looking(text) {
        with_scheme = format!("https://{text}");
        &with_scheme
    } else {
        return None;
    };
    let url = Url::parse(text).ok()?;
    matches!(url.scheme(), "http" | "https").then_some(url)
}

fn host_looking(text: &str) -> bool {
    let end = text.find(['/', '?']).unwrap_or(text.len());
    let (host, port) = match text[..end].split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (&text[..end], None),
    };
    let labels: Vec<&str> = host.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && port.is_none_or(|port| !port.is_empty() && is_digits(port))
}

fn host_is(url: &Url, domains: &[&str]) -> bool {
    let host = url.host_str().unwrap_or("").to_lowercase();
    domains
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
}

pub fn parse_playlist_id(text: &str) -> Option<String> {
    let text = js_trim(text);
    if text.is_empty() {
        return None;
    }
    if is_digits(text) {
        return Some(text.to_owned());
    }
    if let Some(id) = guid(text) {
        return Some(id);
    }
    let url = Url::parse(text).ok()?;
    if let Some((_, value)) = url.query_pairs().find(|(key, _)| key == "playlist") {
        if !value.is_empty() {
            return parse_playlist_id(&value);
        }
    }
    // /\/playlist\/(?:guid\/)?([0-9a-f-]{32,36}|\d+)(?:[/?#]|$)/i over pathname + '/'
    let path = format!("{}/", url.path());
    let lower = path.to_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find("/playlist/") {
        let mut rest = &path[from + found + "/playlist/".len()..];
        if rest.to_lowercase().starts_with("guid/") {
            rest = &rest["guid/".len()..];
        }
        let id: String = rest
            .chars()
            .take_while(|c| *c != '/' && *c != '?' && *c != '#')
            .collect();
        let hexish =
            (32..=36).contains(&id.len()) && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        if hexish || (!id.is_empty() && is_digits(&id)) {
            return parse_playlist_id(&id);
        }
        from += found + 1;
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayQuery {
    Score {
        score_id: String,
    },
    Link {
        link: String,
    },
    Playlist {
        id: String,
    },
    /// A link to this player or the old one, as this page's query.
    Page {
        query: String,
        load: Load,
    },
}

fn beatleader_replay_link(url: &Url) -> Option<ReplayQuery> {
    let lower = url.path().to_lowercase();
    let trimmed = lower.strip_suffix('/').unwrap_or(&lower);
    if let Some(id) = trimmed
        .strip_prefix("/score/")
        .filter(|id| !id.is_empty() && is_digits(id))
    {
        return Some(ReplayQuery::Score {
            score_id: id.to_owned(),
        });
    }
    let guid_path = lower.match_indices("/playlist/").any(|(at, found)| {
        let rest = &lower[at + found.len()..];
        let rest = rest.strip_prefix("guid/").unwrap_or(rest);
        rest.chars()
            .take_while(|c| c.is_ascii_hexdigit() || *c == '-')
            .count()
            >= 32
    });
    let v2 = lower
        .strip_prefix("/v2/playlist/")
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    if lower.starts_with("/playlist/") || guid_path || v2 {
        return parse_playlist_id(url.as_str()).map(|id| ReplayQuery::Playlist { id });
    }
    None
}

pub fn parse_replay_query(text: &str) -> Result<ReplayQuery, &'static str> {
    let text = js_trim(text);
    if text.is_empty() {
        return Err("Paste a score id or a link.");
    }
    if is_digits(text) {
        return Ok(ReplayQuery::Score {
            score_id: text.to_owned(),
        });
    }
    if let Some(id) = guid(text) {
        return Ok(ReplayQuery::Playlist { id });
    }
    let url = parse_url(text).ok_or("Not a score id or a link.")?;
    if host_is(&url, &BEATLEADER) {
        if let Some(query) = beatleader_replay_link(&url) {
            return Ok(query);
        }
    }
    let path = url.path().to_lowercase();
    let replay_cdn = url
        .host_str()
        .unwrap_or("")
        .to_lowercase()
        .starts_with("cdn.replays.beatleader.");
    if path.ends_with(".bsor") || path.ends_with(".bsortemp") || replay_cdn {
        return Ok(ReplayQuery::Link {
            link: url.as_str().to_owned(),
        });
    }
    let params = Params::parse(url.query().unwrap_or(""));
    match load_of(&params) {
        Some(Load::Preview { .. }) => Err("That is a map link: open it in the Maps tab."),
        Some(load) => {
            let mut params = params;
            for key in DROPPED_PARAMS {
                params.delete(key);
            }
            Ok(ReplayQuery::Page {
                query: params.to_query(),
                load,
            })
        }
        None => Err("This link names no replay."),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapQuery {
    Key {
        key: String,
    },
    Hash {
        hash: String,
    },
    Zip {
        url: String,
    },
    Leaderboard {
        id: String,
    },
    /// A preview link of this player, as this page's query.
    Page {
        query: String,
        load: Load,
    },
}

fn typed_map(lower: &str) -> Option<MapQuery> {
    let bsr = lower.strip_prefix('!').unwrap_or(lower);
    if let Some(rest) = bsr.strip_prefix("bsr") {
        let key = rest.trim_start_matches(is_js_whitespace);
        if key.len() < rest.len() && (1..=8).contains(&key.len()) && is_hex(key) {
            return Some(MapQuery::Key {
                key: key.to_owned(),
            });
        }
    }
    let hash = lower.strip_prefix("custom_level_").unwrap_or(lower);
    if hash.len() == 40 && is_hex(hash) {
        return Some(MapQuery::Hash {
            hash: hash.to_owned(),
        });
    }
    if (1..=8).contains(&lower.len()) && is_hex(lower) {
        return Some(MapQuery::Key {
            key: lower.to_owned(),
        });
    }
    None
}

fn beatsaver_key(path_lower: &str) -> Option<&str> {
    ["/maps/", "/beatmap/"].into_iter().find_map(|prefix| {
        let key = path_lower
            .strip_prefix(prefix)?
            .split('/')
            .next()
            .unwrap_or("");
        ((1..=8).contains(&key.len()) && is_hex(key)).then_some(key)
    })
}

/// /^\/leaderboard\/(?:approval\/)?[a-z]+\/([0-9a-z]+)(?:[/?#]|$)/i; the id keeps its case.
fn leaderboard_id(path: &str) -> Option<&str> {
    // A parsed URL's path is ASCII: the lowercase copy has the same byte offsets.
    let path_lower = path.to_lowercase();
    let after_prefix = path_lower.strip_prefix("/leaderboard/")?;
    let approval = if after_prefix.starts_with("approval/") {
        "approval/".len()
    } else {
        0
    };
    let mut parts = path["/leaderboard/".len() + approval..].split('/');
    let (kind, id) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let valid = !kind.is_empty()
        && kind.bytes().all(|b| b.is_ascii_alphabetic())
        && !id.is_empty()
        && id.bytes().all(|b| b.is_ascii_alphanumeric());
    valid.then_some(id)
}

pub fn parse_map_query(text: &str) -> Result<MapQuery, &'static str> {
    let text = js_trim(text);
    if text.is_empty() {
        return Err("Paste a bsr code, a map page or a zip link.");
    }
    if let Some(query) = typed_map(&text.to_lowercase()) {
        return Ok(query);
    }
    let url = parse_url(text).ok_or("Not a bsr code, a map hash or a link.")?;
    let path = url.path();
    let path_lower = path.to_lowercase();
    if host_is(&url, &BEATSAVER) && !path_lower.ends_with(".zip") {
        return match beatsaver_key(&path_lower) {
            Some(key) => Ok(MapQuery::Key {
                key: key.to_owned(),
            }),
            None => Err("A BeatSaver link to a map page (beatsaver.com/maps/<key>) is needed."),
        };
    }
    if host_is(&url, &BEATLEADER) {
        if let Some(id) = leaderboard_id(path) {
            return Ok(MapQuery::Leaderboard { id: id.to_owned() });
        }
    }
    if path_lower.ends_with(".zip") {
        return Ok(MapQuery::Zip {
            url: url.as_str().to_owned(),
        });
    }
    let params = Params::parse(url.query().unwrap_or(""));
    match load_of(&params) {
        Some(load @ Load::Preview { .. }) => {
            let mut query = Params::default();
            for key in ["id", "hash", "mapLink", "difficulty", "mode"] {
                if let Some(value) = params.get(key).filter(|value| !value.is_empty()) {
                    query.set(key, value);
                }
            }
            Ok(MapQuery::Page {
                query: query.to_query(),
                load,
            })
        }
        Some(_) => Err("That is a replay link: open it in the Replays tab."),
        None => Err("This link names no map."),
    }
}
