//! web/query.js: what the start page's fields and the page's URL name, with the same rules and messages.
//! Replays: a score id, a BeatLeader score page, this player's / the old replay player's links, a .bsor link, a
//! playlist. Maps: a BeatSaver key (`3f2a1`, `!bsr 3f2a1`) or map page, a map hash, a zip link, a leaderboard page.

use crate::json::Json;
use url::Url;

pub const DIFFICULTIES: [&str; 5] = ["Easy", "Normal", "Hard", "Expert", "ExpertPlus"];

/// Dropped from a pasted link: test and comparison switches, and the stream view (a pasted stream link opens with the
/// controls).
const DROPPED_PARAMS: [&str; 11] = ["overlay", "bench", "benchEnd", "diag", "wasm", "setupSlice", "gameSettings", "t", "gpuLimits", "bundles", "stream"];

/// The viewer's object switches: (?hide= name, settings key (a page value, never saved), Player::set_hidden_objects
/// bit). `walls` are the walls in the grid, `decor` the decorative ones.
pub const OBJECT_KINDS: [(&str, &str, u32); 8] = [
    ("notes", "showNotes", 1),
    ("bombs", "showBombs", 2),
    ("chains", "showChains", 4),
    ("arcs", "showArcs", 8),
    ("walls", "showWalls", 16),
    ("decor", "showDecorWalls", 128),
    ("sabers", "showSabers", 32),
    ("headset", "showHeadset", 64),
];

/// The walls a Zen preview keeps (the setting zenWalls; Player::start_preview_zen's codes): none (the game's Zen),
/// decor (the decorative walls only), all (Chroma's Force Zen Mode Walls).
pub const ZEN_WALLS: [(&str, u32); 3] = [("none", 0), ("decor", 1), ("all", 2)];

/// Unknown: 0, the game's.
pub fn zen_walls_code(value: Option<&str>) -> u32 {
    ZEN_WALLS.iter().find(|(n, _)| Some(*n) == value).map_or(0, |(_, c)| *c)
}

/// What a URL asks of the view beside its load: ?zen=1, ?zenWalls=none|decor|all, ?hide=notes,walls,... (`all`:
/// every kind), ?hud=0|1, ?stream=1 (a capture source: autoplay, loop, no UI). `hide` in OBJECT_KINDS' order; `hud`
/// and `zen_walls` None unless given and valid.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub zen: bool,
    pub zen_walls: Option<&'static str>,
    pub hide: Vec<&'static str>,
    pub hud: Option<bool>,
    pub stream: bool,
}

/// '1', 'true', 'yes', 'on' (trimmed, any case).
fn truthy(v: Option<&str>) -> bool {
    v.is_some_and(|v| ["1", "true", "yes", "on"].contains(&v.trim().to_lowercase().as_str()))
}

pub fn view_of(params: &Params) -> View {
    let names: Vec<String> = params.get("hide").unwrap_or("").split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect();
    let all = names.iter().any(|n| n == "all");
    let hide = OBJECT_KINDS.iter().map(|k| k.0).filter(|n| all || names.iter().any(|x| x == n)).collect();
    let hud = params.get("hud").filter(|h| !h.trim().is_empty()).map(|h| truthy(Some(h)));
    let walls = params.get("zenWalls").unwrap_or("").trim().to_lowercase();
    let zen_walls = ZEN_WALLS.iter().find(|(n, _)| *n == walls).map(|(n, _)| *n);
    View { zen: truthy(params.get("zen")), zen_walls, hide, hud, stream: truthy(params.get("stream")) }
}

/// The settings' page layer for a view (never saved): every object switch, the HUD and Zen walls when named, a
/// stream's autoplay, loop and no side views.
pub fn view_page(view: &View) -> Vec<(String, Json)> {
    let mut page: Vec<(String, Json)> = OBJECT_KINDS.iter().map(|(name, key, _)| ((*key).to_owned(), Json::Bool(!view.hide.contains(name)))).collect();
    if let Some(h) = view.hud {
        page.push(("showHud".into(), Json::Bool(h)));
    }
    if let Some(w) = view.zen_walls {
        page.push(("zenWalls".into(), Json::str(w)));
    }
    if view.stream {
        for (k, v) in [("autoplayOnLoad", true), ("loopReplays", true), ("orthographicBackEnabled", false), ("orthographicRightEnabled", false), ("orthographicTopEnabled", false)] {
            page.push((k.into(), Json::Bool(v)));
        }
    }
    page
}

/// A switch set to false hides its kind.
pub fn hidden_mask(get: &dyn Fn(&str) -> Option<Json>) -> u32 {
    OBJECT_KINDS.iter().filter(|(_, key, _)| get(key) == Some(Json::Bool(false))).fold(0, |m, (_, _, bit)| m | bit)
}

