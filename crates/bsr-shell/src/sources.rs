//! The hosts and URL forms the page fetches from (web/net.js, loader.js), as data; nothing here does network.
//! Natively there is no dev proxy (no CORS): every URL goes to its host.

/// beatleader.net / .xyz sites have their own APIs, everything else api.beatleader.com.
pub fn api_url(site_host: &str) -> &'static str {
    if site_host.contains("beatleader.net") {
        "https://api.beatleader.net"
    } else if site_host.contains("beatleader.xyz") {
        "https://api.beatleader.xyz"
    } else {
        "https://api.beatleader.com"
    }
}

/// A beatleader.xyz CDN URL on the site's domain (.net / .com; others unchanged).
pub fn replace_cdn_url(url: &str, site_host: &str) -> String {
    if site_host.contains("beatleader.net") {
        url.replacen("beatleader.xyz", "beatleader.net", 1)
    } else if site_host.contains("beatleader.com") {
        url.replacen("beatleader.xyz", "beatleader.com", 1)
    } else {
        url.to_owned()
    }
}

/// Discord attachments through BeatLeader's mirror, API links to `api`.
pub fn normalize_link(file: &str, api: &str) -> String {
    let file = file.replacen("https://cdn.discordapp.com/attachments/", "https://discord.beatleader.pro/", 1);
    let file = file.replacen("https://api.beatleader.com", api, 1);
    let file = file.replacen("https://api.beatleader.xyz", api, 1);
    file.replacen("https://api.beatleader.net", api, 1)
}

/// The game-derived data's CDN: every content-hashed name of web/data.js at its root.
pub const DATA_CDN: &str = "https://cdn.envs.beatleader.com/";

pub fn data_url(name: &str) -> String {
    format!("{DATA_CDN}{name}")
}

/// Vivify's Config.BundleRepository: GET `<repository><crc>` -> JSON {downloadUrl}.
pub const VIVIFY_REPOSITORY: &str = "https://repo.totalbs.dev/api/v1/bundles/";
/// BeatLeader's copies of the repository bundles a map's zip lacks (ACAO *, a miss is a 404).
pub const VIVIFY_MIRROR: &str = "https://cdn.maps.beatleader.com/vivify/";
pub const VIVIFY_WINDOWS: &str = "bundleWindows2021.vivify";
pub const VIVIFY_ANDROID: &str = "bundleAndroid2021.vivify";

/// By the Info.dat CRC (decimal, unpadded).
pub fn vivify_mirror_bundle(crc: u32) -> String {
    format!("{VIVIFY_MIRROR}{crc}.vivify")
}

/// Asked only when the mirror holds none of the map's bundles.
pub fn vivify_repository_info(crc: u32) -> String {
    format!("{VIVIFY_REPOSITORY}{crc}")
}

/// The score with its map folder, played difficulty, replay URL and offsets.
pub fn score_url(api: &str, score_id: &str) -> String {
    format!("{api}/score/{score_id}?fallbackToRedirect=true")
}

/// The old player's ?id= / ?hash= + playerID.
pub fn player_score_url(api: &str, context: &str, player_id: &str, hash: &str, difficulty: &str, mode: &str) -> String {
    let path: Vec<String> = [context, player_id, hash, difficulty, mode].iter().map(|p| encode_component(p)).collect();
    format!("{api}/score/{}", path.join("/"))
}

/// -> mapFolderUrl.
pub fn map_by_hash_url(api: &str, hash: &str) -> String {
    format!("{api}/map/hash/{hash}")
}

pub fn leaderboard_url(api: &str, id: &str, page: u32, count: u32) -> String {
    format!("{api}/leaderboard/{}?page={page}&count={count}", encode_component(id))
}

pub fn leaderboard_by_map_url(api: &str, hash: &str, difficulty: &str, mode: &str) -> String {
    format!("{api}/leaderboard/{hash}/{difficulty}/{mode}")
}

pub fn beatsaver_by_id(key: &str) -> String {
    format!("https://api.beatsaver.com/maps/id/{}", encode_component(key))
}

pub fn beatsaver_by_hash(hash: &str) -> String {
    format!("https://api.beatsaver.com/maps/hash/{hash}")
}

