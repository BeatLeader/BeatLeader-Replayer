//! The environments' screenshots behind the start page and the loading screen, fetched outside the request pool one
//! at a time. The CSS filters are baked into the decoded pixels on a worker thread, on the encoded values.

mod filters;
mod pictures;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use indexmap::IndexMap;
use serde::de::IgnoredAny;
use serde::Deserialize;
use serde_json::json;

use super::App;
use crate::background::Task;
use crate::net::{Cache, Reply};

pub use filters::{card_base, START_BACK, START_OVERLAY};

const BASE: &str = "https://replayer.beatleader.com/assets/env-shots/";
/// The loading screen's first picture is asked for this long after the load's start.
const LOAD_DELAY_MS: f64 = 300.0;

#[derive(Clone, Debug, PartialEq)]
struct Shot {
    env: String,
    large: String,
    small: String,
}

/// What a picture's filters are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Start,
    Load,
}

impl Kind {
    /// `layer` None: the start page's.
    fn of(layer: Option<usize>) -> Kind {
        if layer.is_none() {
            Kind::Start
        } else {
            Kind::Load
        }
    }
}

pub struct Picture {
    /// The UI's texture key.
    pub key: u64,
    src: String,
    pub env: String,
    pub image: Arc<egui::ColorImage>,
    /// The start page's open box backdrop: the picture under the overlay through the glass, half size, placed as
    /// `image`.
    pub card: Option<Arc<egui::ColorImage>>,
}

#[derive(Clone, Default)]
pub struct EnvBgView {
    pub start: Option<Arc<Picture>>,
    /// The loading screen's background is on.
    pub load_on: bool,
    /// (picture, shown); the second above the first.
    pub layers: [Option<(Arc<Picture>, bool)>; 2],
}

impl std::fmt::Debug for EnvBgView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let key = |p: &Option<Arc<Picture>>| p.as_ref().map(|p| p.key);
        f.debug_struct("EnvBgView")
            .field("start", &key(&self.start))
            .field("load_on", &self.load_on)
            .field(
                "layers",
                &self
                    .layers
                    .iter()
                    .map(|l| l.as_ref().map(|l| (l.0.key, l.1)))
                    .collect::<Vec<_>>(),
            )
            .finish()
    }
}

/// One picture slot: the source it wants, the picture it has, whether it shows.
#[derive(Default)]
struct Layer {
    want: Option<String>,
    picture: Option<Arc<Picture>>,
    shown: bool,
}

/// `layer` None: the start page's. `flip`: the loading screen's front flips to it when it shows.
struct Waiter {
    layer: Option<usize>,
    src: String,
    flip: bool,
}

/// A pick waiting for the manifest; `env` None: a random one.
struct PickWait {
    start: bool,
    token: u32,
    env: Option<String>,
}

type Decoding = Task<Result<Picture, String>>;

#[derive(Default)]
pub struct EnvShots {
    /// The window's size in points and pixels per point; None: no UI, nothing is fetched.
    pub metrics: Option<(f32, f32, f32)>,
    /// Every random pick takes the first one.
    pub first: bool,
    manifest_request: Option<Task<Reply>>,
    manifest_asked: bool,
    manifest: Option<Vec<(String, Vec<Shot>)>>,
    picks: Vec<PickWait>,
    start: Layer,
    start_shown: bool,
    // The loading screen: on, the token of its last show, the environment named, when the random picture is due.
    on: bool,
    token: u32,
    env: Option<String>,
    random_at: Option<f64>,
    layers: [Layer; 2],
    front: usize,
    waiters: Vec<Waiter>,
    // One picture at a time: the queue, its GET, its decode, the decoded ones.
    queue: VecDeque<(String, Kind)>,
    fetching: Option<(String, Kind, Task<Reply>)>,
    decoding: Option<(String, Kind, Decoding)>,
    done: VecDeque<((String, Kind), Arc<Picture>)>,
    failed: HashMap<(String, Kind), String>,
    next_key: u64,
}

#[derive(Deserialize)]
struct Manifest {
    shots: IndexMap<String, List>,
}

/// An environment's shots; anything but a list counts as none.
#[derive(Deserialize)]
#[serde(untagged)]
enum List {
    Shots(Vec<Entry>),
    Other(IgnoredAny),
}

/// An entry without both names is skipped.
#[derive(Deserialize)]
#[serde(untagged)]
enum Entry {
    Shot { large: String, small: String },
    Other(IgnoredAny),
}

