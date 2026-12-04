//! web/playlist.js's pure part: .bplist / .bsorlist files (a BeatLeader playlist by its syncURL, else a local list of
//! maps or replays), the score a local playlist plays from a leaderboard, and the app's own playlists as .bplist files.

use bsr_shell_core::json::{obj_set, Json};

#[derive(Clone, Debug, PartialEq)]
pub struct MapItem {
    /// 1-based, in the file's order of the songs that have a hash.
    pub id: usize,
    pub hash: String,
    pub key: Option<String>,
    pub song_name: String,
    pub level_author_name: String,
    /// (name, characteristic) pairs.
    pub difficulties: Vec<(String, String)>,
    /// The app's own entries: a score added with the map.
    pub score_id: Option<String>,
}

/// A .bsorlist item, as the API's /replays item.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplayItem {
    /// 1-based, in the file's order of the items kept.
    pub id: usize,
    /// "score" | "attempt".
    pub replay_type: String,
    /// JS Number(): a float for ids past 2^53.
    pub replay_id: f64,
    /// A score's id as JS prints the number.
    pub score_id: Option<String>,
    /// The https URL; attempts play by it (they have no score page).
    pub replay: Option<String>,
    /// The server wrote only its type and id (deleted, or private to the exporter), or an attempt without its URL.
    pub hidden: bool,
    pub description: Option<String>,
    /// (player id, name)
    pub player: Option<(Option<String>, String)>,
    pub leaderboard_id: Option<String>,
    pub song_name: String,
    pub mapper: String,
    pub hash: Option<String>,
    pub cover_image: Option<String>,
    /// The server writes it with a lower-case first letter: capitalised back.
    pub difficulty: String,
    pub mode: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Bplist {
    /// A BeatLeader playlist's id.
    Remote(String),
    Local { title: String, author: String, description: String, cover: String, items: Vec<MapItem> },
    /// A .bsorlist (beatleader-server's replay playlist export) without a BeatLeader sync.
    Replays { title: String, author: String, description: String, cover: String, items: Vec<ReplayItem> },
}

fn s(v: Option<&Json>) -> String {
    v.filter(|x| x.truthy()).map_or_else(String::new, Json::to_js_string)
}

/// JS `text.slice(0, n)` in UTF-16 units; a pair cut in two is left out whole.
fn js_slice(text: &str, n: usize) -> String {
    let mut units = 0;
    text.chars().take_while(|c| {
        units += c.len_utf16();
        units <= n
    }).collect()
}

/// None where the server's ParsePlaylist skips it: not an object, a non-integer id, a replayType other than score /
/// attempt (any case).
fn bsorlist_item(r: &Json, row_id: usize) -> Option<ReplayItem> {
    if !matches!(r, Json::Obj(_)) {
        return None;
    }
    let id_text = match r.get("id") {
        None | Some(Json::Null) => String::new(),
        Some(v) => v.to_js_string().trim().to_owned(),
    };
    let replay_type = r.get("replayType").filter(|v| v.truthy()).map_or_else(String::new, Json::to_js_string).to_lowercase();
    let digits = id_text.strip_prefix(['+', '-']).unwrap_or(&id_text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) || (replay_type != "score" && replay_type != "attempt") {
        return None;
    }
    let replay_id = bsr_shell_core::json::js_parse_float(&id_text);
    let replay = r.get("replayUrl").and_then(Json::as_str).map(str::trim).filter(|u| u.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://"))).map(str::to_owned);
    let truthy = |k: &str| r.get(k).is_some_and(Json::truthy);
    let detailed = truthy("replayUrl") || truthy("playerId") || truthy("leaderboardId") || truthy("hash");
    let description = r.get("description").and_then(Json::as_str).filter(|d| !d.trim().is_empty()).map(|d| js_slice(d, 500));
    let difficulty = r.get("difficulty").and_then(Json::as_str).filter(|d| !d.is_empty()).map_or_else(String::new, |d| {
        let mut c = d.chars();
        c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
    });
    let hash = r.get("hash").and_then(Json::as_str).filter(|h| h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit())).map(str::to_lowercase);
    let player = truthy("playerName").then(|| (r.get("playerId").filter(|v| v.truthy()).map(Json::to_js_string), r.get("playerName").map(Json::to_js_string).unwrap_or_default()));
    let song_name = if truthy("songName") { s(r.get("songName")) } else { hash.clone().unwrap_or_else(|| "Unknown map".into()) };
    let hidden = !detailed || (replay_type == "attempt" && replay.is_none());
    let score_id = (replay_type == "score").then(|| bsr_shell_core::json::js_number(replay_id));
    Some(ReplayItem {
        id: row_id,
        score_id,
        replay_type,
        replay_id,
        hidden,
        replay,
        description,
        player,
        leaderboard_id: r.get("leaderboardId").filter(|v| v.truthy()).map(Json::to_js_string),
        song_name,
        mapper: s(r.get("levelAuthorName")),
        cover_image: hash.as_ref().map(|h| format!("https://cdn.beatsaver.com/{h}.jpg")),
        hash,
        difficulty,
        mode: r.get("characteristic").filter(|v| v.truthy()).map_or_else(|| "Standard".into(), Json::to_js_string),
    })
}

