use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};

use crate::query::DIFFICULTIES;

pub fn api_url(site_host: &str) -> &'static str {
    if site_host.contains("beatleader.net") {
        "https://api.beatleader.net"
    } else if site_host.contains("beatleader.xyz") {
        "https://api.beatleader.xyz"
    } else {
        "https://api.beatleader.com"
    }
}

pub fn replace_cdn_url(url: &str, site_host: &str) -> String {
    if site_host.contains("beatleader.net") {
        url.replacen("beatleader.xyz", "beatleader.net", 1)
    } else if site_host.contains("beatleader.com") {
        url.replacen("beatleader.xyz", "beatleader.com", 1)
    } else {
        url.to_owned()
    }
}

pub fn normalize_link(file: &str, api: &str) -> String {
    let file = file.replacen(
        "https://cdn.discordapp.com/attachments/",
        "https://discord.beatleader.pro/",
        1,
    );
    let file = file.replacen("https://api.beatleader.com", api, 1);
    let file = file.replacen("https://api.beatleader.xyz", api, 1);
    file.replacen("https://api.beatleader.net", api, 1)
}

const DATA_CDN: &str = "https://cdn.envs.beatleader.com/";

pub fn data_url(name: &str) -> String {
    format!("{DATA_CDN}{name}")
}

/// Vivify's Config.BundleRepository: `<crc>` answers JSON {downloadUrl}.
const VIVIFY_REPOSITORY: &str = "https://repo.totalbs.dev/api/v1/bundles/";
const VIVIFY_MIRROR: &str = "https://cdn.maps.beatleader.com/vivify/";
pub const VIVIFY_WINDOWS: &str = "bundleWindows2021.vivify";
pub const VIVIFY_ANDROID: &str = "bundleAndroid2021.vivify";

pub fn vivify_mirror_bundle(crc: u32) -> String {
    format!("{VIVIFY_MIRROR}{crc}.vivify")
}

pub fn vivify_repository_info(crc: u32) -> String {
    format!("{VIVIFY_REPOSITORY}{crc}")
}

pub fn score_url(api: &str, score_id: &str) -> String {
    format!("{api}/score/{score_id}?fallbackToRedirect=true")
}

/// The logged-in viewer's watch of a score.
pub fn watched_url(api: &str, score_id: &str) -> String {
    format!("{api}/watched/{score_id}")
}

pub fn player_score_url(
    api: &str,
    context: &str,
    player_id: &str,
    hash: &str,
    difficulty: &str,
    mode: &str,
) -> String {
    let path = [context, player_id, hash, difficulty, mode]
        .map(encode_component)
        .join("/");
    format!("{api}/score/{path}")
}

pub fn map_by_hash_url(api: &str, hash: &str) -> String {
    format!("{api}/map/hash/{hash}")
}

pub fn leaderboard_url(api: &str, id: &str, page: u32, count: u32) -> String {
    format!(
        "{api}/leaderboard/{}?page={page}&count={count}",
        encode_component(id)
    )
}

pub fn leaderboard_by_map_url(api: &str, hash: &str, difficulty: &str, mode: &str) -> String {
    format!("{api}/leaderboard/{hash}/{difficulty}/{mode}")
}

pub fn beatsaver_by_id(key: &str) -> String {
    format!(
        "https://api.beatsaver.com/maps/id/{}",
        encode_component(key)
    )
}

pub fn beatsaver_by_hash(hash: &str) -> String {
    format!("https://api.beatsaver.com/maps/hash/{hash}")
}

pub fn beatsaver_zips(hash40: &str) -> [String; 2] {
    ["r2cdn", "cdn"].map(|host| format!("https://{host}.beatsaver.com/{hash40}.zip"))
}

/// `current`: BeatSaver's newest version as (hash, downloadURL).
pub fn zip_fallbacks(hash40: &str, current: Option<(&str, &str)>) -> Vec<String> {
    let mut list: Vec<String> = beatsaver_zips(hash40).into();
    if let Some((hash, url)) = current {
        if hash.eq_ignore_ascii_case(hash40) {
            list.insert(0, url.to_owned());
        } else {
            list.push(url.to_owned());
        }
    }
    list
}

pub fn songs_cdn_zip(hash: &str) -> String {
    format!("https://cdn.songs.beatleader.xyz/{hash}.zip")
}

pub fn normalize_hash(hash: &str) -> String {
    hash.to_lowercase().replacen("custom_level_", "", 1)
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplayLayout {
    pub frames_at: u64,
    pub frames_end: u64,
    pub custom_data_at: Option<u64>,
}

/// The frames end one byte before the notes' section type; custom data starts one byte past its type.
pub fn layout_from_offsets(
    frames: u64,
    notes: u64,
    custom_data: Option<u64>,
) -> Option<ReplayLayout> {
    if frames == 0 || notes <= frames {
        return None;
    }
    let custom_data_at = custom_data.filter(|&at| at > notes).map(|at| at - 1);
    Some(ReplayLayout {
        frames_at: frames,
        frames_end: notes - 1,
        custom_data_at,
    })
}

pub const REPLAY_HEAD_SIZE: u64 = 8192;
pub const FRAME_SIZE: u64 = 92;
pub const READY_AHEAD: f64 = 5.0;

const MIRROR_CHARACTERISTICS: [&str; 8] = [
    "Standard",
    "OneSaber",
    "NoArrows",
    "90Degree",
    "360Degree",
    "Lightshow",
    "Lawless",
    "Legacy",
];
const CHIRALITY_MODES: [&str; 4] = [
    "VerticalStandard",
    "HorizontalStandard",
    "InverseStandard",
    "InvertedStandard",
];

fn mirror_name(names: &[&str], name: &str) -> String {
    names
        .iter()
        .find(|known| known.eq_ignore_ascii_case(name))
        .map_or(name, |known| *known)
        .to_owned()
}

pub fn map_folder_difficulty_path(mode: &str, difficulty: &str) -> String {
    let characteristic = if CHIRALITY_MODES.contains(&mode) {
        "Standard"
    } else {
        mode
    };
    format!(
        "{}/{}.dat",
        mirror_name(&MIRROR_CHARACTERISTICS, characteristic),
        mirror_name(&DIFFICULTIES, difficulty)
    )
}

pub const MIRROR_SONG: &str = "song";

const URI_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// JS encodeURIComponent.
pub fn encode_component(text: &str) -> String {
    utf8_percent_encode(text, URI_COMPONENT).to_string()
}
