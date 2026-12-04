//! web/cinema.js's pure parts: the config, the scene, the screen, the video's sources, the target video time, and the
//! per-frame aspect / still / fades and the sync policy that drives a video element toward the target (paused: an
//! exact seek; playing: a seek ahead by the learned lag, else the rate nudged).
//! Cinema / BeatSaberTheater's rules as cinema.js ports them (the mod is GPL-3.0; cinema.js names its sources).

use bsr_shell_core::json::Json;
use bsr_shell_core::json::js_round;
use bsr_shell_core::sources::encode_component;

pub const CONFIG_NAMES: [&str; 2] = ["cinema-video.json", "theater-video.json"];
/// CustomVideoPlayer.MAX_BRIGHTNESS.
pub const MAX_BRIGHTNESS: f64 = 0.92;
pub const FADE_IN: f64 = 0.4;
pub const FADE_OUT: f64 = 1.0;
/// BeatLeader's YouTube proxy: GET <PROXY><videoId>?quality=<height> answers an MP4 (H.264, no audio).
pub const PROXY: &str = "https://ytproxy.beatleader.pro/";
pub const SEEK_ERROR: f64 = 0.25;
pub const JUMP: f64 = 0.3;
pub const SEEK_GAP: f64 = 1.5;
pub const NUDGE_ON: f64 = 0.008;
pub const NUDGE_OFF: f64 = 0.004;
pub const NUDGE_MAX: f64 = 0.05;
pub const FILE_SEEK_LAG: f64 = 0.05;
pub const PROXY_SEEK_LAG: f64 = 0.6;
pub const LEAD: f64 = 0.01;
pub const PRELOAD_AHEAD: f64 = 5.0;
pub const ASPECT_WAIT: f64 = 2000.0;
pub const RETRY_MS: f64 = 1500.0;

/// Position, rotation, height, curvature (None: auto).
type Placement = ([f64; 3], [f64; 3], f64, Option<f64>);
/// Placement.SoloGameplayPlacement / GetDefaultEnvironmentPlacement.
const DEFAULT_PLACEMENT: Placement = ([0.0, 12.4, 67.8], [-7.0, 0.0, 0.0], 25.0, None);
const SCREEN_LIGHTS: [(&str, [f64; 2]); 3] = [("BillieEnvironment", [1.2, 42.0]), ("BTSEnvironment", [1.6, 55.0]), ("LizzoEnvironment", [1.0, 42.0])];
const ENVIRONMENT_PLACEMENTS: [(&str, Placement); 13] = [
    ("LinkinParkEnvironment", ([0.0, 6.2, 52.7], [0.0, 0.0, 0.0], 16.0, Some(0.0))),
    ("BTSEnvironment", ([0.0, 12.4, 80.0], [-7.0, 0.0, 0.0], 25.0, None)),
    ("OriginsEnvironment", ([0.0, 12.4, 66.7], [-7.0, 0.0, 0.0], 25.0, None)),
    ("KaleidoscopeEnvironment", ([0.0, -0.5, 35.0], [0.0, 0.0, 0.0], 12.0, None)),
    ("InterscopeEnvironment", ([0.0, 6.3, 37.0], [0.0, 0.0, 0.0], 12.5, None)),
    ("CrabRaveEnvironment", ([0.0, 5.46, 40.0], [-5.0, 0.0, 0.0], 13.0, None)),
    ("MonstercatEnvironment", ([0.0, 5.46, 40.0], [-5.0, 0.0, 0.0], 13.0, None)),
    ("SkrillexEnvironment", ([0.0, 1.5, 40.0], [0.0, 0.0, 0.0], 12.0, None)),
    ("WeaveEnvironment", ([0.0, 1.5, 21.0], [0.0, 0.0, 0.0], 4.3, Some(0.0))),
    ("PyroEnvironment", ([0.0, 12.0, 60.0], [0.0, 0.0, 0.0], 24.0, Some(0.0))),
    ("EDMEnvironment", ([0.0, 1.5, 25.0], [0.0, 0.0, 0.0], 8.0, None)),
    ("LizzoEnvironment", ([0.0, 8.0, 63.0], [0.0, 0.0, 0.0], 16.0, None)),
    ("Dragons2Environment", ([0.0, 5.8, 67.0], [0.0, 0.0, 0.0], 33.0, None)),
];
/// PlaybackManagerPatchEventMapper.SceneTransitionCalled's environmentWhitelist.
const WHITELIST: [&str; 17] = ["BigMirrorEnvironment", "OriginsEnvironment", "BTSEnvironment", "KDAEnvironment", "RocketEnvironment", "DragonsEnvironment", "Dragons2Environment", "LinkinParkEnvironment", "KaleidoscopeEnvironment", "GlassDesertEnvironment", "MonstercatEnvironment", "CrabRaveEnvironment", "SkrillexEnvironment", "WeaveEnvironment", "PyroEnvironment", "EDMEnvironment", "LizzoEnvironment"];

