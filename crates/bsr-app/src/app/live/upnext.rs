//! Up next (PROTOCOL 1.7): the map the streamer announced to play next. Its folder's files, song and environment pack
//! are fetched as the announcement arrives (into the cache), so its load is quick and the menu between maps shows in
//! its environment; the card shows in the menu and over a switch that has to load.

use bsr_player::map_environment;
use bsr_shell_core::json::Json;
use bsr_shell_core::sources;
use bsr_shell_live::channel::{countdown_text, up_next_key, up_next_matches};
use bsr_shell_live::chat::texts::difficulty_label;
use serde_json::{json, Value};

use super::wall_ms;
use crate::app::startup::fetch_data;
use crate::app::App;
use crate::net::{Cache, Reply};

/// The announced map's files on their way.
pub(super) struct Prefetch {
    pub(super) key: String,
    pub(super) hash: String,
    pub(super) mode: String,
    pub(super) difficulty: Option<String>,
    /// None: still looked up; Some(None): not mirrored.
    pub(super) folder: Option<Option<String>>,
    lookup: Option<u64>,
    info: Option<u64>,
    pub(super) scene: Option<String>,
    pub(super) pack: Option<String>,
}

#[derive(Default)]
pub(in crate::app) struct UpNext {
    /// The announcement as the server sent it.
    pub(super) value: Option<Json>,
    /// Kept for the card while its map starts, after the server cleared it.
    pub(super) last_value: Option<Json>,
    pub(super) next: Option<Prefetch>,
    /// ms (wall): a join between maps waits for the announced map's environment until then.
    pub(super) join_wait: Option<f64>,
}

/// Where the card shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CardMoment {
    Menu,
    Loading,
    Starting,
}

#[derive(Clone, Debug)]
pub(crate) struct UpNextCard {
    pub(crate) label: &'static str,
    pub(crate) when: Option<String>,
    pub(crate) title: String,
    pub(crate) chips: Vec<String>,
    pub(crate) by: String,
    pub(crate) requested_by: Option<(String, String)>,
    pub(crate) cover: String,
}

fn text(value: &Json, key: &str) -> Option<String> {
    value
        .get(key)
        .filter(|v| v.truthy())
        .map(Json::to_js_string)
}

impl Prefetch {
    /// The announcement it was made for, as `up_next_matches` reads one.
    fn as_announcement(&self) -> Json {
        Json::Obj(vec![
            ("hash".into(), Json::str(&self.hash)),
            ("mode".into(), Json::str(&self.mode)),
            (
                "difficulty".into(),
                self.difficulty.as_deref().map_or(Json::Null, Json::str),
            ),
        ])
    }

    pub(super) fn matches(&self, summary: &Json) -> bool {
        up_next_matches(Some(&self.as_announcement()), Some(summary))
    }
}

/// v4 info: the played difficulty's lightshow and the audio data, at their mirrored paths.
fn v4_extras(info: &[u8], mode: &str, difficulty: &str) -> Vec<String> {
    let text = String::from_utf8_lossy(info);
    let Ok(info) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}').trim()) else {
        return Vec::new();
    };
    if !info["version"].as_str().unwrap_or("").starts_with('4') {
        return Vec::new();
    }
    let path = sources::map_folder_difficulty_path(mode, difficulty);
    let base = path.trim_end_matches(".dat");
    let characteristic = base.split('/').next().unwrap_or(mode);
    let mut out = Vec::new();
    let played = info["difficultyBeatmaps"].as_array().and_then(|list| {
        list.iter().find(|d| {
            d["characteristic"]
                .as_str()
                .unwrap_or("")
                .eq_ignore_ascii_case(characteristic)
                && d["difficulty"]
                    .as_str()
                    .unwrap_or("")
                    .eq_ignore_ascii_case(difficulty)
        })
    });
    if played.is_some_and(|d| {
        d["lightshowDataFilename"]
            .as_str()
            .is_some_and(|f| !f.is_empty())
    }) {
        out.push(format!("{base}.lightshow.dat"));
    }
    if info["audio"]["audioDataFilename"]
        .as_str()
        .is_some_and(|f| !f.is_empty())
    {
        out.push("audiodata.dat".into());
    }
    out
}

