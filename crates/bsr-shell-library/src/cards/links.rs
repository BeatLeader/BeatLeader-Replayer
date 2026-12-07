//! The cards' links and the replay's map version.

use bsr_shell_core::json::Json;

use crate::js::{defined_text, truthy_text};
use crate::playlist::website_url;

pub fn leaderboard_url(host: &str, leaderboard_id: &str) -> String {
    format!("{}/leaderboard/global/{leaderboard_id}", website_url(host))
}

pub fn beatsaver_url(key: &str) -> String {
    format!("https://beatsaver.com/maps/{key}")
}

/// The profile's alias, else its id.
pub fn player_url(host: &str, player: &Json) -> String {
    let id = truthy_text(player.get("alias")).unwrap_or_else(|| defined_text(player.get("id")));
    format!("{}/u/{id}", website_url(host))
}

/// A BSOR header's map hash: lowercase, without SongCore's custom_level_ prefix, 40 characters.
pub fn replay_hash(hash: &str) -> String {
    hash.to_lowercase()
        .replacen("custom_level_", "", 1)
        .chars()
        .take(40)
        .collect()
}

/// A BeatSaver zip whose URL lacks the replay's hash is another version of the map.
pub fn outdated(zip_url: Option<&str>, hash: &str) -> bool {
    zip_url.is_some_and(|zip| {
        zip.contains("beatsaver") && !hash.is_empty() && !zip.to_lowercase().contains(hash)
    })
}
