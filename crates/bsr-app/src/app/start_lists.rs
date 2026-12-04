use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::Deserialize;

use super::{image_host_allowed, App};
use crate::net::json;
use crate::net::{Cache, Reply};
use crate::ui::{StartItem, StartList};

const REFRESH_MS: f64 = 5.0 * 60_000.0;

#[derive(Default, Deserialize)]
#[serde(default, bound = "T: DeserializeOwned + Default")]
struct ListReply<T> {
    #[serde(deserialize_with = "json::opt_list")]
    data: Option<Vec<T>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct TrendingScore {
    #[serde(deserialize_with = "json::id")]
    id: Option<String>,
    #[serde(deserialize_with = "json::object")]
    leaderboard: Leaderboard,
    #[serde(deserialize_with = "json::object")]
    player: Player,
    #[serde(deserialize_with = "json::number")]
    accuracy: f64,
    #[serde(rename = "replaysWatched", deserialize_with = "json::number")]
    replays_watched: f64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Leaderboard {
    #[serde(deserialize_with = "json::object")]
    song: Song,
    #[serde(deserialize_with = "json::object")]
    difficulty: Difficulty,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Song {
    #[serde(deserialize_with = "json::string")]
    name: String,
    #[serde(deserialize_with = "json::string")]
    mapper: String,
    #[serde(rename = "coverImage", deserialize_with = "json::string")]
    cover_image: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Difficulty {
    #[serde(rename = "difficultyName", deserialize_with = "json::string")]
    difficulty_name: String,
    #[serde(rename = "modeName", deserialize_with = "json::string")]
    mode_name: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Player {
    #[serde(deserialize_with = "json::string")]
    name: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct TrendingMap {
    #[serde(deserialize_with = "json::string")]
    hash: String,
    #[serde(deserialize_with = "json::string")]
    name: String,
    #[serde(deserialize_with = "json::string")]
    mapper: String,
    #[serde(rename = "coverImage", deserialize_with = "json::string")]
    cover_image: String,
    #[serde(deserialize_with = "json::list")]
    difficulties: Vec<MapDifficulty>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct MapDifficulty {
    #[serde(deserialize_with = "json::number")]
    plays: f64,
}

/// The most viewed replays of the past 14 days' scores (list 0), the most played maps of the past 7 days (list 1).
fn trending_url(which: usize) -> String {
    let api = bsr_shell_core::sources::api_url("replayx.beatleader.com");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    const DAY: i64 = 86400;
    if which == 0 {
        format!("{api}/scores/all?sortBy=replaysWatched&order=desc&date_from={}&leaderboardContext=general&count=12", now - 14 * DAY)
    } else {
        format!("{api}/maps?leaderboardContext=general&page=1&type=all&date_from={}&date_range=score&sortBy=playcount&order=desc&count=12&allTypes=0&allRequirements=0&duration_from=40", now - 7 * DAY)
    }
}

/// 1.2k, 34k, 5.6M
fn compact_count(n: f64) -> String {
    if n >= 1e6 {
        format!(
            "{}M",
            bsr_shell_core::number::js_to_fixed(n / 1e6, if n >= 1e7 { 0 } else { 1 })
        )
    } else if n >= 1e3 {
        format!(
            "{}k",
            bsr_shell_core::number::js_to_fixed(n / 1e3, if n >= 1e4 { 0 } else { 1 })
        )
    } else {
        bsr_shell_core::number::js_number(n)
    }
}

fn score_item(score: TrendingScore) -> StartItem {
    let TrendingScore {
        id,
        leaderboard,
        player,
        accuracy,
        replays_watched,
    } = score;
    StartItem {
        open: id.unwrap_or_default(),
        song: leaderboard.song.name,
        sub: leaderboard.song.mapper,
        difficulty: leaderboard.difficulty.difficulty_name,
        mode: leaderboard.difficulty.mode_name,
        player: player.name,
        acc: if accuracy > 0.0 {
            format!(
                "{}%",
                bsr_shell_core::number::js_to_fixed(accuracy * 100.0, 2)
            )
        } else {
            String::new()
        },
        stat: compact_count(replays_watched),
        cover_url: leaderboard.song.cover_image,
        cover: None,
    }
}

fn map_item(map: TrendingMap) -> StartItem {
    let count = map.difficulties.len();
    let plays: f64 = map.difficulties.iter().map(|d| d.plays).sum();
    StartItem {
        open: map.hash,
        song: map.name,
        sub: map.mapper,
        difficulty: format!("{count} difficult{}", if count == 1 { "y" } else { "ies" }),
        mode: String::new(),
        player: String::new(),
        acc: String::new(),
        stat: compact_count(plays),
        cover_url: map.cover_image,
        cover: None,
    }
}

fn start_items(which: usize, bytes: &[u8]) -> Option<Vec<StartItem>> {
    if which == 0 {
        let reply = json::parse::<ListReply<TrendingScore>>(bytes)?;
        Some(reply.data?.into_iter().map(score_item).collect())
    } else {
        let reply = json::parse::<ListReply<TrendingMap>>(bytes)?;
        Some(reply.data?.into_iter().map(map_item).collect())
    }
}

impl App {
    /// At most once per five minutes, then its covers.
    pub fn load_start_list(&mut self, which: usize) {
        let now = self.ms();
        let fresh = self.start_lists[which]
            .as_ref()
            .is_some_and(|(at, list)| *list != StartList::Failed && now - at < REFRESH_MS);
        let requested = self
            .start_requests
            .iter()
            .any(|r| r.1 == which && r.2.is_none());
        if fresh || requested {
            return;
        }
        let request = self.net.get(&trending_url(which), Cache::Mutable, false);
        self.start_requests.push((request, which, None));
        self.start_lists[which] = Some((now, StartList::Loading));
    }

    pub(super) fn start_reply(&mut self, reply: &Reply) -> bool {
        let Some(k) = self
            .start_requests
            .iter()
            .position(|(r, _, _)| *r == reply.id)
        else {
            return false;
        };
        let (_, which, cover_index) = self.start_requests.remove(k);
        let now = self.ms();
        match cover_index {
            None => {
                let items = reply
                    .result
                    .as_ref()
                    .ok()
                    .and_then(|bytes| start_items(which, bytes));
                match items {
                    Some(items) => {
                        for (i, item) in items.iter().enumerate() {
                            if image_host_allowed(&item.cover_url) {
                                let request =
                                    self.net.get(&item.cover_url, Cache::Immutable, false);
                                self.start_requests.push((request, which, Some(i)));
                            }
                        }
                        self.start_lists[which] = Some((now, StartList::Items(items)));
                    }
                    None => self.start_lists[which] = Some((now, StartList::Failed)),
                }
            }
            Some(i) => {
                if let (Some((_, StartList::Items(items))), Ok(bytes)) =
                    (&mut self.start_lists[which], &reply.result)
                {
                    if let Some(item) = items.get_mut(i) {
                        item.cover = Some(Arc::new(bytes.to_vec()));
                    }
                }
            }
        }
        true
    }
}
