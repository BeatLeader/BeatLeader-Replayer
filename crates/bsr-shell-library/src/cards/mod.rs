//! What the bar's chips and cards, the document title and the media session say about a replay or a map preview.

mod badges;
mod format;
mod links;
mod map_stats;
mod player;
mod tables;
mod title;

use bsr_shell_core::json::Json;

pub use badges::{Badge, BadgeClass};
pub use format::{default_jump_distance, fixed, grouped_value, thousands};
pub use links::{beatsaver_url, leaderboard_url, outdated, player_url, replay_hash};
pub use map_stats::{StatIcon, StatLine, StatPart};
pub use player::{PlayerLine, PlayerStat, StatClass};
pub use tables::{difficulty, MapType, DIFFICULTIES};
pub use title::{difficulty_text, page_title, PageTitle, Song};

use crate::js::{defined_text, truthy_text};

/// What the chips and cards are made from: a BeatLeader score, else the replay's header (+ BeatLeader /player and
/// BeatSaver), the map's info.dat; JSON as the APIs and the player give it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Facts<'a> {
    /// The BeatLeader score.
    pub score: Option<&'a Json>,
    /// The replay player's BeatLeader profile.
    pub player: Option<&'a Json>,
    /// The BSOR header.
    pub replay: Option<&'a Json>,
    /// The map's info.dat as the session reads it.
    pub session: Option<&'a Json>,
    /// The leaderboard's song BPM and its difficultyStatistics (`bpm`, `stats`).
    pub board: Option<&'a Json>,
    pub difficulty: Option<&'a str>,
    pub mode: Option<&'a str>,
    /// The difficulty's label (info.dat).
    pub label: Option<&'a str>,
    /// The modifiers shown ("FS,NF").
    pub modifiers: &'a str,
    /// A BeatSaver zip of another version than the replay's.
    pub outdated: bool,
}

impl<'a> Facts<'a> {
    /// The score's difficulty (the website's statistics), when there is one.
    fn score_difficulty(&self) -> Option<&'a Json> {
        self.score
            .and_then(|score| score.get("difficulty"))
            .filter(|difficulty| difficulty.truthy())
    }

    /// The player shown: the profile, else the replay's name and id.
    pub fn shown_player(&self) -> Option<(String, String)> {
        if let Some(player) = self.player {
            return Some((
                defined_text(player.get("name")),
                defined_text(player.get("id")),
            ));
        }
        let replay = self.replay?;
        let name = truthy_text(replay.get("playerName"))?;
        Some((
            name,
            truthy_text(replay.get("playerId")).unwrap_or_default(),
        ))
    }

    /// The difficulty's badge name: a known difficulty's, else the difficulty itself.
    pub fn difficulty_badge(&self) -> String {
        let name = self.difficulty.unwrap_or("");
        difficulty(name).map_or_else(|| name.to_owned(), |known| known.0.to_owned())
    }
}