impl App {
    /// An `upNext` event or the state's (None: cleared).
    pub(super) fn live_set_up_next(&mut self, value: Option<&Json>) {
        let value = value.filter(|v| v.truthy()).cloned();
        let key = up_next_key(value.as_ref());
        let starting = {
            let Some(live) = self.live.as_mut() else {
                return;
            };
            let up = &mut live.up_next;
            if up.value.is_some() {
                up.last_value = up.value.take();
            }
            up.value = value.clone();
            let recording = live
                .channel
                .as_ref()
                .and_then(|c| c.get("recording"))
                .filter(|r| r.truthy() && !r.get("finished").is_some_and(Json::truthy));
            match (&live.up_next.next, recording) {
                (Some(n), Some(r)) => n.matches(r),
                _ => false,
            }
        };
        let changed = key.as_ref().is_some_and(|k| {
            self.live
                .as_ref()
                .and_then(|l| l.up_next.next.as_ref())
                .is_none_or(|n| n.key != *k)
        });
        if let (true, Some(key), Some(value)) = (changed, key, value.as_ref()) {
            self.live_drop_up_next("changed");
            self.live_prefetch(value, key);
        } else if value.is_none() && !starting {
            // cleared: when its recording starts the prefetch is that load's (kept until another announcement), else
            // the streamer cleared or skipped it
            self.live_drop_up_next("cleared");
        }
        self.live_plan();
    }

    fn live_drop_up_next(&mut self, why: &str) {
        let Some(n) = self.live.as_mut().and_then(|l| l.up_next.next.take()) else {
            return;
        };
        self.event("liveUpNextDrop", json!({"key": n.key, "why": why}));
    }

    fn live_prefetch(&mut self, value: &Json, key: String) {
        let hash = text(value, "hash")
            .unwrap_or_default()
            .chars()
            .take(40)
            .collect::<String>()
            .to_lowercase();
        let api = sources::api_url("replayx.beatleader.com");
        let lookup = (hash.len() >= 40).then(|| {
            self.net
                .get(&sources::map_by_hash_url(api, &hash), Cache::Mutable, false)
        });
        let Some(live) = self.live.as_mut() else {
            return;
        };
        live.up_next.next = Some(Prefetch {
            key: key.clone(),
            mode: text(value, "mode").unwrap_or_else(|| "Standard".into()),
            difficulty: text(value, "difficulty"),
            hash,
            folder: if lookup.is_some() { None } else { Some(None) },
            lookup,
            info: None,
            scene: None,
            pack: None,
        });
        self.event("liveUpNextPrefetch", json!({"key": key}));
    }