/// A finite number, else `d`.
fn num(v: Option<&Json>, d: f64) -> f64 {
    num_opt(v).unwrap_or(d)
}

fn num_opt(v: Option<&Json>) -> Option<f64> {
    match v {
        Some(Json::Num(n)) if n.is_finite() => Some(*n),
        _ => None,
    }
}

fn clamp(v: f64, a: f64, b: f64) -> f64 {
    b.min(a.max(v))
}

/// JS `v != null`.
fn present(v: Option<&Json>) -> bool {
    !matches!(v, None | Some(Json::Null))
}

/// JS `typeof v === 'object'` for a non-null value: arrays count.
fn is_object(v: Option<&Json>) -> bool {
    matches!(v, Some(Json::Obj(_) | Json::Arr(_)))
}

/// An object's x / y / z (an array's are 0).
fn vec3(v: Option<&Json>) -> Option<[f64; 3]> {
    is_object(v).then(|| {
        let v = v.unwrap();
        [num(v.get("x"), 0.0), num(v.get("y"), 0.0), num(v.get("z"), 0.0)]
    })
}

fn arr3(v: [f64; 3]) -> Json {
    Json::Arr(v.iter().map(|x| Json::Num(*x)).collect())
}

/// TheaterFileHelpers.ReplaceIllegalFilesystemChars.
pub fn file_safe(s: &str) -> String {
    s.chars().map(|c| if "<>:\"/\\|?*.".contains(c) || (c as u32) < 0x20 { '_' } else { c }).collect()
}