pub fn hidden_names(get: &dyn Fn(&str) -> Option<Json>) -> Vec<&'static str> {
    OBJECT_KINDS.iter().filter(|(_, key, _)| get(key) == Some(Json::Bool(false))).map(|k| k.0).collect()
}

/// URLSearchParams: the decoded pairs in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Params(pub Vec<(String, String)>);

impl Params {
    /// A leading `?` ignored.
    pub fn parse(text: &str) -> Params {
        let text = text.strip_prefix('?').unwrap_or(text);
        Params(url::form_urlencoded::parse(text.as_bytes()).into_owned().collect())
    }

    /// The first value.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn set(&mut self, key: &str, value: &str) {
        match self.0.iter().position(|(k, _)| k == key) {
            Some(i) => {
                self.0[i].1 = value.to_owned();
                let mut seen = false;
                self.0.retain(|(k, _)| k != key || !std::mem::replace(&mut seen, true));
            }
            None => self.0.push((key.to_owned(), value.to_owned())),
        }
    }

    pub fn delete(&mut self, key: &str) {
        self.0.retain(|(k, _)| k != key);
    }

    /// URLSearchParams.toString().
    pub fn to_query(&self) -> String {
        let mut s = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in &self.0 {
            s.append_pair(k, v);
        }
        s.finish()
    }

    /// Trimmed; None when empty.
    fn value(&self, key: &str) -> Option<String> {
        self.get(key).map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned)
    }
}

/// The name as maps write it; case and Expert+ forgiven.
pub fn normalize_difficulty(name: &str) -> Option<&'static str> {
    match name.trim().to_lowercase().as_str() {
        "easy" => Some("Easy"),
        "normal" => Some("Normal"),
        "hard" => Some("Hard"),
        "expert" => Some("Expert"),
        "expertplus" | "expert+" | "e+" => Some("ExpertPlus"),
        _ => None,
    }
}

fn is_hex(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A guid: 32 hex digits, each dash between the 8-4-4-4-12 groups optional (/^[0-9a-f]{8}-?[0-9a-f]{4}-?...$/i).
fn guid(text: &str) -> Option<String> {
    let joined: String = text.chars().filter(|c| *c != '-').collect();
    (joined.len() == 32 && is_hex(&joined) && dash_positions_ok(text)).then(|| joined.to_lowercase())
}

/// Dashes only at the guid's group boundaries (after 8, 12, 16 and 20 digits).
fn dash_positions_ok(text: &str) -> bool {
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

/// An http(s) URL from typed text, the scheme optional before a host-looking start (`beatsaver.com/maps/3f2a1`).
pub fn parse_url(text: &str) -> Option<Url> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let has_scheme = {
        let mut chars = text.chars();
        chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && text.find("://").is_some_and(|i| text[..i].chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)))
    };
    let owned;
    let text = if has_scheme {
        text
    } else {
        if !host_looking(text) {
            return None;
        }
        owned = format!("https://{text}");
        &owned
    };
    let url = Url::parse(text).ok()?;
    matches!(url.scheme(), "http" | "https").then_some(url)
}

