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
    let trimmed = bsr_shell_core::number::js_trim(value);
    is_channel_id(trimmed).then(|| trimmed.to_owned())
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
    let Some(raw) = live_socket.filter(|value| !value.is_empty()) else {
        return production(false);
    };
    let Some(mut url) = WebUrl::parse(raw) else {
        return production(true);
    };
    let dev_host = url
        .host()
        .is_some_and(|host| DEV_HOSTS.contains(&host.to_lowercase().as_str()));
    if !matches!(url.scheme().as_str(), "ws" | "wss") || !dev_host {
        return production(true);
    }
    if url.path() == "/" || url.path().is_empty() {
        url.set_path(LIVE_PATH);
    }
    if let Some(id) = login_as.filter(|login| is_channel_id(login)) {
        let query = url.query();
        let mut pairs: Vec<(String, String)> = form_urlencoded::parse(query.as_bytes())
            .filter(|(key, _)| key != "as")
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        let at = form_urlencoded::parse(query.as_bytes())
            .position(|(key, _)| key == "as")
            .unwrap_or(pairs.len());
        pairs.insert(at.min(pairs.len()), ("as".to_owned(), id.to_owned()));
        url.set_query(
            &form_urlencoded::Serializer::new(String::new())
                .extend_pairs(pairs)
                .finish(),
        );
    }
    SocketUrl {
        url: url.href(),
        dev: true,
        ignored: false,
    }
}

/// The first `n` UTF-16 code units, as String.prototype.slice(0, n) (a pair is never split here).
fn utf16_prefix(text: &str, length: usize) -> &str {
    let mut units = 0;
    for (at, c) in text.char_indices() {
        units += c.len_utf16();
        if units > length {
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
    let info = summary.and_then(|summary| field(summary, "info"))?;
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

fn up_next_hash(announcement: &Json) -> Option<String> {
    let hash = field(announcement, "hash")?.to_js_string();
    Some(utf16_prefix(&hash, HASH_LENGTH).to_lowercase())
}

/// The prefetch key of an upNext's map (PROTOCOL 1.7).
pub fn up_next_key(announcement: Option<&Json>) -> Option<String> {
    let announcement = announcement?;
    let hash = up_next_hash(announcement)?;
    Some(format!(
        "{hash}|{}|{}",
        text_or(announcement, "mode", "Standard"),
        text_or(announcement, "difficulty", "")
    ))
}

/// PROTOCOL 1.7: the same hash, mode and difficulty; an upNext without a difficulty matches any of the map's.
pub fn up_next_matches(announcement: Option<&Json>, summary: Option<&Json>) -> bool {
    let (Some(announcement), Some(recording)) = (announcement, recording_map(summary)) else {
        return false;
    };
    let Some(hash) = up_next_hash(announcement) else {
        return false;
    };
    if hash != utf16_prefix(&recording.hash, HASH_LENGTH)
        || text_or(announcement, "mode", "Standard") != recording.mode
    {
        return false;
    }
    field(announcement, "difficulty")
        .is_none_or(|difficulty| difficulty.to_js_string() == recording.difficulty)
}

/// `starts_at` / `now`: server ms.
pub fn countdown_text(starts_at: Option<f64>, now: f64) -> String {
    let Some(starts_at) = starts_at.filter(|seconds| seconds.is_finite()) else {
        return String::new();
    };
    let seconds = ((starts_at - now) / 1000.0).ceil();
    if seconds <= 0.0 {
        return "Starting…".to_owned();
    }
    format!(
        "in {}:{:0>2}",
        js_number((seconds / 60.0).floor()),
        js_number(seconds % 60.0)
    )
}