fn percent_decode(s: &str, plus: bool) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    let hex = |x: &u8| (*x as char).to_digit(16);
    while i < b.len() {
        let c = b[i];
        if c == b'%' {
            if let (Some(h), Some(l)) = (b.get(i + 1).and_then(hex), b.get(i + 2).and_then(hex)) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(if plus && c == b'+' { b' ' } else { c });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// (hostname, pathname, search without '?') as `new URL()` gives them for the forms cinema.js reads; None when not an
/// absolute URL. Special schemes take an authority after any slashes / backslashes; others only after "//".
fn url_parts(url: &str) -> Option<(String, String, String)> {
    let url = url.trim_matches(|c: char| c <= ' ');
    let colon = url.find(':')?;
    let scheme = &url[..colon];
    if scheme.is_empty() || !scheme.chars().next()?.is_ascii_alphabetic() || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
        return None;
    }
    let scheme = scheme.to_ascii_lowercase();
    let special = ["http", "https", "ws", "wss", "ftp", "file"].contains(&scheme.as_str());
    let mut rest: String = url[colon + 1..].chars().filter(|c| *c != '\t' && *c != '\n' && *c != '\r').collect();
    if special {
        rest = rest.replace('\\', "/");
    }
    let (before_frag, _) = rest.split_once('#').unwrap_or((&rest, ""));
    let (before_q, query) = before_frag.split_once('?').unwrap_or((before_frag, ""));
    let (host, path) = if special {
        let a = before_q.trim_start_matches('/');
        let (auth, path) = a.find('/').map_or((a, ""), |i| (&a[..i], &a[i..]));
        if auth.is_empty() && scheme != "file" {
            return None;
        }
        (auth.to_owned(), if path.is_empty() { "/".to_owned() } else { path.to_owned() })
    } else if let Some(a) = before_q.strip_prefix("//") {
        let (auth, path) = a.find('/').map_or((a, ""), |i| (&a[..i], &a[i..]));
        (auth.to_owned(), path.to_owned())
    } else {
        (String::new(), before_q.to_owned())
    };
    // Userinfo and port off; a special scheme's host percent-decoded and lowercased.
    let host = host.rsplit_once('@').map_or(host.as_str(), |(_, h)| h).to_owned();
    let host = if host.starts_with('[') { host.split_once(']').map_or(host.clone(), |(h, _)| format!("{h}]")) } else { host.split(':').next().unwrap_or("").to_owned() };
    let host = if special { percent_decode(&host, false).to_lowercase() } else { host };
    Some((host, path, query.to_owned()))
}

/// URLSearchParams(search).get(key).
fn search_get(query: &str, key: &str) -> Option<String> {
    query.split('&').filter(|p| !p.is_empty()).find_map(|p| {
        let (k, v) = p.split_once('=').unwrap_or((p, ""));
        (percent_decode(k, true) == key).then(|| percent_decode(v, true))
    })
}

/// The video id of a watch?v=, youtu.be/, /embed/, /shorts/, /live/ or /v/ URL.
pub fn youtube_id(url: &str) -> Option<String> {
    let (host, path, query) = url_parts(url)?;
    let host = host.strip_prefix("www.").or_else(|| host.strip_prefix("m.")).unwrap_or(&host).to_owned();
    if host == "youtu.be" {
        let id = path.get(1..).unwrap_or("").split('/').next().unwrap_or("");
        return (!id.is_empty()).then(|| id.to_owned());
    }
    let yt = ["youtube.com", "youtube-nocookie.com"].iter().any(|d| host == *d || host.ends_with(&format!(".{d}")));
    if yt {
        if let Some(v) = search_get(&query, "v").filter(|v| !v.is_empty()) {
            return Some(v);
        }
        for p in ["/embed/", "/shorts/", "/live/", "/v/"] {
            if let Some(rest) = path.strip_prefix(p) {
                let id = rest.split(['/', '?', '#']).next().unwrap_or("");
                return (!id.is_empty()).then(|| id.to_owned());
            }
        }
    }
    None
}

/// An http(s) URL of a .mp4 / .webm / .m4v / .mov / .ogv file.
pub fn is_media_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("http://").or_else(|| lower.strip_prefix("https://")) else { return false };
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    let head = &rest[..end];
    // The page's regex: [^?#]+\.ext, so the dot is not the first character.
    ["mp4", "webm", "m4v", "mov", "ogv"].iter().any(|e| head.len() > e.len() + 1 && head.ends_with(&format!(".{e}")))
}

/// Ok(None) when the JSON is no object (arrays count as objects); Err when it is no JSON.
pub fn parse_config(bytes: &[u8]) -> Result<Option<Json>, String> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let c = bsr_shell_core::json::parse(text)?;
    Ok(matches!(c, Json::Obj(_) | Json::Arr(_)).then_some(c))
}

/// VideoConfig.EnvironmentModified.
pub fn environment_modified(c: &Json) -> bool {
    c.get("environment").and_then(Json::as_array).is_some_and(|a| !a.is_empty()) || c.get("screenPosition").is_some_and(Json::truthy) || present(c.get("screenHeight"))
}

