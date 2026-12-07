//! The channel's ids and URLs, a recording's map, the announced next map.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_number;
use bsr_shell_core::web_url::WebUrl;

pub const LIVE_SOCKET: &str = "wss://sockets.api.beatleader.com/stream/player/listen";
const LIVE_PATH: &str = "/stream/player/listen";
const DEV_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];
const HASH_LENGTH: usize = 40;

/// The protocol's channel ids: letters, digits, _ and -, up to 32.
fn is_channel_id(text: &str) -> bool {
    (1..=32).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn live_player_id(value: &str) -> Option<String> {
    let v = bsr_shell_core::number::js_trim(value);
    is_channel_id(v).then(|| v.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocketUrl {
    pub url: String,
    pub dev: bool,
    /// An override refused.
    pub ignored: bool,
}

/// The production server, or (a test switch) ?liveSocket=<ws url> only for a localhost host (never an arbitrary host
/// from a link); the mock's login ?as=<userId> only with such a dev socket.
pub fn live_socket_url(live_socket: Option<&str>, login_as: Option<&str>) -> SocketUrl {
    let production = |ignored| SocketUrl {
        url: LIVE_SOCKET.to_owned(),
        dev: false,
        ignored,
    };
    let Some(raw) = live_socket.filter(|r| !r.is_empty()) else {
        return production(false);
    };
    let Some(mut u) = WebUrl::parse(raw) else {
        return production(true);
    };
    let dev_host = u
        .host()
        .is_some_and(|h| DEV_HOSTS.contains(&h.to_lowercase().as_str()));
    if !matches!(u.scheme().as_str(), "ws" | "wss") || !dev_host {
        return production(true);
    }
    if u.path() == "/" || u.path().is_empty() {
        u.set_path(LIVE_PATH);
    }
    if let Some(id) = login_as.filter(|a| is_channel_id(a)) {
        let query = u.query();
        let mut pairs: Vec<(String, String)> = form_urlencoded::parse(query.as_bytes())
            .filter(|(k, _)| k != "as")
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let at = form_urlencoded::parse(query.as_bytes())
            .position(|(k, _)| k == "as")
            .unwrap_or(pairs.len());
        pairs.insert(at.min(pairs.len()), ("as".to_owned(), id.to_owned()));
        u.set_query(
            &form_urlencoded::Serializer::new(String::new())
                .extend_pairs(pairs)
                .finish(),
        );
    }
    SocketUrl {
        url: u.href(),
        dev: true,
        ignored: false,
    }
}

/// The first `n` UTF-16 code units, as String.prototype.slice(0, n) (a pair is never split here).
fn utf16_prefix(text: &str, n: usize) -> &str {
    let mut units = 0;
    for (at, c) in text.char_indices() {
        units += c.len_utf16();
        if units > n {
            return &text[..at];
        }
    }
    text
}

fn field<'a>(value: &'a Json, key: &str) -> Option<&'a Json> {
    value.get(key).filter(|v| v.truthy())
}

fn text_or(value: &Json, key: &str, fallback: &str) -> String {
    field(value, key).map_or_else(|| fallback.to_owned(), Json::to_js_string)
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecordingMap {
    pub hash: String,
    pub mode: String,
    pub difficulty: String,
    pub jump_distance: f64,
}

/// A recording summary's map; None without its info's hash.
pub fn recording_map(summary: Option<&Json>) -> Option<RecordingMap> {
    let info = summary.and_then(|s| field(s, "info"))?;
    let hash = field(info, "hash")?;
    Some(RecordingMap {
        hash: hash.to_js_string().to_lowercase(),
        mode: text_or(info, "mode", "Standard"),
        difficulty: text_or(info, "difficulty", "ExpertPlus"),
        jump_distance: field(info, "jumpDistance")
            .and_then(Json::as_f64)
            .unwrap_or(0.0),
    })
}

/// The same map and difficulty (a restart: the player may keep the map: a staged switch).
pub fn same_recording_map(a: Option<&Json>, b: Option<&Json>) -> bool {
    match (recording_map(a), recording_map(b)) {
        (Some(x), Some(y)) => {
            utf16_prefix(&x.hash, HASH_LENGTH) == utf16_prefix(&y.hash, HASH_LENGTH)
                && x.mode == y.mode
                && x.difficulty == y.difficulty
        }
        _ => false,
    }
}

fn up_next_hash(u: &Json) -> Option<String> {
    let hash = field(u, "hash")?.to_js_string();
    Some(utf16_prefix(&hash, HASH_LENGTH).to_lowercase())
}

/// The prefetch key of an upNext's map (PROTOCOL 1.7).
pub fn up_next_key(u: Option<&Json>) -> Option<String> {
    let u = u?;
    let hash = up_next_hash(u)?;
    Some(format!(
        "{hash}|{}|{}",
        text_or(u, "mode", "Standard"),
        text_or(u, "difficulty", "")
    ))
}

/// PROTOCOL 1.7: the same hash, mode and difficulty; an upNext without a difficulty matches any of the map's.
pub fn up_next_matches(u: Option<&Json>, summary: Option<&Json>) -> bool {
    let (Some(u), Some(r)) = (u, recording_map(summary)) else {
        return false;
    };
    let Some(hash) = up_next_hash(u) else {
        return false;
    };
    if hash != utf16_prefix(&r.hash, HASH_LENGTH) || text_or(u, "mode", "Standard") != r.mode {
        return false;
    }
    field(u, "difficulty").is_none_or(|d| d.to_js_string() == r.difficulty)
}

/// `starts_at` / `now`: server ms.
pub fn countdown_text(starts_at: Option<f64>, now: f64) -> String {
    let Some(starts_at) = starts_at.filter(|s| s.is_finite()) else {
        return String::new();
    };
    let s = ((starts_at - now) / 1000.0).ceil();
    if s <= 0.0 {
        return "Starting…".to_owned();
    }
    format!(
        "in {}:{:0>2}",
        js_number((s / 60.0).floor()),
        js_number(s % 60.0)
    )
}
