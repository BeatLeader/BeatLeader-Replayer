//! A map's leaderboards and the ones a map playlist plays: which difficulties, which score.

use std::cmp::Ordering;
use std::str::FromStr;

use bsr_shell_core::json::Json;

use super::DEFAULT_CHARACTERISTIC;
use crate::js::text_or_empty;

/// playlistPick: which score of a map's board plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScorePick {
    #[default]
    NoMods,
    Top,
    /// The logged-in viewer's own.
    Player,
}

impl ScorePick {
    pub const ALL: [ScorePick; 3] = [ScorePick::NoMods, ScorePick::Top, ScorePick::Player];
    pub const TITLE: &'static str = "Which score to watch on each map";

    pub fn as_str(self) -> &'static str {
        match self {
            ScorePick::NoMods => "nomods",
            ScorePick::Top => "top",
            ScorePick::Player => "player",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ScorePick::NoMods => "Top score without modifiers",
            ScorePick::Top => "Top score",
            ScorePick::Player => "My score",
        }
    }
}

#[derive(Debug)]
pub struct UnknownScorePick;

impl FromStr for ScorePick {
    type Err = UnknownScorePick;

    fn from_str(name: &str) -> Result<ScorePick, UnknownScorePick> {
        ScorePick::ALL
            .into_iter()
            .find(|pick| pick.as_str() == name)
            .ok_or(UnknownScorePick)
    }
}

/// playlistDifficulties: which difficulties of each map a map playlist plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DifficultyMode {
    /// The map's hardest.
    #[default]
    Top,
    /// The ones the playlist picked, else the hardest.
    Playlist,
    /// Every leaderboard's.
    All,
}

impl DifficultyMode {
    pub const ALL: [DifficultyMode; 3] = [
        DifficultyMode::Top,
        DifficultyMode::Playlist,
        DifficultyMode::All,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            DifficultyMode::Top => "top",
            DifficultyMode::Playlist => "playlist",
            DifficultyMode::All => "all",
        }
    }

    /// An unknown setting plays the hardest.
    pub fn from_setting(value: &str) -> DifficultyMode {
        DifficultyMode::ALL
            .into_iter()
            .find(|mode| mode.as_str() == value)
            .unwrap_or_default()
    }
}

/// A map's leaderboard as /leaderboards/hash lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub difficulty_name: String,
    pub mode_name: String,
    /// Higher is harder; NaN when the API left it out.
    pub value: f64,
    /// The characteristic's id; NaN when the API left it out.
    pub mode: f64,
}

impl Board {
    pub fn from_json(board: &Json) -> Board {
        let difficulty = board.get("difficulty");
        let field = |key: &str| difficulty.and_then(|d| d.get(key));
        let number = |key: &str| field(key).and_then(Json::as_f64).unwrap_or(f64::NAN);
        Board {
            difficulty_name: text_or_empty(field("difficultyName")),
            mode_name: text_or_empty(field("modeName")),
            value: number("value"),
            mode: number("mode"),
        }
    }

    fn standard_rank(&self) -> u8 {
        u8::from(self.mode_name != DEFAULT_CHARACTERISTIC)
    }

    /// An entry's `difficulty` / `mode` naming this board, case aside.
    pub fn is(&self, difficulty: &str, mode: &str) -> bool {
        !difficulty.is_empty()
            && !mode.is_empty()
            && difficulty.to_lowercase() == self.difficulty_name.to_lowercase()
            && mode.to_lowercase() == self.mode_name.to_lowercase()
    }
}

/// A JS sort comparator's difference: NaN compares equal.
fn by_number(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

/// The server's PlaylistControllerHelper.ResolveScores: Standard first, the highest value, the lowest mode id.
pub fn hardest_board(boards: &[Board]) -> Option<usize> {
    let mut order: Vec<usize> = (0..boards.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (&boards[a], &boards[b]);
        a.standard_rank()
            .cmp(&b.standard_rank())
            .then_with(|| by_number(b.value, a.value))
            .then_with(|| by_number(a.mode, b.mode))
    });
    order.first().copied()
}

/// The play order: Standard first, then by mode id, easiest first.
pub fn play_order(boards: &[Board], indices: impl IntoIterator<Item = usize>) -> Vec<usize> {
    let mut order: Vec<usize> = indices.into_iter().collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (&boards[a], &boards[b]);
        a.standard_rank()
            .cmp(&b.standard_rank())
            .then_with(|| by_number(a.mode, b.mode))
            .then_with(|| by_number(a.value, b.value))
    });
    order
}

/// The boards a map plays under `mode`, in play order. `picked`: the item's (name, characteristic) picks.
pub fn mode_boards(
    boards: &[Board],
    picked: &[(String, String)],
    mode: DifficultyMode,
) -> Vec<usize> {
    if boards.is_empty() {
        return Vec::new();
    }
    match mode {
        DifficultyMode::All => play_order(boards, 0..boards.len()),
        DifficultyMode::Playlist if !picked.is_empty() => {
            let wanted: Vec<String> = picked
                .iter()
                .map(|(name, characteristic)| {
                    format!("{}/{}", name.to_lowercase(), characteristic.to_lowercase())
                })
                .collect();
            let chosen = (0..boards.len()).filter(|&i| {
                let board = &boards[i];
                let key = format!(
                    "{}/{}",
                    board.difficulty_name.to_lowercase(),
                    board.mode_name.to_lowercase()
                );
                wanted.contains(&key)
            });
            play_order(boards, chosen)
        }
        _ => hardest_board(boards).into_iter().collect(),
    }
}

/// A difficulty badge's text in a playlist's rows ("Expert+" for ExpertPlus, any case; a characteristic other than
/// Standard before it) and its background color, None for a difficulty without one.
pub fn difficulty_badge(difficulty: &str, mode: &str) -> (String, Option<&'static str>) {
    let known = crate::cards::DIFFICULTIES
        .iter()
        .find(|d| d.0.eq_ignore_ascii_case(difficulty))
        .map(|d| (d.1, d.2));
    let prefix = if mode.is_empty() || mode == DEFAULT_CHARACTERISTIC {
        String::new()
    } else {
        format!("{mode} ")
    };
    match known {
        Some((name, color)) => (format!("{prefix}{name}"), Some(color)),
        None => (format!("{prefix}{difficulty}"), None),
    }
}

pub fn pick_score<'a>(scores: &'a [Json], pick: &str) -> Option<&'a Json> {
    if pick == "top" {
        return scores.first();
    }
    scores
        .iter()
        .find(|score| !score.get("modifiers").is_some_and(Json::truthy))
        .or_else(|| scores.first())
}