/// The scene the video plays in.
pub fn cinema_scene(config: &Json, map_scene: &str, overrides: bool, big_mirror: bool) -> String {
    if !overrides {
        return map_scene.to_owned();
    }
    if let Some(e) = config.get("environmentName").filter(|v| v.truthy()) {
        return e.to_js_string();
    }
    if environment_modified(config) || !big_mirror {
        return map_scene.to_owned();
    }
    if WHITELIST.contains(&map_scene) { map_scene.to_owned() } else { "BigMirrorEnvironment".to_owned() }
}

/// The config's colorCorrection with ScreenManager's clamps.
pub fn cc_of(config: &Json) -> Option<Json> {
    let cc = config.get("colorCorrection").filter(|v| is_object(Some(v)))?;
    let f = |k: &str, lo: f64, hi: f64, d: f64| Json::Num(clamp(num(cc.get(k), d), lo, hi));
    Some(Json::Obj(vec![
        ("brightness".into(), f("brightness", 0.0, 2.0, 1.0)),
        ("contrast".into(), f("contrast", 0.0, 5.0, 1.0)),
        ("saturation".into(), f("saturation", 0.0, 5.0, 1.0)),
        ("hue".into(), f("hue", -360.0, 360.0, 0.0)),
        ("exposure".into(), f("exposure", 0.0, 5.0, 1.0)),
        ("gamma".into(), f("gamma", 0.0, 5.0, 1.0)),
    ]))
}

/// PluginConfig's CurvedScreen, TransparencyEnabled, CornerRoundness (0..1).
#[derive(Clone, Copy, Debug)]
pub struct ScreenOptions {
    pub curved: bool,
    pub transparent: bool,
    pub roundness: f64,
}

impl Default for ScreenOptions {
    fn default() -> ScreenOptions {
        ScreenOptions { curved: true, transparent: true, roundness: 0.0 }
    }
}

/// The JSON for the player's set_cinema_screen, keys in the page's order.
pub fn screen_of(config: &Json, scene: &str, aspect: f64, cc: Option<&Json>, o: ScreenOptions) -> Json {
    let d = ENVIRONMENT_PLACEMENTS.iter().find(|(n, _)| *n == scene).map_or(DEFAULT_PLACEMENT, |(_, p)| *p);
    let height = num(config.get("screenHeight"), d.2);
    let has_vignette = config.get("vignette").is_some_and(Json::truthy) && is_object(config.get("vignette"));
    let empty = Json::Obj(Vec::new());
    let v = if has_vignette { config.get("vignette").unwrap() } else { &empty };
    let kind = v.get("type").filter(|t| t.truthy()).map_or(String::new(), Json::to_js_string).to_lowercase();
    let round = !has_vignette && o.roundness > 0.0;
    let vignette = if round {
        vec![Json::Bool(true), Json::Num(1.0 - clamp(o.roundness, 0.0, 1.0)), Json::Num(0.02)]
    } else {
        vec![Json::Bool(kind == "oval" || kind == "elliptical" || kind == "ellipse"), Json::Num(clamp(num(v.get("radius"), 1.0), 0.0, 1.0)), Json::Num(clamp(num(v.get("softness"), 0.005), 0.0, 1.0))]
    };
    let curvature = if present(config.get("screenCurvature")) { num_opt(config.get("screenCurvature")) } else { d.3 };
    let curvature = if curvature.is_none() && !o.curved { Some(0.0) } else { curvature };
    let subsurfaces = present(config.get("screenSubsurfaces")).then(|| js_round(num(config.get("screenSubsurfaces"), 32.0)));
    let transparency = config.get("transparency");
    let body = transparency == Some(&Json::Bool(false)) || (!present(transparency) && !o.transparent);
    let additional = config.get("additionalScreens").and_then(Json::as_array).map_or(Vec::new(), |a| {
        a.iter()
            .map(|e| {
                let e = if is_object(Some(e)) { e } else { &empty };
                Json::Arr(vec![arr3(vec3(e.get("position")).unwrap_or([0.0; 3])), arr3(vec3(e.get("rotation")).unwrap_or([0.0; 3])), arr3(vec3(e.get("scale")).unwrap_or([1.0; 3]))])
            })
            .collect()
    });
    let light = SCREEN_LIGHTS.iter().find(|(n, _)| *n == scene).map_or([2.0, 15.0], |(_, l)| *l);
    let opt = |v: Option<f64>| v.map_or(Json::Null, Json::Num);
    Json::Obj(vec![
        ("position".into(), arr3(vec3(config.get("screenPosition")).unwrap_or(d.0))),
        ("rotation".into(), arr3(vec3(config.get("screenRotation")).unwrap_or(d.1))),
        ("height".into(), Json::Num(height)),
        ("width".into(), Json::Num(height * aspect)),
        ("curvature".into(), opt(curvature)),
        ("subsurfaces".into(), opt(subsurfaces)),
        ("curveY".into(), Json::Bool(config.get("curveYAxis") == Some(&Json::Bool(true)))),
        ("vignette".into(), Json::Arr(vignette)),
        ("body".into(), Json::Bool(body)),
        ("cc".into(), cc.cloned().unwrap_or(Json::Null)),
        ("additional".into(), Json::Arr(additional)),
        ("bloom".into(), Json::Num(clamp(num(config.get("bloom"), 1.0), 0.0, 2.0))),
        ("light".into(), Json::Arr(light.iter().map(|x| Json::Num(*x)).collect())),
    ])
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// The viewer's own copy beside a local map: the file names tried in order.
    Local(Vec<String>),
    /// The proxy URL at the quality.
    Youtube { id: String, url: String },
    File(String),
}