/// [(env, [shot, ...])] in the file's order, environments without a picture dropped.
fn parse_manifest(bytes: &[u8]) -> Option<Vec<(String, Vec<Shot>)>> {
    let manifest: Manifest = serde_json::from_slice(bytes).ok()?;
    let out = manifest
        .shots
        .into_iter()
        .map(|(env, list)| {
            let entries = match list {
                List::Shots(entries) => entries,
                List::Other(_) => Vec::new(),
            };
            let shots: Vec<Shot> = entries
                .into_iter()
                .filter_map(|entry| match entry {
                    Entry::Shot { large, small } => Some(Shot {
                        env: env.clone(),
                        large,
                        small,
                    }),
                    Entry::Other(_) => None,
                })
                .collect();
            (env, shots)
        })
        .filter(|(_, shots)| !shots.is_empty())
        .collect();
    Some(out)
}

/// The window's larger side in CSS px times min(2, devicePixelRatio) over 1100.
fn wants_large(width: f32, height: f32, pixels_per_point: f32) -> bool {
    width.max(height) * pixels_per_point.min(2.0) > 1100.0
}

impl EnvShots {
    fn random_index(&self, n: usize) -> usize {
        if self.first || n <= 1 {
            0
        } else {
            fastrand::usize(..n)
        }
    }

    pub fn view(&self) -> EnvBgView {
        let layer = |l: &Layer| l.picture.clone().map(|p| (p, l.shown));
        EnvBgView {
            start: self.start.picture.clone().filter(|_| self.start.shown),
            load_on: self.on,
            layers: [layer(&self.layers[0]), layer(&self.layers[1])],
        }
    }

    fn layer_mut(&mut self, layer: Option<usize>) -> &mut Layer {
        match layer {
            None => &mut self.start,
            Some(k) => &mut self.layers[k],
        }
    }

    /// A random shot, or one of `env`'s.
    fn pick(&self, env: Option<&str>) -> Option<Shot> {
        let manifest = self.manifest.as_ref()?;
        let shots = match env {
            None if manifest.is_empty() => return None,
            None => &manifest[self.random_index(manifest.len())].1,
            Some(env) => &manifest.iter().find(|(name, _)| name == env)?.1,
        };
        Some(shots[self.random_index(shots.len())].clone())
    }
}

impl App {
    /// The manifest is asked for once, when the first picture is wanted.
    fn env_pick(&mut self, start: bool, token: u32, env: Option<String>) {
        if self.env_shots.metrics.is_none() {
            return;
        }
        self.env_shots.picks.push(PickWait { start, token, env });
        if !self.env_shots.manifest_asked {
            self.env_shots.manifest_asked = true;
            let url = format!("{BASE}manifest.json");
            self.env_shots.manifest_request = Some(self.net.get_aside(&url, Cache::Mutable));
            self.event("envShots", json!({"manifest": url}));
        }
    }

    /// A load starts, or (false) its first frame showed.
    pub(super) fn env_load_show(&mut self, on: bool) {
        let shots = &mut self.env_shots;
        shots.token += 1;
        let was = shots.on;
        shots.on = on;
        if was != on {
            self.event(
                "envShots",
                json!({"loading": on, "token": self.env_shots.token}),
            );
        }
        if !on {
            self.env_shots.random_at = None;
            return;
        }
        self.env_shots.env = None;
        self.env_shots.random_at = Some(self.ms() + LOAD_DELAY_MS);
    }

    /// The pack's picture crossfades in.
    pub(super) fn env_load_environment(&mut self, env: &str) {
        if !self.env_shots.on || self.env_shots.env.as_deref() == Some(env) {
            return;
        }
        self.env_shots.env = Some(env.to_owned());
        let token = self.env_shots.token;
        self.env_pick(false, token, Some(env.to_owned()));
    }

    /// Once per frame. The start page shows a random picture each time it shows.
    pub(super) fn env_shots_tick(&mut self) {
        let now = self.ms();
        // a live view before its first load shows its card, not the start page
        let start = self.load.is_none() && self.live.is_none() && self.env_shots.metrics.is_some();
        if start && !self.env_shots.start_shown {
            self.env_pick(true, 0, None);
        }
        self.env_shots.start_shown = start;
        if self.env_shots.random_at.is_some_and(|at| now >= at) {
            self.env_shots.random_at = None;
            let shots = &self.env_shots;
            if shots.on && shots.env.is_none() {
                let token = shots.token;
                self.env_pick(false, token, None);
            }
        }
        if let Some(done) = self
            .env_shots
            .manifest_request
            .as_mut()
            .and_then(Task::poll)
        {
            self.env_shots.manifest_request = None;
            if let Some(reply) = done {
                self.log_request(&reply, Some("manifest"));
                self.env_shots.manifest = Some(
                    reply
                        .result
                        .as_ref()
                        .ok()
                        .and_then(|b| parse_manifest(b))
                        .unwrap_or_default(),
                );
            }
        }
        if self.env_shots.manifest.is_some() && !self.env_shots.picks.is_empty() {
            for pick in std::mem::take(&mut self.env_shots.picks) {
                self.env_resolve(pick);
            }
        }
        self.env_pictures_tick();
    }

