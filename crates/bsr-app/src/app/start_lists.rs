use std::sync::Arc;

use bsr_shell_core::json::Json;
use bsr_shell_library::leaderboard::{self, TrendingList};

use super::{image_host_allowed, App};
use crate::net::{Cache, Reply};
use crate::ui::{StartItem, StartList};

const REFRESH_MS: f64 = 5.0 * 60_000.0;

fn list(which: usize) -> TrendingList {
    if which == 0 {
        TrendingList::Replays
    } else {
        TrendingList::Maps
    }
}

/// bsr-shell-library's trending lists: the most viewed replays of the past 14 days' scores (list 0), the most played
/// maps of the past 7 days (list 1).
fn trending_url(which: usize) -> String {
    let api = bsr_shell_core::sources::api_url("replayer.beatleader.com");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    leaderboard::trending_url(list(which), api, now as f64)
}

/// A field as the cards write it (attributeText): '' when missing.
fn text(item: &Json, key: &str) -> String {
    item.get(key)
        .filter(|v| **v != Json::Null)
        .map_or_else(String::new, Json::to_js_string)
}

fn number(item: &Json, key: &str) -> f64 {
    item.get(key).and_then(Json::as_f64).unwrap_or(f64::NAN)
}

fn start_item(which: usize, item: &Json) -> StartItem {
    let replays = which == 0;
    StartItem {
        open: text(item, if replays { "id" } else { "hash" }),
        song: text(item, "song"),
        sub: text(item, "mapper"),
        difficulty: if replays {
            text(item, "difficulty")
        } else {
            leaderboard::difficulties_text(number(item, "difficulties"))
        },
        mode: if replays {
            text(item, "mode")
        } else {
            String::new()
        },
        player: text(item, "player"),
        acc: if replays {
            leaderboard::accuracy_text(number(item, "accuracy"))
        } else {
            String::new()
        },
        stat: leaderboard::compact(number(item, if replays { "views" } else { "plays" })),
        cover_url: text(item, "cover"),
        cover: None,
    }
}

fn start_items(which: usize, bytes: &[u8]) -> Option<Vec<StartItem>> {
    let reply = bsr_shell_core::json::parse(std::str::from_utf8(bytes).ok()?).ok()?;
    let items = leaderboard::trending_items(list(which), &reply)?;
    Some(items.iter().map(|item| start_item(which, item)).collect())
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