/// The sources to try, in order: the local copies (a local map only), the YouTube id (`videoID`, else a YouTube
/// `videoUrl`) through the proxy, else a direct media URL. `quality`: cinemaQuality, 720 unless 1080 / 480.
pub fn sources_of(config: &Json, local: bool, quality: &Json) -> Vec<Source> {
    sources_with(config, local, quality, &DebugParams::default())
}

/// ?cinemaVideo= (the only source: a URL or a local path), ?cinemaYt= (replaces the config's YouTube id),
/// ?cinemaProxy= (replaces PROXY).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DebugParams {
    pub video: Option<String>,
    pub yt: Option<String>,
    pub proxy: Option<String>,
}

pub fn sources_with(config: &Json, local: bool, quality: &Json, debug: &DebugParams) -> Vec<Source> {
    if let Some(v) = debug.video.as_ref().filter(|v| !v.is_empty()) {
        return vec![Source::File(v.clone())];
    }
    let mut out = Vec::new();
    if local {
        let base = [config.get("title"), config.get("videoID")].into_iter().flatten().find(|v| v.truthy()).map_or("video".to_owned(), Json::to_js_string);
        let mut names: Vec<String> = config.get("videoFile").filter(|v| v.truthy()).map(Json::to_js_string).into_iter().collect();
        names.extend([".mp4", ".webm", ".vp9.mp4"].iter().map(|e| file_safe(&base) + e));
        out.push(Source::Local(names));
    }
    let url = config.get("videoUrl").and_then(Json::as_str);
    let id = config.get("videoID").and_then(Json::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).or_else(|| url.and_then(youtube_id));
    let q = quality.to_js_string();
    let q = if ["1080", "720", "480"].contains(&q.as_str()) { q } else { "720".into() };
    let id = id.map(|i| debug.yt.clone().filter(|y| !y.is_empty()).unwrap_or(i));
    let proxy = debug.proxy.as_deref().filter(|p| !p.is_empty()).unwrap_or(PROXY);
    if let Some(id) = id {
        let url = format!("{proxy}{}?quality={q}", encode_component(&id));
        out.push(Source::Youtube { id, url });
    } else if let Some(u) = url.filter(|u| is_media_url(u)) {
        out.push(Source::File(u.to_owned()));
    }
    out
}

