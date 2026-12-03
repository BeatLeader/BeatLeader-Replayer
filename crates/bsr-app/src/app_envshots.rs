//! The environments' screenshots (web/env-shots.js) behind the start page and the loading screen, fetched outside the
//! request pool one at a time (the page loads them at low priority). The CSS filters are baked into the decoded pixels
//! on a worker thread, on the encoded values as Chrome filters them.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::Receiver;
use std::sync::Arc;

use bsr_shell::json as sj;
use serde_json::json;

use super::App;
use crate::net::{Cache, Reply};

pub const BASE: &str = "https://replayx.beatleader.com/assets/env-shots/";
/// The loading screen's first picture is asked for this long after the load's start.
const LOAD_DELAY_MS: f64 = 300.0;
// ui.css .startBg: 24 px past each edge, blur(6px) brightness(0.55) saturate(1.1), under rgba(5, 5, 10, 0.5), over
// #startPage's #0c0b14.
const START_INSET: f32 = 24.0;
const START_BLUR: f32 = 6.0;
const START_BRIGHTNESS: f32 = 0.55;
const START_SATURATE: f32 = 1.1;
pub const START_OVERLAY: [f32; 4] = [5.0, 5.0, 10.0, 0.5];
pub const START_BACK: [u8; 3] = [0x0c, 0x0b, 0x14];
// ui.css --blur (the glass): blur(18px) saturate(150%).
const GLASS_BLUR: f32 = 18.0;
const GLASS_SATURATE: f32 = 1.5;
/// ui.css #loadBg img
const LOAD_BRIGHTNESS: f32 = 0.7;
/// Decoded pictures kept: the start page's, the two layers', one more.
const KEEP: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub env: String,
    pub large: String,
    pub small: String,
}

/// What a picture's filters are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Start,
    Load,
}

pub struct Picture {
    /// The UI's texture key.
    pub key: u64,
    pub src: String,
    pub env: String,
    pub image: Arc<egui::ColorImage>,
    /// The start page's open box backdrop: the picture under the overlay through the glass, half size, placed as
    /// `image`.
    pub card: Option<Arc<egui::ColorImage>>,
}

#[derive(Clone, Default)]
pub struct EnvBgView {
    pub start: Option<Arc<Picture>>,
    /// #loadBg.on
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

/// One <img> of the page: dataset.src, img.src and its `shown` class.
#[derive(Default)]
struct Layer {
    want: Option<String>,
    pic: Option<Arc<Picture>>,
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

#[derive(Default)]
pub struct EnvShots {
    /// The window's size in points and pixels per point; None: no UI, nothing is fetched.
    pub metrics: Option<(f32, f32, f32)>,
    /// Every random pick takes the first one (the page's Math.random() = 0).
    pub first: bool,
    manifest_req: Option<Receiver<Reply>>,
    manifest_asked: bool,
    manifest: Option<Vec<(String, Vec<Shot>)>>,
    picks: Vec<PickWait>,
    start: Layer,
    start_shown: bool,
    // LoadingBackground: on, the token of its last show, the environment named, when the random picture is due.
    on: bool,
    token: u32,
    env: Option<String>,
    random_at: Option<f64>,
    layers: [Layer; 2],
    front: usize,
    waiters: Vec<Waiter>,
    // One picture at a time: the queue, its GET, its decode, the decoded ones.
    queue: VecDeque<(String, Kind)>,
    fetching: Option<(String, Kind, Receiver<Reply>)>,
    decoding: Option<(String, Kind, Receiver<Result<Picture, String>>)>,
    done: VecDeque<((String, Kind), Arc<Picture>)>,
    failed: HashMap<(String, Kind), String>,
    next_key: u64,
    rng: u64,
}

/// [(env, [shot, ...])] in the file's order, environments without a picture dropped.
pub fn parse_manifest(bytes: &[u8]) -> Option<Vec<(String, Vec<Shot>)>> {
    let m = sj::parse(std::str::from_utf8(bytes).ok()?).ok()?;
    let shots = m.get("shots")?.as_object()?;
    let out: Vec<(String, Vec<Shot>)> = shots
        .iter()
        .map(|(env, list)| {
            let v = list
                .as_array()
                .unwrap_or(&[])
                .iter()
                .filter_map(|s| {
                    Some(Shot {
                        env: env.clone(),
                        large: s.get("large")?.as_str()?.to_owned(),
                        small: s.get("small")?.as_str()?.to_owned(),
                    })
                })
                .collect::<Vec<_>>();
            (env.clone(), v)
        })
        .filter(|(_, v)| !v.is_empty())
        .collect();
    Some(out)
}

/// The window's larger side in CSS px times min(2, devicePixelRatio) over 1100.
pub fn wants_large(w: f32, h: f32, ppp: f32) -> bool {
    w.max(h) * ppp.min(2.0) > 1100.0
}

impl EnvShots {
    fn random(&mut self, n: usize) -> usize {
        if self.first || n <= 1 {
            return 0;
        }
        if self.rng == 0 {
            self.rng = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0x9e37_79b9, |d| d.as_nanos() as u64)
                | 1;
        }
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        let r = self.rng.wrapping_mul(0x2545_f491_4f6c_dd1d);
        ((r >> 11) as f64 / (1u64 << 53) as f64 * n as f64) as usize % n
    }