/// /^[a-z0-9-]+(\.[a-z0-9-]+)+(:\d+)?(\/|$|\?)/i
fn host_looking(text: &str) -> bool {
    let end = text.find(['/', '?']).unwrap_or(text.len());
    let (host, port) = match text[..end].split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (&text[..end], None),
    };
    let labels: Vec<&str> = host.split('.').collect();
    labels.len() >= 2 && labels.iter().all(|l| !l.is_empty() && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) && port.is_none_or(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

fn host_is(url: &Url, domains: &[&str]) -> bool {
    let host = url.host_str().unwrap_or("").to_lowercase();
    domains.iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

const BEATLEADER: [&str; 4] = ["beatleader.com", "beatleader.xyz", "beatleader.net", "beatleader.pro"];
const BEATSAVER: [&str; 1] = ["beatsaver.com"];

/// From a number, a guid, a BeatLeader playlist page, an API link (/playlist/guid/<guid>, /v2/playlist/<id>) or a
/// replay page link with ?playlist=.
pub fn parse_playlist_id(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.bytes().all(|b| b.is_ascii_digit()) {
        return Some(text.to_owned());
    }
    if let Some(g) = guid(text) {
        return Some(g);
    }
    let url = Url::parse(text).ok()?;
    if let Some((_, v)) = url.query_pairs().find(|(k, _)| k == "playlist") {
        if !v.is_empty() {
            return parse_playlist_id(&v);
        }
    }
    // /\/playlist\/(?:guid\/)?([0-9a-f-]{32,36}|\d+)(?:[/?#]|$)/i over pathname + '/'
    let path = format!("{}/", url.path());
    let lower = path.to_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find("/playlist/") {
        let mut rest = &path[from + i + "/playlist/".len()..];
        if rest.to_lowercase().starts_with("guid/") {
            rest = &rest[5..];
        }
        let id: String = rest.chars().take_while(|c| *c != '/' && *c != '?' && *c != '#').collect();
        let hexish = (32..=36).contains(&id.len()) && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        if hexish || (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())) {
            return parse_playlist_id(&id);
        }
        from += i + 1;
    }
    None
}

/// What a URL query loads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Load {
    Score { score_id: String, playlist: Option<String> },
    Link { link: String, playlist: Option<String> },
    Files { map: String, bsor: String },
    /// The old player's ?id= / ?hash= with playerID.
    PlayerScore { id: Option<String>, hash: Option<String>, player_id: String, difficulty: String, mode: String, context: String },
    /// ?id= / ?hash= / ?mapLink= without a playerID.
    Preview { source: MapSource, difficulty: Option<String>, mode: Option<String> },
    Playlist { playlist: String },
    /// A replay inside the map viewer: the preview's ?id= / ?hash= with a scoreId (map_score_query); never with
    /// playerID or playlist.
    MapScore { score_id: String, source: MapSource, difficulty: Option<String>, mode: Option<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapSource {
    Key(String),
    Hash(String),
    Zip(String),
}

/// None for the empty page.
pub fn load_of(params: &Params) -> Option<Load> {
    let get = |k: &str| params.value(k);
    let (id, hash) = (get("id"), get("hash"));
    let map = hash.as_ref().map(|h| MapSource::Hash(h.to_lowercase())).or_else(|| id.as_ref().map(|k| MapSource::Key(k.to_lowercase())));
    if let (Some(score_id), Some(source)) = (get("scoreId"), map.filter(|_| get("playerID").is_none() && get("playlist").is_none())) {
        return Some(Load::MapScore { score_id, source, difficulty: get("difficulty"), mode: get("mode") });
    }
    if let Some(score_id) = get("scoreId") {
        return Some(Load::Score { score_id, playlist: get("playlist") });
    }
    if let Some(link) = get("link") {
        return Some(Load::Link { link, playlist: get("playlist") });
    }
    if let (Some(map), Some(bsor)) = (get("map"), get("bsor")) {
        return Some(Load::Files { map, bsor });
    }
    if let Some(player_id) = get("playerID").filter(|_| id.is_some() || hash.is_some()) {
        let difficulty = get("difficulty").and_then(|d| normalize_difficulty(&d)).unwrap_or("ExpertPlus").to_owned();
        return Some(Load::PlayerScore { id, hash, player_id, difficulty, mode: get("mode").unwrap_or_else(|| "Standard".into()), context: get("context").unwrap_or_else(|| "general".into()) });
    }
    if id.is_some() || hash.is_some() || get("mapLink").is_some() {
        let source = match (hash, id) {
            (Some(h), _) => MapSource::Hash(h.to_lowercase()),
            (None, Some(k)) => MapSource::Key(k.to_lowercase()),
            (None, None) => MapSource::Zip(get("mapLink").unwrap()),
        };
        return Some(Load::Preview { source, difficulty: get("difficulty"), mode: get("mode") });
    }
    get("playlist").map(|playlist| Load::Playlist { playlist })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayQuery {
    Score { score_id: String },
    Link { link: String },
    Playlist { id: String },
    /// A link to this player or the old one: its parameters as this page's query.
    Page { query: String, load: Load },
}

/// A Replays field entry, or its error message.
pub fn parse_replay_query(text: &str) -> Result<ReplayQuery, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Paste a score id or a link.");
    }
    if text.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(ReplayQuery::Score { score_id: text.to_owned() });
    }
    if let Some(id) = guid(text) {
        return Ok(ReplayQuery::Playlist { id });
    }
    let url = parse_url(text).ok_or("Not a score id or a link.")?;
    let path = url.path();
    if host_is(&url, &BEATLEADER) {
        // /^\/score\/(\d+)\/?$/i
        let lower = path.to_lowercase();
        let trimmed = lower.strip_suffix('/').unwrap_or(&lower);
        if let Some(id) = trimmed.strip_prefix("/score/").filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())) {
            return Ok(ReplayQuery::Score { score_id: id.to_owned() });
        }
        // /^\/playlist\//i, /\/playlist\/(guid\/)?[0-9a-f-]{32,36}/i, /^\/v2\/playlist\/\d+/i
        let guid_path = lower.match_indices("/playlist/").any(|(i, m)| {
            let rest = &lower[i + m.len()..];
            let rest = rest.strip_prefix("guid/").unwrap_or(rest);
            rest.chars().take_while(|c| c.is_ascii_hexdigit() || *c == '-').count() >= 32
        });
        let v2 = lower.strip_prefix("/v2/playlist/").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()));
        if lower.starts_with("/playlist/") || guid_path || v2 {
            if let Some(id) = parse_playlist_id(url.as_str()) {
                return Ok(ReplayQuery::Playlist { id });
            }
        }
    }
    // A replay file by URL: BeatLeader's replay CDN, anything ending in .bsor.
    let lower = path.to_lowercase();
    if lower.ends_with(".bsor") || lower.ends_with(".bsortemp") || url.host_str().unwrap_or("").to_lowercase().starts_with("cdn.replays.beatleader.") {
        return Ok(ReplayQuery::Link { link: url.as_str().to_owned() });
    }
    let params = Params::parse(url.query().unwrap_or(""));
    match load_of(&params) {
        Some(Load::Preview { .. }) => Err("That is a map link: open it in the Maps tab."),
        Some(load) => {
            let mut p = params;
            for k in DROPPED_PARAMS {
                p.delete(k);
            }
            Ok(ReplayQuery::Page { query: p.to_query(), load })
        }
        None => Err("This link names no replay."),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapQuery {
    Key { key: String },
    Hash { hash: String },
    Zip { url: String },
    Leaderboard { id: String },
    /// A preview link of this player: its parameters.
    Page { query: String, load: Load },
}

/// A Maps field entry, or its error message.
pub fn parse_map_query(text: &str) -> Result<MapQuery, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Paste a bsr code, a map page or a zip link.");
    }
    let lower = text.to_lowercase();
    // /^!?bsr\s+([0-9a-f]{1,8})$/i
    let bsr = lower.strip_prefix('!').unwrap_or(&lower);
    if let Some(rest) = bsr.strip_prefix("bsr") {
        let key = rest.trim_start();
        if key.len() < rest.len() && (1..=8).contains(&key.len()) && is_hex(key) {
            return Ok(MapQuery::Key { key: key.to_owned() });
        }
    }
    let hash = lower.strip_prefix("custom_level_").unwrap_or(&lower);
    if hash.len() == 40 && is_hex(hash) {
        return Ok(MapQuery::Hash { hash: hash.to_owned() });
    }
    if (1..=8).contains(&lower.len()) && is_hex(&lower) {
        return Ok(MapQuery::Key { key: lower });
    }
    let url = parse_url(text).ok_or("Not a bsr code, a map hash or a link.")?;
    let path = url.path();
    let path_lower = path.to_lowercase();
    if host_is(&url, &BEATSAVER) && !path_lower.ends_with(".zip") {
        // /^\/(?:maps|beatmap)\/([0-9a-f]{1,8})(?:[/?#]|$)/i over pathname + '/'
        for prefix in ["/maps/", "/beatmap/"] {
            if let Some(rest) = path_lower.strip_prefix(prefix) {
                let key = rest.split('/').next().unwrap_or("");
                if (1..=8).contains(&key.len()) && is_hex(key) {
                    return Ok(MapQuery::Key { key: key.to_owned() });
                }
            }
        }
        return Err("A BeatSaver link to a map page (beatsaver.com/maps/<key>) is needed.");
    }
    if host_is(&url, &BEATLEADER) {
        // /^\/leaderboard\/(?:approval\/)?[a-z]+\/([0-9a-z]+)(?:[/?#]|$)/i
        // A parsed URL's path is ASCII: the lowercase copy has the same byte offsets.
        let mut at = "/leaderboard/".len();
        if path_lower.starts_with("/leaderboard/") {
            if path_lower[at..].starts_with("approval/") {
                at += "approval/".len();
            }
            let mut parts = path[at..].split('/');
            let (kind, id) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            if !kind.is_empty() && kind.bytes().all(|b| b.is_ascii_alphabetic()) && !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()) {
                // The JS keeps the id's case.
                return Ok(MapQuery::Leaderboard { id: id.to_owned() });
            }
        }
    }
    if path_lower.ends_with(".zip") {
        return Ok(MapQuery::Zip { url: url.as_str().to_owned() });
    }
    let params = Params::parse(url.query().unwrap_or(""));
    match load_of(&params) {
        Some(load @ Load::Preview { .. }) => {
            let mut p = Params::default();
            for k in ["id", "hash", "mapLink", "difficulty", "mode"] {
                if let Some(v) = params.get(k).filter(|v| !v.is_empty()) {
                    p.set(k, v);
                }
            }
            Ok(MapQuery::Page { query: p.to_query(), load })
        }
        Some(_) => Err("That is a replay link: open it in the Replays tab."),
        None => Err("This link names no map."),
    }
}