/// The video time for song time `t`. `user_ms`: the viewer's offset for this map; `duration`: 0 when unknown.
pub fn target(config: &Json, t: f64, user_ms: f64, duration: f64) -> f64 {
    let mut v = t * num(config.get("playbackSpeed"), 1.0) + (num(config.get("offset"), 0.0) + user_ms) / 1000.0;
    if config.get("loop") == Some(&Json::Bool(true)) && duration > 0.0 {
        v = ((v % duration) + duration) % duration;
    }
    v
}

/// The source's length (`source` s, unless broken), else the config's `duration`.
pub fn duration_of(config: &Json, source: f64, broken: bool) -> f64 {
    let d = if broken { 0.0 } else { source };
    if d > 0.0 { d } else { num(config.get("duration"), 0.0) }
}

/// endVideoAt, else the length unless it loops; infinite when unknown.
pub fn end_of(config: &Json, duration: f64) -> f64 {
    if present(config.get("endVideoAt")) {
        num(config.get("endVideoAt"), f64::INFINITY)
    } else if config.get("loop") == Some(&Json::Bool(true)) {
        f64::INFINITY
    } else if duration > 0.0 {
        duration
    } else {
        f64::INFINITY
    }
}

/// cinemaOffsets[upper-case hash], ms.
pub fn user_offset(offsets: &Json, hash: Option<&str>) -> f64 {
    hash.map_or(0.0, |h| num(offsets.get(&h.to_uppercase()), 0.0))
}

/// The video element (natively the app's decoder) as the sync rules see it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    /// Through the proxy: picks the default seek lag.
    pub youtube: bool,
    pub ready: bool,
    pub playing: bool,
    pub seeking: bool,
    pub ended: bool,
    /// readyState >= 3 (HAVE_FUTURE_DATA).
    pub buffered: bool,
    pub preload_auto: bool,
    pub time: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    PreloadAuto,
    Play,
    Pause,
    Seek(f64),
    Rate(f64),
}

/// The thumbnail shown before the first frame; `Image` carries its aspect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Still {
    Off,
    Loading,
    None,
    Image(f64),
}

#[derive(Clone, Debug)]
pub struct FrameIn {
    /// Song time, playing, speed.
    pub t: f64,
    pub playing: bool,
    pub speed: f64,
    /// performance.now(), ms.
    pub now: f64,
    /// Failed and waiting for its retry, or ended for good.
    pub broken: bool,
    /// Once the metadata is in.
    pub aspect: Option<f64>,
    pub still: Still,
    /// The still is in the engine for the current aspect.
    pub still_ready: bool,
    /// A video frame was copied to the engine since the source started.
    pub framed: bool,
    pub duration: f64,
    pub user_ms: f64,
    pub element: Element,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FrameOut {
    /// The new aspect when it changed (the screen is placed again).
    pub placed: Option<f64>,
    pub want_frames: bool,
    /// The caller copies the still, then reports `still_ready`.
    pub want_still: bool,
    pub still_shown: bool,
    pub brightness: f64,
    pub target: f64,
    pub acts: Vec<Act>,
}

/// Per-source state of the frame / sync rules.
#[derive(Clone, Debug, Default)]
pub struct Sync {
    pub started_at: f64,
    pub aspect: Option<f64>,
    pub fade: f64,
    pub still_shown: bool,
    seek_lag: Vec<f64>,
    last_seek: f64,
    check_seek: Option<(f64, f64)>,
    prev_target: Option<f64>,
    prev_wall: Option<f64>,
    prev_playing: bool,
    nudge: i32,
}

impl Sync {
    pub fn new(now: f64) -> Sync {
        Sync { started_at: now, last_seek: f64::NEG_INFINITY, ..Default::default() }
    }