    pub fn view(&self) -> EnvBgView {
        let layer = |l: &Layer| l.pic.clone().map(|p| (p, l.shown));
        EnvBgView {
            start: self.start.pic.clone().filter(|_| self.start.shown),
            load_on: self.on,
            layers: [layer(&self.layers[0]), layer(&self.layers[1])],
        }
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
            self.env_shots.manifest_req = Some(self.net.get_aside(&url, Cache::Mutable));
            self.event("envShots", json!({"manifest": url}));
        }
    }

    /// LoadingBackground.show: a load starts, or (false) its first frame showed.
    pub(super) fn env_load_show(&mut self, on: bool) {
        let e = &mut self.env_shots;
        e.token += 1;
        let was = e.on;
        e.on = on;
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

    /// LoadingBackground.environment: the pack's picture crossfades in.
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
        let start = self.load.is_none() && self.env_shots.metrics.is_some();
        if start && !self.env_shots.start_shown {
            self.env_pick(true, 0, None);
        }
        self.env_shots.start_shown = start;
        if self.env_shots.random_at.is_some_and(|at| now >= at) {
            self.env_shots.random_at = None;
            let e = &self.env_shots;
            if e.on && e.env.is_none() {
                let token = e.token;
                self.env_pick(false, token, None);
            }
        }
        if let Some(rx) = &self.env_shots.manifest_req {
            if let Ok(r) = rx.try_recv() {
                self.env_shots.manifest_req = None;
                self.env_request_event(&r, "manifest");
                self.env_shots.manifest = Some(
                    r.result
                        .as_ref()
                        .ok()
                        .and_then(|b| parse_manifest(b))
                        .unwrap_or_default(),
                );
            }
        }
        if self.env_shots.manifest.is_some() && !self.env_shots.picks.is_empty() {
            for p in std::mem::take(&mut self.env_shots.picks) {
                self.env_resolve(p);
            }
        }
        self.env_pictures_tick();
    }

