//! A score's or a map's load as the page (site/src/app/loader.ts) and the app (bsr-app's load) run it: which answers
//! say what (a score, a leaderboard, BeatSaver's map), where the map's files come from in which order, the replay's
//! byte ranges and the texts a failure shows. The requests themselves are each side's.

mod answers;
mod failure;
mod map;
mod page_json;
mod replay;

pub use answers::{
    beatsaver_newest_hash, lookup_folder, player_score_id, BeatSaverMap, Leaderboard,
    LeaderboardDifficulty, MapFolder, Score,
};
pub use failure::{
    player_score_error, preview_failure, preview_map_failure, replay_failure, replay_map_failure,
    LoadFailure, ScoreFailure, MAP_NOT_FOUND,
};
pub use map::{zip_fallbacks, MapSources};
pub use page_json::{failure_json, sets_json};
pub use replay::{frames_until, is_other_replay, ready_at, PREFETCH_FRAMES};