    /// A retry's new element: the seek state is forgotten.
    pub fn reopened(&mut self) {
        self.last_seek = f64::NEG_INFINITY;
        self.prev_target = None;
        self.check_seek = None;
    }

    pub fn frame(&mut self, config: &Json, youtube: bool, i: &FrameIn) -> FrameOut {
        let now = i.now;
        let still_aspect = match i.still {
            Still::Image(a) => Some(a),
            _ => None,
        };
        let aspect = if !i.broken && i.aspect.is_some() {
            i.aspect
        } else if i.broken || now - self.started_at > ASPECT_WAIT {
            match (still_aspect, i.still) {
                (Some(a), _) => Some(a),
                (None, Still::Loading) => None,
                _ => Some(16.0 / 9.0),
            }
        } else {
            None
        };
        let mut placed = None;
        if let Some(a) = aspect {
            if Some(a) != self.aspect {
                self.aspect = Some(a);
                placed = Some(a);
            }
        }
        let v = target(config, i.t, i.user_ms, i.duration);
        let end = end_of(config, i.duration);
        let visible = v >= 0.0 && v < end;
        let want_frames = visible && self.aspect.is_some();
        let framed = !i.broken && i.framed;
        let want_still = !framed && self.aspect.is_some() && youtube && still_aspect.is_some();
        let still_on = want_still && i.still_ready;
        let shows = visible && self.aspect.is_some() && (framed || still_on);
        self.still_shown = still_on;
        let dt = self.prev_wall.map_or(0.0, |p| (now - p) / 1000.0);
        if !shows {
            self.fade = 0.0;
        } else if i.playing && (still_on || i.element.playing) {
            self.fade = (self.fade + dt / FADE_IN).min(1.0);
        } else if !i.playing && self.fade == 0.0 {
            self.fade = 1.0;
        }
        let out = if end.is_finite() { clamp((end - v) / FADE_OUT, 0.0, 1.0) } else { 1.0 };
        let brightness = if shows { MAX_BRIGHTNESS * self.fade * out } else { 0.0 };
        let acts = if i.broken { Vec::new() } else { self.sync(config, &i.element, v, visible, i.playing, i.speed, now, end) };
        self.prev_wall = Some(now);
        FrameOut { placed, want_frames, want_still, still_shown: still_on, brightness, target: v, acts }
    }