/// A 40-character hash's zips: r2cdn first, then cdn.
pub fn beatsaver_zips(hash40: &str) -> [String; 2] {
    ["r2cdn", "cdn"].map(|p| format!("https://{p}.beatsaver.com/{hash40}.zip"))
}

/// In loader.js's order: BeatSaver's newest version's downloadURL (`current`: (hash, url)) goes first when it is this
/// hash, else last.
pub fn zip_fallbacks(hash40: &str, current: Option<(&str, &str)>) -> Vec<String> {
    let mut list: Vec<String> = beatsaver_zips(hash40).into();
    if let Some((h, url)) = current {
        if h.eq_ignore_ascii_case(hash40) {
            list.insert(0, url.to_owned());
        } else {
            list.push(url.to_owned());
        }
    }
    list
}

/// A non-40 hash (BeatLeader's OST / DLC ids): BeatLeader's song CDN.
pub fn songs_cdn_zip(hash: &str) -> String {
    format!("https://cdn.songs.beatleader.xyz/{hash}.zip")
}

/// Lower case without the custom_level_ prefix.
pub fn normalize_hash(hash: &str) -> String {
    hash.to_lowercase().replacen("custom_level_", "", 1)
}

/// BeatLeader's difficulty ids.
pub fn difficulty_from_id(id: u32) -> Option<&'static str> {
    match id {
        1 => Some("Easy"),
        3 => Some("Normal"),
        5 => Some("Hard"),
        7 => Some("Expert"),
        9 => Some("ExpertPlus"),
        _ => None,
    }
}

/// Byte offsets in the replay file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplayLayout {
    pub frames_at: u64,
    pub frames_end: u64,
    pub custom_data_at: Option<u64>,
}

/// From the score's section offsets: frames at the frame count, the frames' end one byte before the notes' section
/// type, the custom data one byte past its section type.
pub fn layout_from_offsets(frames: u64, notes: u64, custom_data: Option<u64>) -> Option<ReplayLayout> {
    if frames == 0 || notes <= frames {
        return None;
    }
    Some(ReplayLayout { frames_at: frames, frames_end: notes - 1, custom_data_at: custom_data.filter(|&c| c > notes).map(|c| c - 1) })
}

/// The replay's first request when the score gave no offsets.
pub const REPLAY_HEAD_SIZE: u64 = 8192;
/// One BSOR frame record (the tail is requested one frame early: the last frame's time is the replay's end).
pub const FRAME_SIZE: u64 = 92;
/// Seconds of frames past the start before a streamed replay is ready.
pub const READY_AHEAD: f64 = 5.0;

/// BeatLeader's map folder mirror's names.
pub const MIRROR_CHARACTERISTICS: [&str; 8] = ["Standard", "OneSaber", "NoArrows", "90Degree", "360Degree", "Lightshow", "Lawless", "Legacy"];
pub const MIRROR_DIFFICULTIES: [&str; 5] = ["Easy", "Normal", "Hard", "Expert", "ExpertPlus"];
const CHIRALITY_MODES: [&str; 4] = ["VerticalStandard", "HorizontalStandard", "InverseStandard", "InvertedStandard"];

fn mirror_name(names: &[&str], name: &str) -> String {
    names.iter().find(|n| n.eq_ignore_ascii_case(name)).map_or_else(|| name.to_owned(), |n| (*n).to_owned())
}

/// The played difficulty's file in the mirrored folder, requested before the info is in; the chirality modes play
/// Standard's file.
pub fn map_folder_difficulty_path(mode: &str, difficulty: &str) -> String {
    let characteristic = if CHIRALITY_MODES.contains(&mode) { "Standard" } else { mode };
    format!("{}/{}.dat", mirror_name(&MIRROR_CHARACTERISTICS, characteristic), mirror_name(&MIRROR_DIFFICULTIES, difficulty))
}

/// The mirrored folder's song; the `song-aac` copy is the page's for Safari.
pub const MIRROR_SONG: &str = "song";

/// JS encodeURIComponent.
pub fn encode_component(s: &str) -> String {
    const KEEP: &[u8] = b"-_.!~*'()";
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || KEEP.contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