/// ?id= / ?hash= / ?mapLink= (only `with_zip`), then difficulty and mode when given.
fn preview_params(source: &MapSource, difficulty: Option<&str>, mode: Option<&str>, with_zip: bool) -> Params {
    let mut p = Params::default();
    match source {
        MapSource::Key(k) => p.set("id", k),
        MapSource::Hash(h) => p.set("hash", h),
        MapSource::Zip(z) if with_zip => p.set("mapLink", z),
        MapSource::Zip(_) => {}
    }
    if let Some(d) = difficulty.filter(|d| !d.is_empty()) {
        p.set("difficulty", d);
    }
    if let Some(m) = mode.filter(|m| !m.is_empty()) {
        p.set("mode", m);
    }
    p
}

/// The page's query for a map preview.
pub fn preview_query(source: &MapSource, difficulty: Option<&str>, mode: Option<&str>) -> String {
    preview_params(source, difficulty, mode, true).to_query()
}

/// A replay inside the map viewer: the preview's query (a zip has no leaderboard, so no map at all) with the score
/// after it; load_of reads it back as Load::MapScore.
pub fn map_score_query(source: &MapSource, difficulty: Option<&str>, mode: Option<&str>, score_id: &str) -> String {
    let p = preview_params(source, difficulty, mode, false);
    let mut s = Params::default();
    s.set("scoreId", score_id);
    format!("{}&{}", p.to_query(), s.to_query())
}

