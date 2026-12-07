//! BeatLeader's playlist answers: a playlist, its /replays and /scores entries, a map's boards.

use bsr_shell_core::json::Json;
use bsr_shell_library::playlist::picker::ReplayRef;
use bsr_shell_library::playlist::ReplayType;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::playlist::{Entry, Item};
use crate::net::json;

/// A string or an integer as its digits; else empty.
fn text_of(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_u64().map(|n| n.to_string()))
        .or_else(|| value.as_i64().map(|n| n.to_string()))
        .unwrap_or_default()
}

fn text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(text_of(&Value::deserialize(d)?))
}

/// None when null or missing.
fn non_null_text<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let value = Value::deserialize(d)?;
    Ok((!value.is_null()).then(|| text_of(&value)))
}

fn integer<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(Value::deserialize(d)?.as_i64().unwrap_or(0))
}

/// The page's JSON values, as the shell's code reads them.
pub(super) fn shell_json(value: &Value) -> Json {
    bsr_shell_core::json::parse(&value.to_string()).unwrap_or(Json::Null)
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct Named {
    #[serde(deserialize_with = "text")]
    pub(super) name: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct PlaylistInfo {
    #[serde(deserialize_with = "json::opt_number")]
    pub(super) id: Option<f64>,
    #[serde(rename = "type", deserialize_with = "json::opt_string")]
    pub(super) kind: Option<String>,
    #[serde(deserialize_with = "text")]
    pub(super) title: String,
    #[serde(deserialize_with = "json::object")]
    pub(super) owner: Named,
    #[serde(deserialize_with = "text")]
    pub(super) description: String,
    #[serde(deserialize_with = "json::list")]
    pub(super) items: Vec<InfoItem>,
    #[serde(deserialize_with = "json::opt_number")]
    pub(super) revision: Option<f64>,
    #[serde(deserialize_with = "json::string")]
    pub(super) role: String,
    #[serde(rename = "isPublic", deserialize_with = "json::present")]
    pub(super) is_public: Option<Value>,
    #[serde(deserialize_with = "json::present")]
    pub(super) vote: Option<Value>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct InfoItem {
    #[serde(deserialize_with = "text")]
    pub(super) id: String,
    #[serde(deserialize_with = "text")]
    pub(super) hash: String,
    #[serde(rename = "songName", deserialize_with = "text")]
    pub(super) song_name: String,
    #[serde(rename = "levelAuthorName", deserialize_with = "text")]
    pub(super) level_author_name: String,
    #[serde(deserialize_with = "json::list")]
    pub(super) difficulties: Vec<InfoDifficulty>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct InfoDifficulty {
    #[serde(deserialize_with = "text")]
    pub(super) name: String,
    #[serde(deserialize_with = "text")]
    pub(super) characteristic: String,
}

/// A /replays item or a /scores entry.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct ScoreEntry {
    #[serde(deserialize_with = "text")]
    id: String,
    #[serde(rename = "itemId", deserialize_with = "text")]
    pub(super) item_id: String,
    #[serde(deserialize_with = "non_null_text")]
    difficulty: Option<String>,
    #[serde(deserialize_with = "non_null_text")]
    mode: Option<String>,
    #[serde(rename = "scoreId", deserialize_with = "text")]
    score_id: String,
    #[serde(rename = "replayType", deserialize_with = "json::opt_string")]
    replay_type: Option<String>,
    #[serde(rename = "replayId", deserialize_with = "json::opt_number")]
    replay_id: Option<f64>,
    #[serde(deserialize_with = "json::object")]
    player: Named,
    #[serde(deserialize_with = "json::opt_number")]
    accuracy: Option<f64>,
    #[serde(deserialize_with = "json::opt_string")]
    replay: Option<String>,
    #[serde(deserialize_with = "json::flag")]
    hidden: bool,
    #[serde(deserialize_with = "json::object")]
    leaderboard: EntryBoard,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct EntryBoard {
    #[serde(rename = "difficultyName", deserialize_with = "text")]
    difficulty_name: String,
    #[serde(rename = "modeName", deserialize_with = "text")]
    mode_name: String,
    #[serde(rename = "songName", deserialize_with = "text")]
    song_name: String,
    #[serde(rename = "songHash", deserialize_with = "text")]
    song_hash: String,
    #[serde(deserialize_with = "text")]
    mapper: String,
    #[serde(rename = "coverImage", deserialize_with = "text")]
    cover_image: String,
}

impl ScoreEntry {
    pub(super) fn entry(&self) -> Entry {
        let board = &self.leaderboard;
        let replay = self
            .replay_id
            .filter(|id| *id != 0.0)
            .zip(
                self.replay_type
                    .as_deref()
                    .and_then(|t| t.parse::<ReplayType>().ok()),
            )
            .map(|(id, replay_type)| ReplayRef { replay_type, id });
        Entry {
            difficulty: self
                .difficulty
                .clone()
                .unwrap_or_else(|| board.difficulty_name.clone()),
            mode: self.mode.clone().unwrap_or_else(|| board.mode_name.clone()),
            score_id: Some(self.score_id.clone()).filter(|id| !id.is_empty()),
            player: self.player.name.clone(),
            accuracy: self.accuracy,
            song: board.song_name.clone(),
            link: self.replay.clone().filter(|r| r.starts_with("https://")),
            replay,
        }
    }

    pub(super) fn replay_item(&self) -> Item {
        let entry = self.entry();
        let board = &self.leaderboard;
        Item {
            id: self.id.clone(),
            hash: board.song_hash.to_lowercase(),
            song: board.song_name.clone(),
            sub: board.mapper.clone(),
            cover_url: board.cover_image.clone(),
            difficulties: vec![(entry.difficulty.clone(), entry.mode.clone())],
            hidden: self.hidden,
            entries: Some(vec![entry]),
            loading: false,
        }
    }
}

/// /leaderboards/hash/<hash>
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct MapBoards {
    #[serde(deserialize_with = "json::object")]
    pub(super) song: Named,
    #[serde(deserialize_with = "json::list")]
    pub(super) leaderboards: Vec<Board>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct Board {
    #[serde(deserialize_with = "text")]
    pub(super) id: String,
    #[serde(deserialize_with = "json::object")]
    pub(super) difficulty: BoardDifficulty,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct BoardDifficulty {
    #[serde(rename = "difficultyName", deserialize_with = "text")]
    pub(super) difficulty_name: String,
    #[serde(rename = "modeName", deserialize_with = "text")]
    pub(super) mode_name: String,
    #[serde(deserialize_with = "integer")]
    mode: i64,
    #[serde(deserialize_with = "integer")]
    value: i64,
}

impl Board {
    pub(super) fn key(&self) -> String {
        format!(
            "{}/{}",
            self.difficulty.difficulty_name, self.difficulty.mode_name
        )
    }

    /// Standard first, then by mode id, easiest first.
    pub(super) fn play_order(&self) -> (u8, i64, i64) {
        let d = &self.difficulty;
        (u8::from(d.mode_name != "Standard"), d.mode, d.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_name_their_replay_as_the_api_does() {
        let attempt: ScoreEntry = json::parse(
            br#"{"id":4,"replayType":"attempt","replayId":91,"replay":"https://cdn/x.bsor","scoreId":null}"#,
        )
        .unwrap();
        let entry = attempt.entry();
        assert_eq!(
            entry.replay,
            Some(ReplayRef {
                replay_type: ReplayType::Attempt,
                id: 91.0
            })
        );
        assert_eq!(entry.link.as_deref(), Some("https://cdn/x.bsor"));
        let score: ScoreEntry =
            json::parse(br#"{"itemId":2,"scoreId":555,"replayType":"score","replayId":555}"#)
                .unwrap();
        assert_eq!(score.entry().replay.map(|r| r.id), Some(555.0));
        let unnamed: ScoreEntry = json::parse(br#"{"scoreId":7}"#).unwrap();
        assert_eq!(unnamed.entry().replay, None);
    }
}
