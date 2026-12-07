use std::fmt;

/// Why a score's answer is no score (apart: the boot package shows these only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScoreFailure {
    /// The score did not answer 200: BeatLeader keeps a player's best score only.
    Improved,
    /// BeatLeader's errorMessage.
    Answer(String),
    NotFound,
}

impl fmt::Display for ScoreFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScoreFailure::Improved => f.write_str("This score was improved."),
            ScoreFailure::Answer(message) => f.write_str(message),
            ScoreFailure::NotFound => f.write_str("Score not found"),
        }
    }
}

impl From<ScoreFailure> for LoadFailure {
    fn from(failure: ScoreFailure) -> LoadFailure {
        LoadFailure::Score(failure)
    }
}

/// What a load shows when it stops, in the page's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadFailure {
    Score(ScoreFailure),
    NoPlayerScore {
        player: String,
        difficulty: String,
        mode: String,
    },
    NoBeatSaverKey(String),
    BeatSaverStatus {
        key: String,
        status: u16,
    },
    NoLeaderboard(String),
    LeaderboardFailed,
    NoPlayableDifficulty,
    /// A map zip without an Info.dat.
    NoZipMap,
    /// A local folder without an Info.dat.
    NoFolderMap(String),
    /// The CustomLevels folder was searched, the downloads failed.
    NotInCustomLevels,
    ZipLinkStatus(u16),
    /// The browser could not fetch a zip link (CORS or unreachable).
    ZipLinkBlocked {
        host: String,
    },
}

impl fmt::Display for LoadFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadFailure::Score(failure) => failure.fmt(f),
            LoadFailure::NoPlayerScore {
                player,
                difficulty,
                mode,
            } => write!(
                f,
                "No {difficulty} {mode} score of player {player} on this map."
            ),
            LoadFailure::NoBeatSaverKey(key) => write!(f, "No BeatSaver map with the key {key}."),
            LoadFailure::BeatSaverStatus { key, status } => {
                write!(f, "BeatSaver did not answer for the key {key} ({status}).")
            }
            LoadFailure::NoLeaderboard(id) => write!(f, "No BeatLeader leaderboard {id}."),
            LoadFailure::LeaderboardFailed => f.write_str("The leaderboard did not load."),
            LoadFailure::NoPlayableDifficulty => f.write_str("This map has no playable difficulty."),
            LoadFailure::NoZipMap => f.write_str("This zip holds no map (no Info.dat)."),
            LoadFailure::NoFolderMap(folder) => {
                write!(f, "The folder {folder} holds no map (no Info.dat).")
            }
            LoadFailure::NotInCustomLevels => f.write_str(
                "Map was not found in saved CustomLevels folder. Drop the replay with its map zip",
            ),
            LoadFailure::ZipLinkStatus(status) => {
                let not_found = if *status == 404 { " (not found)" } else { "" };
                write!(f, "The zip link answered {status}{not_found}.")
            }
            LoadFailure::ZipLinkBlocked { host } => write!(
                f,
                "The browser could not download the zip from {host}: its server does not let other sites \
                 download it (CORS), or it is unreachable. Download the zip and drop it here."
            ),
        }
    }
}

/// The error once every zip of a map failed.
pub const MAP_NOT_FOUND: &str = "Map was not found";

/// The engine's own words end without a full stop: they go into a sentence.
pub fn preview_failure(message: &str) -> String {
    if message.ends_with(['.', '!', '?']) {
        message.to_owned()
    } else {
        format!("This map does not play: {message}.")
    }
}

/// A map preview's map (its hash `id`, normalized) did not load: a missing map in the page's words.
pub fn preview_map_failure(id: &str, message: &str) -> String {
    if message.to_ascii_lowercase().contains("not found") {
        format!("No map with the hash {id} on BeatLeader or BeatSaver.")
    } else {
        preview_failure(message)
    }
}

/// A replay's map did not load. `error`: as JavaScript's String(error) writes it (an Error: "Error: <message>").
pub fn replay_map_failure(error: &str) -> String {
    format!("map: {error}")
}

/// The replay did not load. `error`: as JavaScript's String(error) writes it.
pub fn replay_failure(error: &str) -> String {
    format!("replay: {error}")
}

/// A player's score by the map did not load: its request failed with `message`.
pub fn player_score_error(message: &str) -> String {
    format!("score: {message}")
}
