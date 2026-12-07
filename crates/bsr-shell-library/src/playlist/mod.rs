//! Map and replay playlists, on BeatLeader and in files: the boards a map plays, edits, the picker, the vote.

mod boards;
mod bplist;
pub mod edit;
pub mod picker;
pub mod vote;

use std::str::FromStr;

use bsr_shell_core::number::js_number;
use bsr_shell_core::query::Params;
use bsr_shell_core::sources::encode_component;

pub use boards::{
    difficulty_badge, hardest_board, mode_boards, pick_score, play_order, Board, DifficultyMode,
    ScorePick, UnknownScorePick,
};
pub use bplist::{read_bplist, read_bplist_with, write_bplist, Bplist, MapItem, ReplayItem};

use edit::is_guid;

pub(crate) const DEFAULT_CHARACTERISTIC: &str = "Standard";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayType {
    Score,
    Attempt,
}

impl ReplayType {
    const ALL: [ReplayType; 2] = [ReplayType::Score, ReplayType::Attempt];

    pub fn as_str(self) -> &'static str {
        match self {
            ReplayType::Score => "score",
            ReplayType::Attempt => "attempt",
        }
    }

    fn from_name(name: &str) -> Option<ReplayType> {
        name.to_lowercase().parse().ok()
    }
}

#[derive(Debug)]
pub struct UnknownReplayType;

impl FromStr for ReplayType {
    type Err = UnknownReplayType;

    fn from_str(name: &str) -> Result<ReplayType, UnknownReplayType> {
        ReplayType::ALL
            .into_iter()
            .find(|replay_type| replay_type.as_str() == name)
            .ok_or(UnknownReplayType)
    }
}

/// BeatLeader's website for the page's host: its playlist and player pages, the default playlist cover.
pub fn website_url(site_host: &str) -> &'static str {
    if site_host.contains("beatleader.net") {
        "https://beatleader.net"
    } else if site_host.contains("beatleader.com") {
        "https://beatleader.com"
    } else {
        "https://beatleader.xyz"
    }
}

/// The playlist's API path by the id or guid it was opened by.
pub fn read_path(playlist: &str) -> String {
    let id = encode_component(&playlist.to_lowercase());
    if is_guid(playlist) {
        format!("/v2/playlist/guid/{id}")
    } else {
        format!("/v2/playlist/{id}")
    }
}

/// /scores: a batch of a map playlist's items, each with its entries.
pub fn scores_path(playlist: &str, item_ids: &[f64], pick: &str, mode: DifficultyMode) -> String {
    let ids: Vec<String> = item_ids.iter().map(|id| js_number(*id)).collect();
    let query = Params(vec![
        ("itemIds".into(), ids.join(",")),
        ("pick".into(), pick.into()),
        (
            "allDifficulties".into(),
            (mode == DifficultyMode::All).to_string(),
        ),
    ]);
    format!("{}/scores?{}", read_path(playlist), query.to_query())
}

/// Opening the playlist failed with `status`.
pub fn open_error(status: Option<u16>, guid: bool) -> &'static str {
    match status {
        Some(401) => "This playlist is private. If it was shared with you, log in on BeatLeader.",
        Some(404) if guid => "This link was turned off or replaced.",
        Some(404) => "Playlist not found.",
        _ => "Couldn't load the playlist.",
    }
}

/// A step that could not load a map's scores; "My score" asked for while logged out is a 400.
pub fn scores_failed_message(status: Option<u16>, pick: &str) -> &'static str {
    if status == Some(400) && pick == ScorePick::Player.as_str() {
        "Log in on BeatLeader to watch your own scores."
    } else {
        "Couldn't load the scores for this map."
    }
}