/// The title fallback: the file's name without one of `exts`.
fn title_of(file_name: &str, exts: &[&str]) -> String {
    let f = if file_name.is_empty() { "Playlist" } else { file_name };
    let lower = f.to_lowercase();
    exts.iter().find(|e| lower.ends_with(*e)).map_or_else(|| f.to_owned(), |e| f[..f.len() - e.len()].to_owned())
}

/// Err: the text is not JSON.
pub fn read_bplist(text: &str, file_name: &str) -> Result<Bplist, String> {
    let b = bsr_shell_core::json::parse(text.trim_start_matches('\u{feff}'))?;
    let cd = b.get("customData");
    let sync = cd.and_then(|c| c.get("syncURL").filter(|v| v.truthy()).or_else(|| c.get("syncUrl"))).filter(|v| v.truthy()).map(Json::to_js_string);
    if let Some(id) = sync.filter(|u| u.to_lowercase().contains("beatleader")).and_then(|u| bsr_shell_core::query::parse_playlist_id(&u)) {
        return Ok(Bplist::Remote(id));
    }
    let image = b.get("image").and_then(Json::as_str).unwrap_or("");
    let cover = if image.is_empty() {
        String::new()
    } else if image.starts_with("data:") {
        image.to_owned()
    } else {
        format!("data:image/png;base64,{}", image.strip_prefix("base64,").unwrap_or(image))
    };
    // ParsePlaylist: a file whose `replays` is an array is a replay playlist.
    if let Some(replays) = b.get("replays").and_then(Json::as_array) {
        let mut items = Vec::new();
        for r in replays {
            if let Some(it) = bsorlist_item(r, items.len() + 1) {
                items.push(it);
            }
        }
        let title = b.get("playlistTitle").filter(|t| t.truthy()).map(Json::to_js_string).unwrap_or_else(|| title_of(file_name, &[".bsorlist", ".json"]));
        return Ok(Bplist::Replays { title, author: s(b.get("playlistAuthor")), description: s(b.get("playlistDescription")), cover, items });
    }
    let mut items = Vec::new();
    for song in b.get("songs").and_then(Json::as_array).unwrap_or(&[]) {
        let Some(hash) = song.get("hash").filter(|h| h.truthy()) else { continue };
        let difficulties = song.get("difficulties").and_then(Json::as_array).unwrap_or(&[]).iter().map(|d| (d.get("name").map_or_else(|| "undefined".into(), Json::to_js_string), d.get("characteristic").filter(|c| c.truthy()).map_or_else(|| "Standard".into(), Json::to_js_string))).collect();
        items.push(MapItem {
            id: items.len() + 1,
            hash: hash.to_js_string().to_lowercase(),
            key: song.get("key").filter(|k| k.truthy()).map(Json::to_js_string),
            song_name: s(song.get("songName")),
            level_author_name: s(song.get("levelAuthorName")),
            difficulties,
            score_id: song.get("customData").and_then(|c| c.get("scoreId")).filter(|v| v.truthy()).map(Json::to_js_string),
        });
    }
    let title = b.get("playlistTitle").filter(|t| t.truthy()).map(Json::to_js_string).unwrap_or_else(|| title_of(file_name, &[".bplist", ".json"]));
    Ok(Bplist::Local { title, author: s(b.get("playlistAuthor")), description: s(b.get("playlistDescription")), cover, items })
}

/// 'top': the first score; else the first without modifiers, else the first (as the API's fallback=top).
pub fn pick_score<'a>(scores: &'a [Json], pick: &str) -> Option<&'a Json> {
    if pick == "top" {
        scores.first()
    } else {
        scores.iter().find(|s| !s.get("modifiers").is_some_and(Json::truthy)).or_else(|| scores.first())
    }
}

/// The playlist manager's format; a score added with its map goes in the song's customData.scoreId.
pub fn write_bplist(title: &str, author: &str, description: &str, items: &[MapItem]) -> String {
    let songs = items
        .iter()
        .map(|it| {
            let mut o = vec![("hash".to_owned(), Json::str(&it.hash))];
            if let Some(k) = &it.key {
                o.push(("key".into(), Json::str(k)));
            }
            o.push(("songName".into(), Json::str(&it.song_name)));
            o.push(("levelAuthorName".into(), Json::str(&it.level_author_name)));
            if !it.difficulties.is_empty() {
                o.push(("difficulties".into(), Json::Arr(it.difficulties.iter().map(|(n, c)| Json::Obj(vec![("characteristic".into(), Json::str(c)), ("name".into(), Json::str(n))])).collect())));
            }
            if let Some(id) = &it.score_id {
                let mut cd = Vec::new();
                obj_set(&mut cd, "scoreId", Json::str(id));
                o.push(("customData".into(), Json::Obj(cd)));
            }
            Json::Obj(o)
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