    #[allow(clippy::too_many_arguments)]
    fn sync(&mut self, config: &Json, s: &Element, v: f64, visible: bool, playing: bool, speed: f64, now: f64, end: f64) -> Vec<Act> {
        let mut acts = Vec::new();
        if v > -PRELOAD_AHEAD && v < end && !s.preload_auto {
            acts.push(Act::PreloadAuto);
        }
        if !s.ready {
            return acts;
        }
        let base = num(config.get("playbackSpeed"), 1.0) * speed;
        let jumped = match (self.prev_target, self.prev_wall) {
            (Some(pt), Some(pw)) => (v - pt - (now - pw) / 1000.0 * base * if self.prev_playing { 1.0 } else { 0.0 }).abs() > JUMP,
            _ => false,
        };
        self.prev_target = Some(v);
        self.prev_playing = playing;
        if !visible {
            if v < 0.0 && v > -LEAD && playing {
                acts.push(Act::Rate(base));
                acts.push(Act::Play);
                return acts;
            }
            if v >= 0.0 && s.ended {
                return acts;
            }
            acts.push(Act::Pause);
            let rest = if v < 0.0 { 0.0 } else { v.min(end) };
            if !s.seeking && (s.time - rest).abs() > 0.05 {
                acts.push(Act::Seek(rest));
            }
            return acts;
        }
        if !playing {
            acts.push(Act::Pause);
            if (s.time - v).abs() > 0.04 || jumped {
                acts.push(Act::Seek(v));
            }
            return acts;
        }
        let ended = s.ended;
        if !ended {
            acts.push(Act::Play);
        }
        if s.seeking {
            return acts;
        }
        let err = s.time - v;
        if let Some((at, lag)) = self.check_seek {
            if now >= at && !jumped {
                if s.playing && s.buffered {
                    self.seek_lag.push(clamp(lag - err / base.max(0.05), 0.0, 3.0));
                    if self.seek_lag.len() > 5 {
                        self.seek_lag.remove(0);
                    }
                }
                self.check_seek = None;
            }
        }
        if (err.abs() > SEEK_ERROR || jumped || ended) && now / 1000.0 - self.last_seek > if jumped || ended { 0.2 } else { SEEK_GAP } {
            let mut lags = self.seek_lag.clone();
            lags.sort_by(f64::total_cmp);
            let lag = if lags.is_empty() { if s.youtube { PROXY_SEEK_LAG } else { FILE_SEEK_LAG } } else { lags[lags.len() >> 1] };
            acts.push(Act::Seek(v + clamp(lag, 0.0, 3.0) * base));
            self.last_seek = now / 1000.0;
            self.check_seek = Some((now + 1500.0, clamp(lag, 0.0, 3.0)));
            acts.push(Act::Rate(base));
            return acts;
        }
        if err.abs() > NUDGE_ON {
            self.nudge = if err > 0.0 { -1 } else { 1 };
        } else if err.abs() < NUDGE_OFF {
            self.nudge = 0;
        }
        let step = clamp(err.abs(), 0.002, NUDGE_MAX) * base.max(0.25);
        acts.push(Act::Rate(base * (1.0 + (f64::from(self.nudge) * step) / base.max(0.25))));
        acts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(youtube_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=5").as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(youtube_id("https://youtu.be/abc123?si=x").as_deref(), Some("abc123"));
        assert_eq!(youtube_id("https://m.youtube.com/shorts/xyz").as_deref(), Some("xyz"));
        assert_eq!(youtube_id("youtube.com/watch?v=x"), None);
        assert!(is_media_url("https://example.com/a/b.MP4?x=1"));
        assert!(!is_media_url("https://example.com/a.mp4x"));
        assert_eq!(encode_component("a b/é"), "a%20b%2F%C3%A9");
        assert_eq!(file_safe("A: b.c?"), "A_ b_c_");
    }

    #[test]
    fn debug_sources() {
        let config = bsr_shell_core::json::parse(r#"{"videoID":"abc","videoUrl":"https://www.youtube.com/watch?v=abc"}"#).unwrap();
        let q = Json::str("1080");
        let yt = |url: &str| Source::Youtube { id: url.split('/').next_back().unwrap().split('?').next().unwrap().to_owned(), url: url.to_owned() };
        assert_eq!(sources_of(&config, false, &q), vec![yt("https://ytproxy.beatleader.pro/abc?quality=1080")]);
        let d = |video: Option<&str>, y: Option<&str>, proxy: Option<&str>| DebugParams { video: video.map(str::to_owned), yt: y.map(str::to_owned), proxy: proxy.map(str::to_owned) };
        // A test video is the only source, even beside a local map.
        assert_eq!(sources_with(&config, true, &q, &d(Some("C:/v.mp4"), Some("zzz"), None)), vec![Source::File("C:/v.mp4".into())]);
        assert_eq!(sources_with(&config, false, &q, &d(None, Some("zzz"), None)), vec![yt("https://ytproxy.beatleader.pro/zzz?quality=1080")]);
        assert_eq!(sources_with(&config, false, &Json::Null, &d(None, None, Some("http://localhost:3231/p/"))), vec![yt("http://localhost:3231/p/abc?quality=720")]);
        // ?cinemaYt only where the config names a YouTube video.
        let file = bsr_shell_core::json::parse(r#"{"videoUrl":"https://example.com/v.mp4"}"#).unwrap();
        assert_eq!(sources_with(&file, false, &q, &d(None, Some("zzz"), None)), vec![Source::File("https://example.com/v.mp4".into())]);
    }
}