    fn env_request_event(&mut self, r: &Reply, what: &str) {
        let url = match &r.target {
            crate::net::Target::Url(u) => u.clone(),
            crate::net::Target::File(p) => p.display().to_string(),
        };
        let (bytes, error) = match &r.result {
            Ok(b) => (Some(b.len()), None),
            Err(e) => (None, Some(e.to_string())),
        };
        let at = self.ms();
        println!(
            "{}",
            json!({"event": "request", "at": (at * 10.0).round() / 10.0, "url": url, "from": r.from, "status": r.status, "ms": (r.ms * 10.0).round() / 10.0, "bytes": bytes, "error": error, "aside": what})
        );
        if self.requests.len() < 300 {
            let size = r
                .result
                .as_ref()
                .map_or_else(|e| json!(e.to_string()), |b| json!(b.len()));
            self.requests.push(json!([
                (at * 10.0).round() / 10.0,
                url,
                r.from,
                (r.ms * 10.0).round() / 10.0,
                size
            ]));
        }
    }

    /// randomShot / shotFor, then showShot (the start page) or place (the loading screen) unless the load moved on.
    fn env_resolve(&mut self, p: PickWait) {
        let Some(m) = &self.env_shots.manifest else {
            return;
        };
        let shot = match &p.env {
            None => {
                if m.is_empty() {
                    None
                } else {
                    let m = m.clone();
                    let e = self.env_shots.random(m.len());
                    let k = self.env_shots.random(m[e].1.len());
                    Some(m[e].1[k].clone())
                }
            }
            Some(env) => {
                let list = m.iter().find(|(n, _)| n == env).map(|(_, v)| v.clone());
                list.map(|v| {
                    let k = self.env_shots.random(v.len());
                    v[k].clone()
                })
            }
        };
        let Some(shot) = shot else {
            if let Some(env) = &p.env {
                self.event("envShots", json!({"none": env}));
            }
            return;
        };
        if p.start {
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
        let e = &self.env_shots;
        if p.token != e.token || (p.env.is_none() && e.env.is_some()) {
            return;
        }
        self.event("envShots", json!({"pick": if p.env.is_some() { "environment" } else { "random" }, "env": shot.env, "large": shot.large, "token": p.token}));
        // place: the back layer gets the picture, then the front flips to it.
        let back = 1 - self.env_shots.front;
        self.env_shots.layers[back].shown = false;
        self.env_show_shot(Some(back), &shot, true);
    }

    /// showShot into a layer (None: the start page's), shown once decoded.
    fn env_show_shot(&mut self, layer: Option<usize>, shot: &Shot, flip: bool) {
        let Some((w, h, ppp)) = self.env_shots.metrics else {
            return;
        };
        let src = format!(
            "{BASE}{}",
            if wants_large(w, h, ppp) {
                &shot.large
            } else {
                &shot.small
            }
        );
        let kind = if layer.is_none() {
            Kind::Start
        } else {
            Kind::Load
        };
        let l = match layer {
            None => &mut self.env_shots.start,
            Some(k) => &mut self.env_shots.layers[k],
        };
        if l.want.as_deref() == Some(src.as_str()) && l.pic.as_ref().is_some_and(|p| p.src == src) {
            l.shown = true;
            if flip {
                self.env_flip(layer.unwrap_or(0));
            }
            return;
        }
        l.want = Some(src.clone());
        self.env_shots.waiters.push(Waiter {
            layer,
            src: src.clone(),
            flip,
        });
        let key = (src.clone(), kind);
        let busy = self
            .env_shots
            .fetching
            .as_ref()
            .is_some_and(|f| f.0 == src && f.1 == kind)
            || self
                .env_shots
                .decoding
                .as_ref()
                .is_some_and(|d| d.0 == src && d.1 == kind);
        if !busy
            && !self.env_shots.queue.contains(&key)
            && !self.env_shots.done.iter().any(|d| d.0 == key)
        {
            self.env_shots.queue.push_back(key);
        }
    }

    fn env_flip(&mut self, back: usize) {
        let e = &mut self.env_shots;
        if back != e.front {
            e.layers[e.front].shown = false;
            e.front = back;
        }
    }

    /// Decoded pictures to their waiters, then the next GET or decode.
    fn env_pictures_tick(&mut self) {
        // A layer that asked for another picture meanwhile doesn't show it.
        let ready: Vec<((String, Kind), Arc<Picture>)> = self
            .env_shots
            .done
            .iter()
            .map(|(k, p)| (k.clone(), p.clone()))
            .collect();
        if !self.env_shots.waiters.is_empty() {
            let waiters = std::mem::take(&mut self.env_shots.waiters);
            let mut keep = Vec::new();
            for w in waiters {
                let kind = if w.layer.is_none() {
                    Kind::Start
                } else {
                    Kind::Load
                };
                let key = (w.src.clone(), kind);
                if let Some((_, pic)) = ready.iter().find(|(k, _)| *k == key) {
                    let l = match w.layer {
                        None => &mut self.env_shots.start,
                        Some(k) => &mut self.env_shots.layers[k],
                    };
                    if l.want.as_deref() == Some(w.src.as_str()) {
                        l.pic = Some(pic.clone());
                        l.shown = true;
                        if w.flip {
                            self.env_flip(w.layer.unwrap_or(0));
                        }
                        self.event("envShots", json!({"shown": w.src, "layer": w.layer.map_or_else(|| json!("start"), |k| json!(k)), "env": pic.env}));
                    }
                } else if self.env_shots.failed.contains_key(&key) {
                    // img.onerror: nothing shows.
                } else {
                    keep.push(w);
                }
            }
            self.env_shots.waiters = keep;
        }
        if let Some((src, kind, rx)) = &self.env_shots.decoding {
            match rx.try_recv() {
                Ok(r) => {
                    let key = (src.clone(), *kind);
                    self.env_shots.decoding = None;
                    match r {
                        Ok(p) => {
                            self.event("envShots", json!({"decoded": key.0, "size": p.image.size, "card": p.card.as_ref().map(|c| c.size)}));
                            self.env_shots.done.push_back((key, Arc::new(p)));
                            while self.env_shots.done.len() > KEEP {
                                self.env_shots.done.pop_front();
                            }
                        }
                        Err(e) => {
                            eprintln!("environment picture {}: {e}", key.0);
                            self.env_shots.failed.insert(key, e);
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.env_shots.decoding = None,
                Err(_) => {}
            }
            return;
        }
        if let Some((src, kind, rx)) = &self.env_shots.fetching {
            let Ok(r) = rx.try_recv() else { return };
            let (src, kind) = (src.clone(), *kind);
            self.env_shots.fetching = None;
            self.env_request_event(&r, "picture");
            match r.result {
                Ok(bytes) => {
                    self.env_shots.next_key += 1;
                    let key = self.env_shots.next_key;
                    let (w, h, _) = self.env_shots.metrics.unwrap_or((1066.0, 666.0, 1.5));
                    let env = self
                        .env_shots
                        .manifest
                        .as_ref()
                        .and_then(|m| {
                            m.iter()
                                .find(|(_, v)| {
                                    v.iter().any(|s| {
                                        src.ends_with(&format!("/{}", s.large))
                                            || src.ends_with(&format!("/{}", s.small))
                                    })
                                })
                                .map(|(n, _)| n.clone())
                        })
                        .unwrap_or_default();
                    let (tx, rx) = std::sync::mpsc::channel();
                    let s2 = src.clone();
                    let _ = std::thread::Builder::new()
                        .name("env picture".into())
                        .spawn(move || {
                            let _ = tx.send(make_picture(key, &s2, env, &bytes, kind, w, h));
                        });
                    self.env_shots.decoding = Some((src, kind, rx));
                }
                Err(e) => {
                    self.env_shots.failed.insert((src, kind), e.to_string());
                }
            }
            return;
        }
        if let Some((src, kind)) = self.env_shots.queue.pop_front() {
            let rx = self.net.get_aside(&src, Cache::Immutable);
            self.event("envShots", json!({"get": src}));
            self.env_shots.fetching = Some((src, kind, rx));
        }
    }
}

/// The decoded WebP with its kind's CSS filters baked in.
fn make_picture(
    key: u64,
    src: &str,
    env: String,
    bytes: &[u8],
    kind: Kind,
    w: f32,
    h: f32,
) -> Result<Picture, String> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let (iw, ih) = (img.width() as usize, img.height() as usize);
    if iw == 0 || ih == 0 {
        return Err("an empty picture".into());
    }
    let mut px: Vec<f32> = img.as_raw().iter().map(|&b| b as f32).collect();
    let mut card = None;
    match kind {
        Kind::Load => {
            for p in px.chunks_exact_mut(4) {
                for c in &mut p[..3] {
                    *c *= LOAD_BRIGHTNESS;
                }
            }
        }
        Kind::Start => {
            // CSS px per picture px: object-fit cover of the window plus 24 px on each side.
            let s = ((w + 2.0 * START_INSET) / iw as f32).max((h + 2.0 * START_INSET) / ih as f32);
            gaussian(&mut px, iw, ih, START_BLUR / s);
            for p in px.chunks_exact_mut(4) {
                for c in &mut p[..3] {
                    *c *= START_BRIGHTNESS;
                }
                saturate(p, START_SATURATE);
            }
            // The card's backdrop at half size; the flat overlay commutes with the blur.
            let (hw, hh) = (iw.div_ceil(2), ih.div_ceil(2));
            let mut half = vec![0f32; hw * hh * 4];
            for y in 0..hh {
                for x in 0..hw {
                    for c in 0..3 {
                        let mut sum = 0.0;
                        let mut n = 0.0;
                        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            let (sx, sy) = ((2 * x + dx).min(iw - 1), (2 * y + dy).min(ih - 1));
                            sum += px[(sy * iw + sx) * 4 + c];
                            n += 1.0;
                        }
                        half[(y * hw + x) * 4 + c] = sum / n;
                    }
                    half[(y * hw + x) * 4 + 3] = 255.0;
                }
            }
            gaussian(&mut half, hw, hh, GLASS_BLUR / s / 2.0);
            let a = START_OVERLAY[3];
            for p in half.chunks_exact_mut(4) {
                for (c, o) in p[..3].iter_mut().zip(START_OVERLAY) {
                    *c = *c * (1.0 - a) + o * a;
                }
                saturate(p, GLASS_SATURATE);
            }
            card = Some(Arc::new(to_image(&half, hw, hh)));
        }
    }
    Ok(Picture {
        key,
        src: src.to_owned(),
        env,
        image: Arc::new(to_image(&px, iw, ih)),
        card,
    })
}

/// The open box's backdrop where no picture shows (blurring a flat colour keeps it).
pub fn card_base() -> [u8; 3] {
    let a = START_OVERLAY[3];
    let mut p = [0f32; 4];
    for c in 0..3 {
        p[c] = START_BACK[c] as f32 * (1.0 - a) + START_OVERLAY[c] * a;
    }
    saturate(&mut p, GLASS_SATURATE);
    [
        p[0].round().clamp(0.0, 255.0) as u8,
        p[1].round().clamp(0.0, 255.0) as u8,
        p[2].round().clamp(0.0, 255.0) as u8,
    ]
}

fn to_image(px: &[f32], w: usize, h: usize) -> egui::ColorImage {
    let bytes: Vec<u8> = px
        .iter()
        .map(|v| v.round().clamp(0.0, 255.0) as u8)
        .collect();
    egui::ColorImage::from_rgba_unmultiplied([w, h], &bytes)
}

/// CSS saturate(s) (the feColorMatrix saturate matrix) on encoded values, clamped.
pub fn saturate(p: &mut [f32], s: f32) {
    let (r, g, b) = (p[0], p[1], p[2]);
    p[0] = ((0.213 + 0.787 * s) * r + (0.715 - 0.715 * s) * g + (0.072 - 0.072 * s) * b)
        .clamp(0.0, 255.0);
    p[1] = ((0.213 - 0.213 * s) * r + (0.715 + 0.285 * s) * g + (0.072 - 0.072 * s) * b)
        .clamp(0.0, 255.0);
    p[2] = ((0.213 - 0.213 * s) * r + (0.715 - 0.715 * s) * g + (0.072 + 0.928 * s) * b)
        .clamp(0.0, 255.0);
}

/// Three box blurs per axis on RGB, as Skia blurs a large sigma; edges clamped.
pub fn gaussian(px: &mut [f32], w: usize, h: usize, sigma: f32) {
    if sigma < 0.3 {
        return;
    }
    for r in box_radii(sigma) {
        let mut tmp = vec![0f32; px.len()];
        box_pass(px, &mut tmp, w, h, r, true);
        box_pass(&tmp, px, w, h, r, false);
    }
}

/// Their variances add up to sigma^2.
pub fn box_radii(sigma: f32) -> [usize; 3] {
    let n = 3.0f32;
    let ideal = (12.0 * sigma * sigma / n + 1.0).sqrt();
    let mut wl = ideal.floor() as i64;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wl = wl.max(1);
    let wu = wl + 2;
    let m = ((12.0 * sigma * sigma - n * (wl * wl) as f32 - 4.0 * n * wl as f32 - 3.0 * n)
        / (-4.0 * wl as f32 - 4.0))
        .round() as i64;
    let r = |k: i64| (((if k < m { wl } else { wu }) - 1) / 2) as usize;
    [r(0), r(1), r(2)]
}

fn box_pass(src: &[f32], dst: &mut [f32], w: usize, h: usize, r: usize, horizontal: bool) {
    let (len, lines) = if horizontal { (w, h) } else { (h, w) };
    let idx = |line: usize, i: usize| {
        if horizontal {
            (line * w + i) * 4
        } else {
            (i * w + line) * 4
        }
    };
    let norm = 1.0 / (2 * r + 1) as f32;
    for line in 0..lines {
        for c in 0..3 {
            let at = |i: isize| src[idx(line, i.clamp(0, len as isize - 1) as usize) + c];
            let mut sum: f32 = (-(r as isize)..=r as isize).map(at).sum();
            for i in 0..len {
                dst[idx(line, i) + c] = sum * norm;
                sum += at(i as isize + r as isize + 1) - at(i as isize - r as isize);
            }
        }
        for i in 0..len {
            dst[idx(line, i) + 3] = src[idx(line, i) + 3];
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

    #[test]
    fn filters() {
        // The boxes' variances add up to sigma^2 within a box's step.
        for sigma in [1.0f32, 4.0, 9.07, 27.0] {
            let v: f32 = box_radii(sigma)
                .iter()
                .map(|&r| (((2 * r + 1) * (2 * r + 1)) as f32 - 1.0) / 12.0)
                .sum();
            assert!(
                (v - sigma * sigma).abs() <= 2.0 * sigma + 2.0,
                "{sigma}: {v}"
            );
        }
        let mut flat = vec![100f32; 16 * 8 * 4];
        gaussian(&mut flat, 16, 8, 3.0);
        assert!(flat.iter().all(|v| (v - 100.0).abs() < 1e-3));
        let mut p = [200.0, 50.0, 10.0, 255.0];
        saturate(&mut p, 1.0);
        assert!(
            (p[0] - 200.0).abs() < 1e-3 && (p[1] - 50.0).abs() < 1e-3 && (p[2] - 10.0).abs() < 1e-3
        );
        let mut g = [80.0, 80.0, 80.0, 255.0];
        saturate(&mut g, 1.5);
        assert!(g[..3].iter().all(|v| (v - 80.0).abs() < 1e-2));
        // (12, 11, 20) under rgba(5, 5, 10, 0.5), saturated 150 %.
        assert_eq!(card_base(), [8, 8, 18]);
    }
}