    /// The pick's shot into the start page, or into the loading screen unless the load moved on.
    fn env_resolve(&mut self, pick: PickWait) {
        if self.env_shots.manifest.is_none() {
            return;
        }
        let Some(shot) = self.env_shots.pick(pick.env.as_deref()) else {
            if let Some(env) = &pick.env {
                self.event("envShots", json!({"none": env}));
            }
            return;
        };
        if pick.start {
            if self.load.is_none() {
                self.event(
                    "envShots",
                    json!({"pick": "start", "env": shot.env, "large": shot.large}),
                );
                self.env_show_shot(None, &shot, false);
            }
            return;
        }
        // A random pick is dropped once the load named its environment.
        let shots = &self.env_shots;
        if pick.token != shots.token || (pick.env.is_none() && shots.env.is_some()) {
            return;
        }
        self.event("envShots", json!({"pick": if pick.env.is_some() { "environment" } else { "random" }, "env": shot.env, "large": shot.large, "token": pick.token}));
        // The back layer gets the picture, then the front flips to it.
        let back = 1 - self.env_shots.front;
        self.env_shots.layers[back].shown = false;
        self.env_show_shot(Some(back), &shot, true);
    }

    /// Into a layer (None: the start page's), shown once decoded.
    fn env_show_shot(&mut self, layer: Option<usize>, shot: &Shot, flip: bool) {
        let Some((width, height, pixels_per_point)) = self.env_shots.metrics else {
            return;
        };
        let src = format!(
            "{BASE}{}",
            if wants_large(width, height, pixels_per_point) {
                &shot.large
            } else {
                &shot.small
            }
        );
        let kind = Kind::of(layer);
        let slot = self.env_shots.layer_mut(layer);
        if slot.want.as_deref() == Some(src.as_str())
            && slot.picture.as_ref().is_some_and(|p| p.src == src)
        {
            slot.shown = true;
            if flip {
                self.env_flip(layer.unwrap_or(0));
            }
            return;
        }
        slot.want = Some(src.clone());
        self.env_shots.waiters.push(Waiter {
            layer,
            src: src.clone(),
            flip,
        });
        let key = (src.clone(), kind);
        let shots = &self.env_shots;
        let busy = shots
            .fetching
            .as_ref()
            .is_some_and(|f| f.0 == src && f.1 == kind)
            || shots
                .decoding
                .as_ref()
                .is_some_and(|d| d.0 == src && d.1 == kind);
        if !busy && !shots.queue.contains(&key) && !shots.done.iter().any(|d| d.0 == key) {
            self.env_shots.queue.push_back(key);
        }
    }

    fn env_flip(&mut self, back: usize) {
        let shots = &mut self.env_shots;
        if back != shots.front {
            shots.layers[shots.front].shown = false;
            shots.front = back;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_and_width_rule() {
        let m = br#"{"version":1,"shots":{"weave":[{"large":"weave-1.webp","small":"weave-1-960.webp","t":3}],"empty":[],"bigmirror":[{"large":"b1.webp","small":"b1s.webp"},{"large":"b2.webp","small":"b2s.webp"}]}}"#;
        let p = parse_manifest(m).unwrap();
        assert_eq!(
            p.iter()
                .map(|(n, v)| (n.as_str(), v.len()))
                .collect::<Vec<_>>(),
            [("weave", 1), ("bigmirror", 2)]
        );
        assert_eq!(
            p[1].1[1],
            Shot {
                env: "bigmirror".into(),
                large: "b2.webp".into(),
                small: "b2s.webp".into()
            }
        );
        assert!(parse_manifest(b"{}").is_none());
        // 1066 x 666 at 1.5 -> 1599 > 1100; 700 x 500 at 1.5 -> 1050; at 3 -> capped at 2 -> 1400.
        assert!(wants_large(1066.0, 666.0, 1.5));
        assert!(!wants_large(700.0, 500.0, 1.5));
        assert!(wants_large(700.0, 500.0, 3.0));
        assert!(!wants_large(550.0, 400.0, 2.0));
    }
}