    /// The prefetch's replies; the rest of its files only fill the cache.
    pub(super) fn live_up_next_reply(&mut self, reply: &Reply) -> bool {
        let Some(n) = self.live.as_mut().and_then(|l| l.up_next.next.as_mut()) else {
            return false;
        };
        if n.lookup == Some(reply.id) {
            n.lookup = None;
            let folder = reply.result.as_ref().ok().and_then(|bytes| {
                let song: Value = serde_json::from_slice(bytes).ok()?;
                song["mapFolderUrl"]
                    .as_str()
                    .filter(|f| !f.is_empty())
                    .map(|f| {
                        if f.ends_with('/') {
                            f.to_owned()
                        } else {
                            format!("{f}/")
                        }
                    })
            });
            n.folder = Some(folder.clone());
            let (mode, difficulty) = (n.mode.clone(), n.difficulty.clone());
            if let Some(folder) = folder {
                if let Some(d) = &difficulty {
                    let path = sources::map_folder_difficulty_path(&mode, d);
                    self.net
                        .get(&format!("{folder}{path}"), Cache::Immutable, false);
                }
                self.net.get(
                    &format!("{folder}{}", sources::MIRROR_SONG),
                    Cache::Immutable,
                    false,
                );
                let info = self
                    .net
                    .get(&format!("{folder}info.dat"), Cache::Immutable, false);
                if let Some(n) = self.live.as_mut().and_then(|l| l.up_next.next.as_mut()) {
                    n.info = Some(info);
                }
            }
            return true;
        }
        if n.info != Some(reply.id) {
            return false;
        }
        n.info = None;
        let Ok(bytes) = &reply.result else {
            return true;
        };
        let (mode, difficulty) = (n.mode.clone(), n.difficulty.clone().unwrap_or_default());
        let folder = n.folder.clone().flatten().unwrap_or_default();
        for path in v4_extras(bytes, &mode, &difficulty) {
            self.net
                .get(&format!("{folder}{path}"), Cache::Immutable, false);
        }
        let Some(scene) = map_environment(bytes, &mode, &difficulty) else {
            eprintln!("live: the next map names no environment");
            return true;
        };
        let pack = self.live_pack_of(&scene);
        let fetch = self.loaded_env.as_deref() != Some(pack.as_str())
            && self.env_loading.as_ref().is_none_or(|(p, _)| *p != pack)
            && pack != crate::data::CLASSIC;
        if fetch {
            if let Some(location) = self.data.pack(&pack) {
                fetch_data(&mut self.net, location);
            }
        }
        if let Some(n) = self.live.as_mut().and_then(|l| l.up_next.next.as_mut()) {
            n.scene = Some(scene.clone());
            n.pack = Some(pack.clone());
        }
        self.event("liveUpNextEnv", json!({"scene": scene, "pack": pack}));
        self.live_plan();
        true
    }

    /// The prefetch made for `summary`'s map.
    pub(super) fn live_up_next_for(&self, summary: &Json) -> Option<&Prefetch> {
        self.live
            .as_ref()?
            .up_next
            .next
            .as_ref()
            .filter(|n| n.matches(summary))
    }

    /// The card while `moment` (the menu, a switch loading) with an announcement.
    pub(super) fn live_up_next_card(&self, moment: Option<CardMoment>) -> Option<UpNextCard> {
        let live = self.live.as_ref()?;
        let moment = moment?;
        let starting = matches!(moment, CardMoment::Loading | CardMoment::Starting);
        let up = &live.up_next;
        let u = up
            .value
            .as_ref()
            .or_else(|| up.last_value.as_ref().filter(|_| starting))?;
        let when = countdown_text(u.get("startsAt").and_then(Json::as_f64), live.server_now());
        let label = if starting { "Starting" } else { "Up next" };
        let mut chips = Vec::new();
        if let Some(d) = text(u, "difficulty") {
            chips.push(difficulty_label(Some(&d)));
        }
        if let Some(mode) = text(u, "mode").filter(|m| m != "Standard") {
            chips.push(mode);
        }
        let by: Vec<String> = ["songAuthor", "mapper"]
            .iter()
            .filter_map(|k| text(u, k))
            .collect();
        let requested_by = u.get("requestedBy").filter(|r| r.truthy()).map(|r| {
            (
                text(r, "name").unwrap_or_else(|| "undefined".into()),
                text(r, "avatar").unwrap_or_default(),
            )
        });
        let cover = text(u, "coverUrl")
            .or_else(|| {
                u.get("map")
                    .and_then(|m| m.get("song"))
                    .and_then(|s| text(s, "coverImage"))
            })
            .unwrap_or_default();
        Some(UpNextCard {
            label,
            when: (up.value.is_some() && !when.is_empty() && !starting).then_some(when),
            title: text(u, "songName").unwrap_or_else(|| match text(u, "key") {
                Some(key) => format!("BeatSaver {key}"),
                None => "A map".into(),
            }),
            chips,
            by: by.join(" · "),
            requested_by,
            cover,
        })
    }

    /// A join between maps waited its time for the next map's environment: the menu loads.
    pub(super) fn live_tick_join_wait(&mut self) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        if !live.up_next.join_wait.is_some_and(|at| wall_ms() >= at) {
            return;
        }
        live.up_next.join_wait = None;
        if self.load.is_none() {
            self.live_menu_load(false, super::From::Live);
        }
    }
}