/// One characteristic's difficulties (from Player.map_difficulties or BeatSaver's version diffs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DifficultySet {
    pub characteristic: String,
    pub difficulties: Vec<Difficulty>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difficulty {
    pub difficulty: String,
    pub rank: i32,
    pub label: Option<String>,
}

/// The preview's played difficulty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub characteristic: String,
    pub difficulty: String,
    pub requested: bool,
}

/// The requested difficulty when the map has it (names compared case-insensitively, Expert+ forgiven), else the
/// hardest difficulty of Standard, else of the first characteristic; None without a difficulty at all.
pub fn pick_difficulty(sets: &[DifficultySet], mode: Option<&str>, difficulty: Option<&str>) -> Option<Pick> {
    let usable: Vec<&DifficultySet> = sets.iter().filter(|s| !s.difficulties.is_empty()).collect();
    if usable.is_empty() {
        return None;
    }
    if let (Some(mode), Some(want)) = (mode, difficulty.and_then(normalize_difficulty)) {
        if let Some(set) = usable.iter().find(|s| s.characteristic.eq_ignore_ascii_case(mode)) {
            if let Some(d) = set.difficulties.iter().find(|d| normalize_difficulty(&d.difficulty) == Some(want)) {
                return Some(Pick { characteristic: set.characteristic.clone(), difficulty: d.difficulty.clone(), requested: true });
            }
        }
    }
    let set = usable.iter().find(|s| s.characteristic.eq_ignore_ascii_case("standard")).unwrap_or(&usable[0]);
    let order = |d: &Difficulty| d.rank.max(0) * 10 + normalize_difficulty(&d.difficulty).and_then(|n| DIFFICULTIES.iter().position(|x| *x == n)).map_or(-1, |i| i as i32);
    // The page's reduce keeps the later one on ties.
    let hardest = set.difficulties.iter().fold(&set.difficulties[0], |a, b| if order(b) >= order(a) { b } else { a });
    Some(Pick { characteristic: set.characteristic.clone(), difficulty: hardest.difficulty.clone(), requested: false })
}

/// Ranks from the difficulty order.
pub fn sets_from_beatsaver(diffs: &[(String, String, Option<String>)]) -> Vec<DifficultySet> {
    let mut sets: Vec<DifficultySet> = Vec::new();
    for (characteristic, difficulty, label) in diffs {
        let rank = 2 * normalize_difficulty(difficulty).and_then(|n| DIFFICULTIES.iter().position(|x| *x == n)).map_or(-1, |i| i as i32) + 1;
        let d = Difficulty { difficulty: difficulty.clone(), rank, label: label.clone() };
        match sets.iter_mut().find(|s| &s.characteristic == characteristic) {
            Some(s) => s.difficulties.push(d),
            None => sets.push(DifficultySet { characteristic: characteristic.clone(), difficulties: vec![d] }),
        }
    }
    sets
}
